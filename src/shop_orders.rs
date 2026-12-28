// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Rentals sold on the operator's online shop (WooCommerce, PrestaShop, Shopify), read as
//! bookings for the planning (`docs/specs/SHOP_ORDERS.md`).
//!
//! Read only and started by hand in maintenance: paid orders are listed through the shop's
//! own API, nothing is ever written there. Any order the booth cannot read in full stops
//! the reading: a partial list would remove real events from the planning.
//!
//! Everything here blocks (HTTP): worker thread only.

use crate::gallery_upload::{agent, normalize_address, Failure};
use crate::model::{slug, SiteEvent};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashMap, fs, io::{self, Read}, path::Path, time::Duration};

/// File of the data folder holding the shop's read-only key (never shown again once saved).
pub const KEY_FILE: &str = "shop-key";
/// Orders placed longer ago than this are not read (a wedding is booked a year ahead).
const ORDER_DAYS: i64 = 730;
/// Largest answer accepted for one page of orders.
const PAGE_MAX_BYTES: u64 = 32 * 1024 * 1024;
/// More pages than this: the reading stops with a message rather than using part of the orders.
const MAX_PAGES: usize = 400;
const WOO_PAGE: usize = 100;
const PRESTA_PAGE: usize = 100;
const SHOPIFY_API: &str = "2026-10";
/// Shopify Admin API tokens of apps made in the shop's admin before 2026.
const SHOPIFY_TOKEN_PREFIX: &str = "shpat_";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShopKind {
    #[default]
    None,
    WooCommerce,
    PrestaShop,
    Shopify,
}

impl ShopKind {
    pub const SHOPS: [Self; 3] = [Self::WooCommerce, Self::PrestaShop, Self::Shopify];

    pub fn name(self) -> &'static str {
        match self { Self::None => "", Self::WooCommerce => "WooCommerce", Self::PrestaShop => "PrestaShop", Self::Shopify => "Shopify" }
    }
    /// Start of the references given to this shop's orders in the planning.
    pub fn prefix(self) -> &'static str {
        match self { Self::None => "", Self::WooCommerce => "WOO-", Self::PrestaShop => "PRESTA-", Self::Shopify => "SHOPIFY-" }
    }
    /// Two values to enter (identifier and secret); PrestaShop has a single key.
    pub fn needs_id(self) -> bool { matches!(self, Self::WooCommerce | Self::Shopify) }
}

/// The event came from an online shop (not from the operator's website, nor made on the booth).
pub fn is_shop_reference(reference: &str) -> bool { ShopKind::SHOPS.iter().any(|kind| reference.starts_with(kind.prefix())) }

/// Read-only access to the shop, bound to its platform and address: changing either one
/// never sends the key elsewhere.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key { kind: ShopKind, address: String, id: String, secret: String }

impl Key {
    pub fn new(kind: ShopKind, address: &str, id: &str, secret: &str) -> Result<Self, String> {
        let clean = |value: &str| (8..=200).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        let (id, secret) = (id.trim(), secret.trim());
        let shape = match kind {
            ShopKind::None => false,
            ShopKind::WooCommerce => id.starts_with("ck_") && secret.starts_with("cs_") && clean(id) && clean(secret),
            ShopKind::PrestaShop => clean(secret),
            // A token of an older app works alone; otherwise the app's identifier and secret.
            ShopKind::Shopify => clean(secret) && (secret.starts_with(SHOPIFY_TOKEN_PREFIX) || clean(id)),
        };
        if !shape {
            return Err(match kind {
                ShopKind::WooCommerce => crate::tr!(fr: "Clé invalide : l’identifiant commence par ck_ et le secret par cs_.", en: "Invalid key: the identifier starts with ck_ and the secret with cs_."),
                _ => crate::tr!(fr: "Clé invalide : recopiez-la en entier depuis la boutique.", en: "Invalid key: copy it in full from the shop."),
            }.into());
        }
        Ok(Self { kind, address: shop_address(kind, address)?, id: id.into(), secret: secret.into() })
    }

    pub fn matches(&self, kind: ShopKind, address: &str) -> bool {
        self.kind == kind && shop_address(kind, address).is_ok_and(|a| a == self.address)
    }

    /// `…a1b2`: enough to recognise the key, not to use it.
    pub fn mask(&self) -> String {
        format!("…{}", &self.secret[self.secret.len().saturating_sub(4)..])
    }
}

/// Address of the shop's API. Shopify only answers on `name.myshopify.com`: the name alone is enough.
fn shop_address(kind: ShopKind, raw: &str) -> Result<String, String> {
    let raw = raw.trim().trim_end_matches('/');
    if kind != ShopKind::Shopify { return normalize_address(raw); }
    if raw.starts_with("http://") { return normalize_address(raw); } // this computer only (tests)
    let host = raw.strip_prefix("https://").unwrap_or(raw).to_ascii_lowercase();
    let name = host.strip_suffix(".myshopify.com").unwrap_or(&host);
    if name.is_empty() || name.len() > 100 || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(crate::tr!(fr: "Adresse Shopify invalide : utilisez celle qui finit par .myshopify.com.", en: "Invalid Shopify address: use the one ending in .myshopify.com.").into());
    }
    Ok(format!("https://{name}.myshopify.com"))
}

pub fn load_key(root: &Path) -> Option<Key> {
    let key: Key = serde_json::from_slice(&crate::durable_file::read_limited(&root.join(KEY_FILE), 2048).ok()?).ok()?;
    Key::new(key.kind, &key.address, &key.id, &key.secret).ok()
}

pub fn save_key(root: &Path, key: &Key) -> io::Result<()> {
    let path = root.join(KEY_FILE);
    crate::durable_file::replace(&path, &serde_json::to_vec(key)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

pub fn forget_key(root: &Path) -> io::Result<()> {
    match fs::remove_file(root.join(KEY_FILE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// How the operator's shop names things; both empty by default.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    /// Name of the field holding the event's date; empty: the usual names (`DATE_FIELDS`).
    pub date_field: String,
    /// Product references (SKU) that are photo booth rentals, comma separated; empty: any
    /// product with an event date.
    pub products: String,
}

/// What the shop's orders give.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bookings {
    /// Bookings not over yet.
    pub events: Vec<SiteEvent>,
    /// Paid orders read.
    pub orders: usize,
    /// Orders with a date field the booth cannot read: to fix in the shop.
    pub unreadable: Vec<String>,
}

/// An order, whatever the shop.
#[derive(Debug, Clone, Default)]
struct Order {
    /// Short number shown to the operator.
    number: String,
    client: String,
    fields: Vec<(String, String)>,
    lines: Vec<Line>,
}

#[derive(Debug, Clone, Default)]
struct Line { name: String, sku: String, quantity: u32, fields: Vec<(String, String)> }

/// A rental of an order: its place, its line (none: date given for the whole order), and the fields holding its date.
type Rental<'a> = (usize, Option<&'a Line>, &'a [(String, String)]);

const DATE_FIELDS: [&str; 16] = ["date-de-l-evenement", "date-evenement", "date-de-la-prestation", "date-de-location", "date-de-la-location", "date-de-reservation",
    "date-de-debut", "date-debut", "date-du-mariage", "jour-de-l-evenement", "event-date", "date-of-event", "rental-date", "booking-date", "start-date", "date"];
const END_FIELDS: [&str; 8] = ["date-de-fin", "date-fin", "date-de-retour", "dernier-jour", "end-date", "return-date", "last-day", "date-end"];
const NAME_FIELDS: [&str; 6] = ["nom-de-l-evenement", "nom-evenement", "evenement", "event-name", "name-of-the-event", "event"];
const PRINT_FIELDS: [&str; 6] = ["tirages", "nombre-de-tirages", "impressions", "nombre-d-impressions", "prints", "number-of-prints"];

/// `Date de l'événement (JJ/MM/AAAA) :` → `date-de-l-evenement-jj-mm-aaaa`; empty when there is nothing to compare.
fn field_slug(name: &str) -> String {
    let name = name.replace('’', "'");
    if name.chars().any(char::is_alphanumeric) { slug(&name) } else { String::new() }
}

/// A field named like one of `names`, with or without a few words after it (« … (JJ/MM/AAAA) »).
fn is_field(name: &str, names: &[&str]) -> bool {
    let field = field_slug(name);
    names.iter().any(|wanted| field == *wanted || (wanted.contains('-') && field.strip_prefix(wanted).is_some_and(|rest| rest.starts_with('-'))))
}

fn find<'a>(fields: &'a [(String, String)], names: &[&str]) -> Option<&'a (String, String)> {
    // In the order of `names`: « date de l'événement » wins over a plain « date ».
    names.iter().find_map(|name| fields.iter().find(|(field, value)| !value.trim().is_empty() && is_field(field, &[name])))
}

/// Digits and letters apart: `12T14` → `12`, `T`, `14`.
fn tokens(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut last: Option<bool> = None;
    for c in text.chars() {
        let kind = if c.is_ascii_digit() { Some(true) } else if c.is_alphabetic() { Some(false) } else { None };
        match kind {
            Some(_) if kind == last => { if let Some(word) = out.last_mut() { word.push(c); } }
            Some(_) => out.push(c.to_string()),
            None => {}
        }
        last = kind;
    }
    out
}

fn month(word: &str) -> Option<u32> {
    const MONTHS: [&[&str]; 12] = [&["janvier", "january", "janv", "jan"], &["fevrier", "february", "fevr", "fev", "feb"], &["mars", "march", "mar"], &["avril", "april", "avr", "apr"],
        &["mai", "may"], &["juin", "june", "jun"], &["juillet", "july", "juil", "jul"], &["aout", "august", "aug"], &["septembre", "september", "sept", "sep"],
        &["octobre", "october", "oct"], &["novembre", "november", "nov"], &["decembre", "december", "dec"]];
    let word = slug(word);
    MONTHS.iter().position(|names| names.contains(&word.as_str())).map(|i| i as u32 + 1)
}

/// Every date written in `text`, in order: `2027-06-12`, `20270612`, `12/06/2027`,
/// `12 juin 2027`, `June 12, 2027`. Day first, unless `month_first` or the day only fits second.
fn dates(text: &str, month_first: bool) -> Vec<NaiveDate> {
    let words = tokens(text);
    let number = |i: usize| words.get(i).filter(|w| w.len() <= 8).and_then(|w| w.parse::<u32>().ok());
    let year = |i: usize| number(i).filter(|y| (2000..2100).contains(y)).map(|y| y as i32);
    let suffix = |i: usize| usize::from(words.get(i).is_some_and(|w| matches!(w.to_lowercase().as_str(), "er" | "st" | "nd" | "rd" | "th" | "of")));
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let mut found: Option<(NaiveDate, usize)> = None;
        if let (Some(y), Some(m), Some(d)) = (year(i), number(i + 1), number(i + 2)) {
            found = NaiveDate::from_ymd_opt(y, m, d).map(|date| (date, 3));
        }
        if let (None, Some(a), Some(b), Some(y)) = (found, number(i), number(i + 1), year(i + 2)) {
            let (day_first, other) = (NaiveDate::from_ymd_opt(y, b, a), NaiveDate::from_ymd_opt(y, a, b));
            found = if month_first { other.or(day_first) } else { day_first.or(other) }.map(|date| (date, 3));
        }
        if found.is_none() && words[i].len() == 8 {
            found = NaiveDate::parse_from_str(&words[i], "%Y%m%d").ok().filter(|d| (2000..2100).contains(&d.year())).map(|date| (date, 1));
        }
        if let (None, Some(d)) = (found, number(i)) {
            let at = i + 1 + suffix(i + 1);
            let at = at + suffix(at);
            if let (Some(m), Some(y)) = (words.get(at).and_then(|w| month(w)), year(at + 1)) {
                found = NaiveDate::from_ymd_opt(y, m, d).map(|date| (date, at + 2 - i));
            }
        }
        if let (None, Some(m), Some(d)) = (found, month(&words[i]), number(i + 1)) {
            let at = i + 2 + suffix(i + 2);
            if let Some(y) = year(at) { found = NaiveDate::from_ymd_opt(y, m, d).map(|date| (date, at + 1 - i)); }
        }
        match found {
            Some((date, used)) => { out.push(date); i += used; }
            None => i += 1,
        }
    }
    out
}

/// Prints announced in a text: « Formule 200 tirages » → 200.
fn prints_in(text: &str) -> Option<u32> {
    let words: Vec<String> = text.split([' ', '(', ')', ',', ':', '+']).filter(|w| !w.is_empty())
        .map(|w| w.chars().filter(|c| !matches!(c, '\u{a0}' | '\u{202f}')).collect()).collect();
    words.windows(2).enumerate().find_map(|(i, pair)| {
        if !matches!(slug(&pair[1]).as_str(), "tirage" | "tirages" | "print" | "prints" | "impression" | "impressions") { return None; }
        // « 1 000 tirages »: a thousands space.
        let thousands = if pair[0] == "000" && i > 0 { words[i - 1].as_str() } else { "" };
        format!("{thousands}{}", pair[0]).parse().ok()
    })
}

fn line_prints(line: &Line) -> Option<u32> {
    let field = line.fields.iter().filter(|(name, _)| is_field(name, &PRINT_FIELDS)).find_map(|(_, value)| tokens(value).first().and_then(|n| n.parse().ok()));
    // The same option is often written twice (in the product's name and in a field): the largest, not the sum.
    let text = || std::iter::once(&line.name).chain(line.fields.iter().map(|(_, value)| value)).filter_map(|t| prints_in(t)).max();
    field.or_else(text).map(|prints: u32| prints.saturating_mul(line.quantity).min(100_000))
}

/// Video guest book bought: named in the product or an option; `Some(false)` for an option answered « non ».
fn line_guestbook(line: &Line) -> Option<bool> {
    let named = |text: &str| { let s = format!("-{}-", field_slug(text)); s.contains("video") && (s.contains("livre-d-or") || s.contains("guest-book") || s.contains("guestbook")) };
    let no = |text: &str| matches!(field_slug(text).split('-').next(), Some("non" | "no" | "sans" | "without"));
    if named(&line.name) || line.fields.iter().any(|(_, value)| named(value) && !no(value)) { return Some(true); }
    line.fields.iter().find(|(name, value)| named(name) && !value.trim().is_empty()).map(|(_, value)| !no(value))
}

/// Orders → bookings of the planning. `today`: bookings over before the day before are left out.
fn bookings(kind: ShopKind, orders: &[Order], rules: &Rules, today: NaiveDate) -> Bookings {
    let own_field = field_slug(&rules.date_field);
    let date_names: Vec<&str> = if own_field.is_empty() { DATE_FIELDS.to_vec() } else { vec![own_field.as_str()] };
    let skus: Vec<String> = rules.products.split([',', ';', ' ']).map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect();
    let rental = |line: &Line| skus.is_empty() || skus.contains(&line.sku.trim().to_lowercase());
    let mut out = Bookings { orders: orders.len(), ..Default::default() };
    let mut names = std::collections::HashSet::new();
    for order in orders {
        // Lines left (not removed or refunded), with their place in the order: a stable reference.
        let lines: Vec<(usize, &Line)> = order.lines.iter().enumerate().filter(|(_, line)| line.quantity > 0).collect();
        // The date is asked on the product, or once for the whole order (checkout field).
        let mut rentals: Vec<Rental> = lines.iter().filter(|(_, line)| rental(line) && find(&line.fields, &date_names).is_some())
            .map(|(i, line)| (*i, Some(*line), line.fields.as_slice())).collect();
        if rentals.is_empty() && lines.iter().any(|(_, line)| rental(line)) && find(&order.fields, &date_names).is_some() {
            rentals.push((0, None, &order.fields));
        }
        let single = rentals.len() == 1;
        for (index, line, fields) in rentals {
            let Some((label, value)) = find(fields, &date_names) else { continue };
            let label_slug = field_slug(label);
            let month_first = label_slug.contains("mm-dd") || label_slug.contains("mm-jj");
            let found = dates(value, month_first);
            let Some(&start) = found.first() else {
                if out.unreadable.last() != Some(&order.number) { out.unreadable.push(order.number.clone()); }
                continue;
            };
            let end = find(fields, &END_FIELDS).and_then(|(_, value)| dates(value, month_first).last().copied()).or(found.last().copied())
                // A last day before the first, or weeks later, is a typing mistake.
                .filter(|end| (0..=60).contains(&(*end - start).num_days())).unwrap_or(start);
            // Options sold as separate lines go with the only rental of the order.
            let parts: Vec<&Line> = match line { Some(line) if !single => vec![line], _ => lines.iter().map(|(_, line)| *line).collect() };
            let prints: Vec<u32> = parts.iter().filter_map(|line| line_prints(line)).collect();
            let books: Vec<bool> = parts.iter().filter_map(|line| line_guestbook(line)).collect();
            let mut name = find(fields, &NAME_FIELDS).or_else(|| find(&order.fields, &NAME_FIELDS)).map(|(_, value)| value.trim())
                .or(Some(order.client.trim()).filter(|client| !client.is_empty())).map(str::to_owned)
                .unwrap_or_else(|| crate::tr!(fr: format!("Commande {}", order.number), en: format!("Order {}", order.number)));
            // Print quotas and photo folders go by name: a customer's second rental gets its own.
            if !names.insert(slug(&name)) { name = format!("{name} ({}{})", order.number, if index == 0 { String::new() } else { format!("-{}", index + 1) }); }
            if end < today - chrono::Duration::days(1) { continue; }
            // 20 characters at most in the planning, « -12 » included: the end of a long number tells orders apart.
            let digits: Vec<char> = order.number.chars().filter(char::is_ascii_alphanumeric).collect();
            let short: String = digits[digits.len().saturating_sub(20 - kind.prefix().len() - 3)..].iter().collect();
            let reference = format!("{}{short}{}", kind.prefix(), if index == 0 { String::new() } else { format!("-{}", index + 1) });
            out.events.push(SiteEvent { reference, name, start_date: start.to_string(), end_date: end.to_string(),
                prints: (!prints.is_empty()).then(|| prints.iter().sum()), guestbook: (!books.is_empty()).then(|| books.contains(&true)) });
        }
    }
    out
}

/// Reads the shop's paid orders and turns them into bookings.
pub fn fetch(key: &Key, rules: &Rules, today: NaiveDate) -> Result<Bookings, Failure> {
    let since = today - chrono::Duration::days(ORDER_DAYS);
    let orders = match key.kind {
        ShopKind::None => return Err(failure(0, crate::tr!(fr: "Aucune boutique réglée.", en: "No shop set."))),
        ShopKind::WooCommerce => woo_orders(key, since)?,
        ShopKind::PrestaShop => presta_orders(key, since)?,
        ShopKind::Shopify => shopify_orders(key, since)?,
    };
    Ok(bookings(key.kind, &orders, rules, today))
}

fn failure(code: u16, message: impl Into<String>) -> Failure { Failure { code, message: message.into() } }

fn too_many() -> Failure { failure(0, crate::tr!(fr: "Trop de commandes à lire : rien n’a été changé.", en: "Too many orders to read: nothing was changed.")) }

fn unreadable(kind: ShopKind) -> Failure {
    let name = kind.name();
    failure(200, crate::tr!(fr: format!("Réponse inattendue : vérifiez que l’adresse est bien celle d’une boutique {name}."), en: format!("Unexpected answer: check that the address is a {name} shop.")))
}

/// JSON answer and its headers' page count, or a message the operator can act on.
fn read_json(kind: ShopKind, result: Result<ureq::Response, ureq::Error>) -> Result<(Value, Option<usize>), Failure> {
    let name = kind.name();
    match result {
        Ok(response) if (300..400).contains(&response.status()) => {
            // Address only: what follows « ? » could repeat the request.
            let target: String = response.header("Location").unwrap_or("?").split('?').next().unwrap_or("?").chars().take(120).collect();
            Err(failure(response.status(), crate::tr!(fr: format!("La boutique redirige vers {target} : réglez directement cette adresse."), en: format!("The shop redirects to {target}: set that address instead."))))
        }
        Ok(response) => {
            let pages = response.header("X-WP-TotalPages").and_then(|v| v.parse().ok());
            let mut body = Vec::new();
            response.into_reader().take(PAGE_MAX_BYTES + 1).read_to_end(&mut body)
                .map_err(|error| failure(0, crate::tr!(fr: format!("Lecture coupée : {error}"), en: format!("Reading cut: {error}"))))?;
            if body.len() as u64 > PAGE_MAX_BYTES { return Err(too_many()); }
            Ok((serde_json::from_slice(&body).map_err(|_| unreadable(kind))?, pages))
        }
        Err(ureq::Error::Status(code, _)) => Err(failure(code, match code {
            401 | 403 => crate::tr!(fr: format!("{name} refuse la clé ({code}) : vérifiez la clé et ses droits de lecture."), en: format!("{name} refuses the key ({code}): check the key and its read permissions.")),
            404 => crate::tr!(fr: format!("API {name} introuvable à cette adresse (404)."), en: format!("No {name} API at this address (404).")),
            _ => crate::tr!(fr: format!("{name} a répondu {code}."), en: format!("{name} answered {code}.")),
        })),
        Err(ureq::Error::Transport(error)) => Err(failure(0, crate::tr!(fr: format!("Boutique injoignable : {error}"), en: format!("Shop unreachable: {error}")))),
    }
}

/// `Authorization: Basic`: the key travels in a header, never in an address (kept in server logs).
fn basic(user: &str, password: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::from("Basic ");
    for chunk in format!("{user}:{password}").as_bytes().chunks(3) {
        let bits = u32::from(chunk[0]) << 16 | u32::from(*chunk.get(1).unwrap_or(&0)) << 8 | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 { out.push(if i <= chunk.len() { ALPHABET[(bits >> (18 - 6 * i) & 63) as usize] as char } else { '=' }); }
    }
    out
}

/// Text of a JSON value (shops write numbers as numbers or as text).
fn string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        _ => String::new(),
    }
}

fn list(value: &Value) -> &[Value] { value.as_array().map_or(&[], Vec::as_slice) }

fn quantity(value: &Value) -> u32 { string(value).parse::<f64>().map_or(0, |q| q.clamp(0.0, 1000.0) as u32) }

// --- WooCommerce -------------------------------------------------------------------------

fn woo_orders(key: &Key, since: NaiveDate) -> Result<Vec<Order>, Failure> {
    let mut orders = Vec::new();
    for page in 1..=MAX_PAGES {
        let (body, pages) = read_json(key.kind, agent().get(&format!("{}/wp-json/wc/v3/orders", key.address)).set("Authorization", &basic(&key.id, &key.secret))
            .query("status", "processing,completed").query("after", &format!("{since}T00:00:00")).query("orderby", "id").query("order", "asc")
            .query("per_page", &WOO_PAGE.to_string()).query("page", &page.to_string()).query("_fields", "id,number,billing,meta_data,line_items").call())?;
        let rows = body.as_array().ok_or_else(|| unreadable(key.kind))?;
        orders.extend(rows.iter().map(woo_order));
        if pages.map_or(rows.len() < WOO_PAGE, |total| page >= total) { return Ok(orders); }
    }
    Err(too_many())
}

fn woo_order(row: &Value) -> Order {
    let fields = |value: &Value| list(value).iter().flat_map(|meta| {
        // The key kept by the shop, and the label the customer saw when it differs.
        let value = |name: &str| string(&meta[name]);
        [(value("key"), value("value")), (value("display_key"), value("display_value"))]
    }).filter(|(name, value)| !name.is_empty() && !value.is_empty()).collect::<Vec<_>>();
    let billing = &row["billing"];
    let number = string(&row["number"]);
    Order {
        number: if number.is_empty() { string(&row["id"]) } else { number },
        client: format!("{} {}", string(&billing["first_name"]), string(&billing["last_name"])).trim().to_owned(),
        fields: fields(&row["meta_data"]),
        lines: list(&row["line_items"]).iter().map(|line| Line { name: string(&line["name"]), sku: string(&line["sku"]), quantity: quantity(&line["quantity"]), fields: fields(&line["meta_data"]) }).collect(),
    }
}

// --- PrestaShop --------------------------------------------------------------------------

/// One resource of the webservice; an empty list is `[]`, not an object.
fn presta_list(key: &Key, resource: &str, filters: &[(&str, &str)]) -> Result<Vec<Value>, Failure> {
    let mut request = agent().get(&format!("{}/api/{resource}", key.address)).set("Authorization", &basic(&key.secret, ""))
        .query("output_format", "JSON").query("display", "full");
    for (name, value) in filters { request = request.query(name, value); }
    let (body, _) = read_json(key.kind, request.call()).map_err(|error| match error.code {
        401 | 403 => failure(error.code, crate::tr!(fr: format!("PrestaShop refuse la clé pour « {resource} » : activez le webservice et cochez « Afficher (GET) » pour cette ressource."),
            en: format!("PrestaShop refuses the key for “{resource}”: switch the webservice on and tick “View (GET)” for this resource."))),
        _ => error,
    })?;
    match &body {
        Value::Array(rows) if rows.is_empty() => Ok(Vec::new()),
        // `product_customization_fields` answers with a `customization_fields` list.
        Value::Object(map) => map.get(resource).or_else(|| map.get(resource.trim_start_matches("product_"))).and_then(Value::as_array).cloned().ok_or_else(|| unreadable(key.kind)),
        _ => Err(unreadable(key.kind)),
    }
}

/// Rows of `resource` whose id is in `ids`.
fn presta_by_id(key: &Key, resource: &str, mut ids: Vec<String>) -> Result<HashMap<String, Value>, Failure> {
    ids.sort_unstable();
    ids.dedup();
    let mut out = HashMap::new();
    for some in ids.chunks(50) {
        for row in presta_list(key, resource, &[("filter[id]", &format!("[{}]", some.join("|")))])? { out.insert(string(&row["id"]), row); }
    }
    Ok(out)
}

fn presta_orders(key: &Key, since: NaiveDate) -> Result<Vec<Order>, Failure> {
    let mut rows = Vec::new();
    let mut complete = false;
    for page in 0..MAX_PAGES {
        // `valid`: the shop counts the order as sold (paid, not cancelled nor refunded).
        let some = presta_list(key, "orders", &[("filter[valid]", "[1]"), ("date", "1"), ("filter[date_add]", &format!("[{since},2100-01-01]")),
            ("sort", "[id_ASC]"), ("limit", &format!("{},{PRESTA_PAGE}", page * PRESTA_PAGE))])?;
        let last = some.len() < PRESTA_PAGE;
        rows.extend(some);
        if last { complete = true; break; }
    }
    if !complete { return Err(too_many()); }
    let id = |value: &Value| Some(string(value)).filter(|id| !id.is_empty() && id != "0");
    let wanted = rows.iter().flat_map(|row| list(&row["associations"]["order_rows"])).filter_map(|line| id(&line["id_customization"])).collect();
    let custom = presta_by_id(key, "customizations", wanted)?;
    let texts = |row: &Value| list(&row["associations"]["customized_data_text_fields"]).iter().map(|text| (string(&text["id_customization_field"]), string(&text["value"]))).collect::<Vec<_>>();
    let labels = presta_by_id(key, "product_customization_fields", custom.values().flat_map(texts).map(|(field, _)| field).filter(|f| !f.is_empty()).collect())?;
    // A label in several languages: all of them are tried.
    let names = |field: &str| labels.get(field).map_or_else(Vec::new, |row| match &row["name"] {
        Value::Array(languages) => languages.iter().map(|l| string(&l["value"])).collect(),
        name => vec![string(name)],
    });
    Ok(rows.iter().map(|row| Order {
        number: string(&row["id"]),
        client: String::new(),
        fields: Vec::new(),
        lines: list(&row["associations"]["order_rows"]).iter().map(|line| Line {
            name: string(&line["product_name"]),
            sku: string(&line["product_reference"]),
            quantity: quantity(&line["product_quantity"]),
            fields: id(&line["id_customization"]).and_then(|id| custom.get(&id)).map(texts).unwrap_or_default().into_iter()
                .flat_map(|(field, value)| names(&field).into_iter().map(move |name| (name, value.clone()))).collect(),
        }).collect(),
    }).collect())
}

// --- Shopify -----------------------------------------------------------------------------

const SHOPIFY_ORDERS: &str = "query($after: String, $filter: String) {
  currentAppInstallation { accessScopes { handle } }
  orders(first: 15, after: $after, query: $filter, sortKey: CREATED_AT) {
    pageInfo { hasNextPage endCursor }
    nodes {
      name cancelledAt displayFinancialStatus customAttributes { key value }
      lineItems(first: 20) { pageInfo { hasNextPage } nodes { name sku currentQuantity customAttributes { key value } } }
    }
  }
}";

/// A token for one reading. An app of the shop's owner exchanges its identifier and secret
/// for one (valid 24 h, never stored); an older app already has a lasting one.
fn shopify_token(key: &Key) -> Result<String, Failure> {
    if key.secret.starts_with(SHOPIFY_TOKEN_PREFIX) { return Ok(key.secret.clone()); }
    let result = agent().post(&format!("{}/admin/oauth/access_token", key.address)).set("Accept", "application/json")
        .send_form(&[("grant_type", "client_credentials"), ("client_id", &key.id), ("client_secret", &key.secret)]);
    if let Err(ureq::Error::Status(code @ 400..=403, response)) = result {
        let mut body = String::new();
        let _ = response.into_reader().take(100_000).read_to_string(&mut body);
        return Err(failure(code, if body.contains("shop_not_permitted") {
            crate::tr!(fr: "Shopify refuse : l’application et la boutique doivent être dans la même organisation Shopify.", en: "Shopify refuses: the app and the shop must be in the same Shopify organization.")
        } else if body.contains("app_not_installed") {
            crate::tr!(fr: "L’application n’est pas installée sur cette boutique : installez-la depuis le Dev Dashboard Shopify.", en: "The app is not installed on this shop: install it from the Shopify Dev Dashboard.")
        } else {
            crate::tr!(fr: "Shopify refuse l’identifiant ou le secret de l’application.", en: "Shopify refuses the app’s identifier or secret.")
        }));
    }
    let (body, _) = read_json(key.kind, result)?;
    Some(string(&body["access_token"])).filter(|token| !token.is_empty()).ok_or_else(|| unreadable(key.kind))
}

fn shopify_orders(key: &Key, since: NaiveDate) -> Result<Vec<Order>, Failure> {
    let token = shopify_token(key)?;
    let filter = format!("created_at:>={since} AND (status:open OR status:closed)");
    let (mut orders, mut after, mut busy) = (Vec::new(), Value::Null, 0);
    let mut page = 0;
    while page < MAX_PAGES {
        let (body, _) = read_json(key.kind, agent().post(&format!("{}/admin/api/{SHOPIFY_API}/graphql.json", key.address)).set("X-Shopify-Access-Token", &token)
            .send_json(serde_json::json!({ "query": SHOPIFY_ORDERS, "variables": { "after": after, "filter": filter } })))?;
        if let Some(error) = list(&body["errors"]).first() {
            match string(&error["extensions"]["code"]).as_str() {
                // The shop's request allowance refills every second.
                "THROTTLED" if busy < 20 => { busy += 1; std::thread::sleep(Duration::from_secs(2)); continue; }
                "ACCESS_DENIED" => return Err(failure(403, crate::tr!(fr: "Shopify refuse la lecture des commandes : dans l’application, ajoutez read_orders et read_all_orders, puis demandez l’accès « Protected customer data ».",
                    en: "Shopify refuses to show the orders: in the app, add read_orders and read_all_orders, then request “Protected customer data” access."))),
                _ => return Err(failure(200, format!("Shopify: {}", string(&error["message"]).chars().take(200).collect::<String>()))),
            }
        }
        // Without this right Shopify silently hides orders older than 60 days: their events
        // would look cancelled and leave the planning.
        if !list(&body["data"]["currentAppInstallation"]["accessScopes"]).iter().any(|scope| scope["handle"] == "read_all_orders") {
            return Err(failure(403, crate::tr!(fr: "Ajoutez le droit read_all_orders à l’application Shopify : sans lui, les commandes de plus de 60 jours sont cachées. Rien n’a été changé.",
                en: "Add the read_all_orders scope to the Shopify app: without it, orders older than 60 days are hidden. Nothing was changed.")));
        }
        let found = &body["data"]["orders"];
        for row in found["nodes"].as_array().ok_or_else(|| unreadable(key.kind))? {
            let paid = matches!(row["displayFinancialStatus"].as_str(), Some("PAID" | "PARTIALLY_PAID" | "PARTIALLY_REFUNDED"));
            if !paid || !row["cancelledAt"].is_null() { continue; }
            orders.push(shopify_order(row)?);
        }
        if found["pageInfo"]["hasNextPage"] != true { return Ok(orders); }
        after = found["pageInfo"]["endCursor"].clone();
        page += 1;
    }
    Err(too_many())
}

fn shopify_order(row: &Value) -> Result<Order, Failure> {
    let fields = |value: &Value| list(value).iter().map(|field| (string(&field["key"]), string(&field["value"]))).collect::<Vec<_>>();
    let number = string(&row["name"]).trim_start_matches('#').to_owned();
    if row["lineItems"]["pageInfo"]["hasNextPage"] == true {
        return Err(failure(200, crate::tr!(fr: format!("La commande {number} a plus de 20 lignes : rien n’a été changé."), en: format!("Order {number} has more than 20 lines: nothing was changed."))));
    }
    Ok(Order {
        client: String::new(),
        fields: fields(&row["customAttributes"]),
        lines: list(&row["lineItems"]["nodes"]).iter().map(|line| Line { name: string(&line["name"]), sku: string(&line["sku"]), quantity: quantity(&line["currentQuantity"]), fields: fields(&line["customAttributes"]) }).collect(),
        number,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn day(text: &str) -> NaiveDate { text.parse().unwrap() }
    fn fields(pairs: &[(&str, &str)]) -> Vec<(String, String)> { pairs.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect() }
    fn line(name: &str, sku: &str, quantity: u32, pairs: &[(&str, &str)]) -> Line { Line { name: name.into(), sku: sku.into(), quantity, fields: fields(pairs) } }

    /// A fake shop answering in order, one request each; returns the requests it received.
    fn fake_shop(replies: Vec<(&'static str, String)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let shop = std::thread::spawn(move || replies.into_iter().map(|(status, body)| {
            let (mut stream, _) = listener.accept().unwrap();
            let (mut request, mut buffer) = (Vec::new(), [0u8; 4096]);
            loop {
                let n = stream.read(&mut buffer).unwrap();
                request.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&request).into_owned();
                if let Some((head, sent)) = text.split_once("\r\n\r\n") {
                    let length = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                    if n == 0 || sent.len() >= length { break; }
                }
            }
            stream.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).unwrap();
            String::from_utf8_lossy(&request).into_owned()
        }).collect());
        (base, shop)
    }

    #[test]
    fn dates_are_read_as_customers_write_them() {
        let june = vec![day("2027-06-12")];
        for text in ["2027-06-12", "2027-06-12T14:00:00", "20270612", "12/06/2027", "12.06.2027", "samedi 12 juin 2027", "12 June 2027", "June 12th, 2027", "Le 12/06/2027 à 18h"] {
            assert_eq!(dates(text, false), june, "{text}");
        }
        assert_eq!(dates("1er août 2027", false), vec![day("2027-08-01")]);
        assert_eq!(dates("06/12/2027", true), june);
        assert_eq!(dates("06/25/2027", false), vec![day("2027-06-25")]);
        assert_eq!(dates("du 12/06/2027 au 14/06/2027", false), vec![day("2027-06-12"), day("2027-06-14")]);
        for text in ["", "samedi prochain", "31/02/2027", "12/06", "06 12 34 56 78"] { assert!(dates(text, false).is_empty(), "{text}"); }
    }

    #[test]
    fn prints_and_guest_book_come_from_the_options_bought() {
        assert_eq!(prints_in("Photobooth (Formule : 200 tirages)"), Some(200));
        assert_eq!(prints_in("1 000 tirages"), Some(1000));
        assert_eq!(prints_in("1\u{202f}200 tirages"), Some(1200));
        assert_eq!(prints_in("Option +100 prints"), Some(100));
        assert_eq!(prints_in("Pack 10x15 prints"), None);
        assert_eq!(prints_in("Tirages illimités"), None);
        // Written twice, counted once.
        assert_eq!(line_prints(&line("Photobooth - 200 tirages", "", 1, &[("Formule", "200 tirages")])), Some(200));
        assert_eq!(line_prints(&line("Photobooth", "", 1, &[("Nombre de tirages", "0")])), Some(0));
        assert_eq!(line_guestbook(&line("Livre d’or vidéo", "", 1, &[])), Some(true));
        assert_eq!(line_guestbook(&line("Photobooth", "", 1, &[("Livre d'or vidéo", "Non")])), Some(false));
        // A paper guest book is not the booth's.
        assert_eq!(line_guestbook(&line("Livre d'or papier", "", 1, &[])), None);
    }

    #[test]
    fn orders_become_bookings() {
        let orders = [
            Order { number: "1001".into(), client: "Léa Martin".into(), fields: vec![], lines: vec![
                line("Photobooth", "BOOTH", 1, &[("Date de l'événement (JJ/MM/AAAA)", "12/06/2027"), ("Date de fin", "14/06/2027"), ("Formule", "200 tirages")]),
                line("+100 tirages", "PLUS", 2, &[]), line("Livre d'or vidéo", "BOOK", 1, &[])] },
            // Two rentals: each its own event and prints.
            Order { number: "1002".into(), lines: vec![
                line("Photobooth 100 tirages", "BOOTH", 1, &[("Date", "2027-07-01"), ("Nom de l’événement", "Gala Nova")]),
                line("Photobooth 300 tirages", "BOOTH", 1, &[("Date", "2027-07-08")])], ..Default::default() },
            // Date asked at checkout; not a rental; unreadable; already over; rental refunded.
            Order { number: "1003".into(), client: "Hugo".into(), fields: fields(&[("Date de location", "3 mai 2027")]), lines: vec![line("Photobooth", "BOOTH", 1, &[])] },
            Order { number: "1004".into(), lines: vec![line("Papier photo", "PAPER", 3, &[])], ..Default::default() },
            Order { number: "1005".into(), lines: vec![line("Photobooth", "BOOTH", 1, &[("Date", "à voir")])], ..Default::default() },
            Order { number: "1006".into(), lines: vec![line("Photobooth", "BOOTH", 1, &[("Date", "2026-01-01")])], ..Default::default() },
            Order { number: "1008".into(), client: "Léa Martin".into(), lines: vec![line("Photobooth", "BOOTH", 1, &[("Date", "2027-09-01")])], ..Default::default() },
            Order { number: "1007".into(), lines: vec![line("Photobooth", "BOOTH", 0, &[("Date", "2027-08-01")])], ..Default::default() },
        ];
        let found = bookings(ShopKind::WooCommerce, &orders, &Rules::default(), day("2026-12-28"));
        let short: Vec<_> = found.events.iter().map(|e| (e.reference.as_str(), e.name.as_str(), e.start_date.as_str(), e.end_date.as_str(), e.prints, e.guestbook)).collect();
        assert_eq!(short, [
            ("WOO-1001", "Léa Martin", "2027-06-12", "2027-06-14", Some(400), Some(true)),
            ("WOO-1002", "Gala Nova", "2027-07-01", "2027-07-01", Some(100), None),
            ("WOO-1002-2", crate::tr!(fr: "Commande 1002", en: "Order 1002"), "2027-07-08", "2027-07-08", Some(300), None),
            ("WOO-1003", "Hugo", "2027-05-03", "2027-05-03", None, None),
            ("WOO-1008", "Léa Martin (1008)", "2027-09-01", "2027-09-01", None, None),
        ]);
        assert_eq!((found.orders, found.unreadable), (8, vec!["1005".to_owned()]));
        let rules = Rules { date_field: "Jour J".into(), products: "other, BOOTH2".into() };
        assert!(bookings(ShopKind::WooCommerce, &orders, &rules, day("2026-12-28")).events.is_empty());
        let long = Order { number: "ABCDEFGHIJKLMNOPQRSTUVWXYZ".into(), lines: vec![Line::default(), line("Photobooth", "", 1, &[("Date", "2027-07-01")])], ..Default::default() };
        assert!(bookings(ShopKind::Shopify, &[long], &Rules::default(), day("2026-12-28")).events[0].reference.len() <= 20);
    }

    #[test]
    fn woocommerce_reads_every_page_with_the_key_in_a_header() {
        let row = |id: u32| serde_json::json!({ "id": id, "number": id.to_string(), "billing": { "first_name": "Léa", "last_name": "Martin" }, "meta_data": [],
            "line_items": [{ "name": "Photobooth", "sku": "B", "quantity": 1, "meta_data": [{ "id": 1, "key": "Date", "value": "2027-06-12", "display_key": "Date", "display_value": "2027-06-12" }] }] });
        let full = Value::Array((0..100).map(row).collect()).to_string();
        let (base, shop) = fake_shop(vec![("200 OK", full), ("200 OK", Value::Array(vec![row(100)]).to_string())]);
        let key = Key::new(ShopKind::WooCommerce, &base, "ck_0123456789", "cs_0123456789").unwrap();
        assert_eq!(fetch(&key, &Rules::default(), day("2026-12-28")).unwrap().events.len(), 101);
        let requests = shop.join().unwrap();
        assert!(requests[1].contains("page=2"));
        for request in requests {
            assert!(request.contains(&basic("ck_0123456789", "cs_0123456789")));
            assert!(!request.lines().next().unwrap().contains("ck_"), "the key must not be in the address");
        }
    }

    #[test]
    fn prestashop_finds_the_date_in_the_customization_fields() {
        let orders = r#"{"orders":[{"id":7,"valid":"1","associations":{"order_rows":[
            {"id":"1","product_quantity":"1","product_name":"Photobooth (Formule : 400 tirages)","product_reference":"BOOTH","id_customization":"3"},
            {"id":"2","product_quantity":"1","product_name":"Livre d’or vidéo","product_reference":"BOOK","id_customization":"0"}]}}]}"#;
        let custom = r#"{"customizations":[{"id":3,"associations":{"customized_data_text_fields":[{"id_customization_field":"1","value":"12\/06\/2027"},{"id_customization_field":"2","value":"Gala Nova"}]}}]}"#;
        // One language gives a text, several a list.
        let labels = r#"{"customization_fields":[{"id":1,"name":[{"id":"1","value":"Event date"},{"id":"2","value":"Date de l'événement"}]},{"id":2,"name":"Nom de l'événement"}]}"#;
        let (base, shop) = fake_shop(vec![("200 OK", orders.into()), ("200 OK", custom.into()), ("200 OK", labels.into())]);
        let key = Key::new(ShopKind::PrestaShop, &base, "", "ABCDEFGH12345678ABCDEFGH12345678").unwrap();
        let found = fetch(&key, &Rules::default(), day("2026-12-28")).unwrap();
        assert_eq!(found.events, [SiteEvent { reference: "PRESTA-7".into(), name: "Gala Nova".into(), start_date: "2027-06-12".into(), end_date: "2027-06-12".into(), prints: Some(400), guestbook: Some(true) }]);
        assert!(shop.join().unwrap().iter().all(|request| !request.lines().next().unwrap().contains("ABCDEFGH")));
    }

    #[test]
    fn a_failed_page_gives_no_partial_list() {
        let full = Value::Array(vec![serde_json::json!({ "id": 1, "line_items": [] }); 100]).to_string();
        let (base, shop) = fake_shop(vec![("200 OK", full), ("500 Oops", "{}".into())]);
        let key = Key::new(ShopKind::WooCommerce, &base, "ck_0123456789", "cs_0123456789").unwrap();
        assert_eq!(fetch(&key, &Rules::default(), day("2026-12-28")).unwrap_err().code, 500);
        shop.join().unwrap();
    }

    fn shopify_page(scopes: &[&str], nodes: Value, next: bool) -> String {
        let scopes: Vec<_> = scopes.iter().map(|s| serde_json::json!({ "handle": s })).collect();
        serde_json::json!({ "data": { "currentAppInstallation": { "accessScopes": scopes }, "orders": { "pageInfo": { "hasNextPage": next, "endCursor": "CURSOR" }, "nodes": nodes } } }).to_string()
    }
    fn shopify_row(name: &str, status: &str, cancelled: Value) -> Value {
        serde_json::json!({ "name": name, "cancelledAt": cancelled, "displayFinancialStatus": status, "customAttributes": [],
            "lineItems": { "pageInfo": { "hasNextPage": false }, "nodes": [{ "name": "Photobooth - 200 tirages", "sku": "B", "currentQuantity": 1, "customAttributes": [{ "key": "Date de l'événement", "value": "2027-06-12" }] }] } })
    }

    #[test]
    fn shopify_exchanges_the_app_secret_then_reads_paid_orders() {
        let scopes = ["read_orders", "read_all_orders"];
        let first = serde_json::json!([shopify_row("#1001", "PAID", Value::Null), shopify_row("#1002", "PENDING", Value::Null), shopify_row("#1003", "PAID", "2026-12-01T00:00:00Z".into())]);
        let throttled = r#"{"errors":[{"message":"Throttled","extensions":{"code":"THROTTLED"}}]}"#;
        let (base, shop) = fake_shop(vec![("200 OK", r#"{"access_token":"tok_24h","scope":"read_orders","expires_in":86399}"#.into()), ("200 OK", shopify_page(&scopes, first, true)),
            ("200 OK", throttled.into()), ("200 OK", shopify_page(&scopes, serde_json::json!([shopify_row("#1004", "PARTIALLY_PAID", Value::Null)]), false))]);
        let key = Key::new(ShopKind::Shopify, &base, "0123456789abcdef", "shpss_0123456789").unwrap();
        let found = fetch(&key, &Rules::default(), day("2026-12-28")).unwrap();
        assert_eq!(found.events.iter().map(|e| (e.reference.as_str(), e.prints)).collect::<Vec<_>>(), [("SHOPIFY-1001", Some(200)), ("SHOPIFY-1004", Some(200))]);
        let requests = shop.join().unwrap();
        assert!(requests[0].contains("grant_type=client_credentials"));
        assert!(requests[1].contains("tok_24h") && !requests[1].contains("shpss_"));
        assert!(requests[3].contains("CURSOR"));
    }

    #[test]
    fn shopify_without_the_right_to_older_orders_changes_nothing() {
        let (base, shop) = fake_shop(vec![("200 OK", shopify_page(&["read_orders"], serde_json::json!([]), false))]);
        let key = Key::new(ShopKind::Shopify, &base, "", "shpat_0123456789").unwrap();
        let error = fetch(&key, &Rules::default(), day("2026-12-28")).unwrap_err();
        assert!(error.message.contains("read_all_orders"), "{error}");
        shop.join().unwrap();
    }

    #[test]
    fn the_shop_key_only_goes_to_its_own_shop() {
        let key = Key::new(ShopKind::WooCommerce, "https://shop.example/", "ck_0123456789", "cs_0123456789").unwrap();
        assert!(key.matches(ShopKind::WooCommerce, "https://shop.example"));
        assert!(!key.matches(ShopKind::WooCommerce, "https://other.example"));
        assert!(!key.matches(ShopKind::PrestaShop, "https://shop.example"));
        assert!(Key::new(ShopKind::WooCommerce, "http://shop.example", "ck_0123456789", "cs_0123456789").is_err());
        assert_eq!(shop_address(ShopKind::Shopify, "Ma-Boutique").unwrap(), "https://ma-boutique.myshopify.com");
        assert_eq!(shop_address(ShopKind::Shopify, "https://ma-boutique.myshopify.com/").unwrap(), "https://ma-boutique.myshopify.com");
        assert!(shop_address(ShopKind::Shopify, "https://boutique.example").is_err());
        assert_eq!(basic("ab", ""), "Basic YWI6");
        assert_eq!(basic("abc", ""), "Basic YWJjOg==");
        assert_eq!(basic("ab", "cd"), "Basic YWI6Y2Q=");
        assert_eq!(key.mask(), "…6789");
    }

    #[test]
    fn shop_key_file_round_trip() {
        let root = std::env::temp_dir().join(format!("boothsoft-shop-key-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        assert!(load_key(&root).is_none());
        let key = Key::new(ShopKind::PrestaShop, "https://shop.example", "", "ABCDEFGH12345678ABCDEFGH12345678").unwrap();
        save_key(&root, &key).unwrap();
        assert!(load_key(&root).is_some_and(|k| k == key));
        forget_key(&root).unwrap();
        forget_key(&root).unwrap();
        assert!(load_key(&root).is_none());
        let _ = fs::remove_dir_all(&root);
    }

    /// Against a real shop: `BS_SHOP=woocommerce|prestashop|shopify BS_SHOP_URL=… BS_SHOP_ID=… BS_SHOP_SECRET=…
    /// cargo test live_shop -- --ignored --nocapture` prints the bookings found.
    #[test]
    #[ignore = "needs a shop"]
    fn live_shop() {
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        let kind = ShopKind::SHOPS.into_iter().find(|k| k.name().eq_ignore_ascii_case(&var("BS_SHOP"))).expect("BS_SHOP");
        let key = Key::new(kind, &var("BS_SHOP_URL"), &var("BS_SHOP_ID"), &var("BS_SHOP_SECRET")).unwrap();
        println!("{:#?}", fetch(&key, &Rules::default(), chrono::Local::now().date_naive()).unwrap());
    }
}
