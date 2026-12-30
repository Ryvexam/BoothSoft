// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Maintenance › Système › Site & boutique: the operator's online shop; Événements › Planning:
//! « Récupérer les commandes » (`docs/specs/SHOP_ORDERS.md`). HTTP runs on the `bs-shop` thread.

use super::*;
use crate::gallery_upload::Failure;
use crate::shop_orders::{self as shop, Bookings, Key, Rules, ShopKind};
use std::sync::mpsc::{sync_channel, Receiver};

/// State of the shop settings and of the reading in progress. Reset when maintenance closes.
#[derive(Default)]
pub struct ShopAdmin {
    /// Saved key, loaded on first display (`None` = not loaded yet).
    key: Option<Option<Key>>,
    id_entry: String,
    secret_entry: String,
    job: Option<Job>,
    /// Result of the last reading, shown in full under the button (the header's line is cut).
    note: String,
}

struct Job {
    rx: Receiver<Result<Bookings, Failure>>,
    kind: ShopKind,
    /// « Tester »: tells what would come in, without touching the planning.
    test: bool,
}

impl ShopAdmin {
    pub fn busy(&self) -> bool { self.job.is_some() }
}

/// « Commandes à corriger » : at most a few numbers, the message stays on one or two lines.
fn unreadable_orders(numbers: &[String]) -> String {
    if numbers.is_empty() { return String::new(); }
    let mut shown = numbers.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    if numbers.len() > 5 { shown.push('…'); }
    tr!(fr: format!(" Date illisible, à corriger dans la boutique : {shown}."), en: format!(" Unreadable date, to fix in the shop: {shown}."))
}

impl Kiosk {
    /// The saved key, when it belongs to the shop set in maintenance.
    fn shop_key(&mut self) -> Option<Key> {
        if self.shop.key.is_none() { self.shop.key = Some(shop::load_key(&self.storage.root)); }
        let settings = &self.storage.settings;
        self.shop.key.clone().flatten().filter(|key| key.matches(settings.shop_kind, &settings.shop_url))
    }

    fn start_shop_reading(&mut self, ctx: &egui::Context, test: bool) {
        let Some(key) = self.shop_key().filter(|_| self.shop.job.is_none()) else { return };
        let settings = &self.storage.settings;
        let (kind, rules) = (settings.shop_kind, Rules { date_field: settings.shop_date_field.clone(), products: settings.shop_products.clone() });
        let (tx, rx) = sync_channel(1);
        let wake = ctx.clone();
        if std::thread::Builder::new().name("bs-shop".into()).spawn(move || {
            let _ = tx.send(shop::fetch(&key, &rules, chrono::Local::now().date_naive()));
            wake.request_repaint_after(Duration::from_millis(1));
        }).is_ok() { self.shop.job = Some(Job { rx, kind, test }); }
    }

    /// Takes the orders read by the thread: a message for a test, the planning otherwise.
    pub(super) fn poll_shop_reading(&mut self, ctx: &egui::Context) {
        let Some((result, kind, test)) = self.shop.job.as_ref().and_then(|job| job.rx.try_recv().ok().map(|result| (result, job.kind, job.test))) else { return };
        self.shop.job = None;
        let name = kind.name();
        self.status = if result.is_ok() { tr!(fr: "Commandes lues", en: "Orders read") } else { tr!(fr: "Commandes non récupérées", en: "Orders not read") }.into();
        let status = self.status.clone();
        self.shop.note = match result {
            Err(failure) => {
                crate::log::info(format!("{name} orders not read (code {}): {failure}", failure.code));
                tr!(fr: format!("Commandes non récupérées : {failure}"), en: format!("Orders not read: {failure}"))
            }
            Ok(found) => {
                let unreadable = unreadable_orders(&found.unreadable);
                let count = found.events.len();
                if test {
                    tr!(fr: format!("{name} connecté : {} commande(s) payée(s) lue(s), {count} location(s) à venir.{unreadable}", found.orders),
                        en: format!("{name} connected: {} paid order(s) read, {count} coming rental(s).{unreadable}", found.orders))
                } else {
                    self.storage.settings.shop_synced_at = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
                    let (report, saved, quotas) = self.apply_bookings(ctx, &found.events, |reference| reference.starts_with(kind.prefix()));
                    crate::log::info(format!("{name} orders: {} read, {count} rentals, {} added, {} updated, {} removed, {quotas} quota(s) set, saved {saved}, unreadable dates [{}]",
                        found.orders, report.added, report.updated, report.removed, found.unreadable.join(" ")));
                    let mut message = tr!(fr: format!("{name} : {count} location(s) à venir, {} ajoutée(s), {} mise(s) à jour, {} retirée(s).{unreadable}", report.added, report.updated, report.removed),
                        en: format!("{name}: {count} coming rental(s), {} added, {} updated, {} removed.{unreadable}", report.added, report.updated, report.removed));
                    if !saved { message.push_str(tr!(fr: " Non enregistré : corrigez les réglages puis enregistrez.", en: " Not saved: fix the settings, then save.")); }
                    message
                }
            }
        };
        // Saving the planning wrote its own line; the header is already drawn in this frame.
        self.status = status;
        ctx.request_repaint_after(Duration::from_millis(1));
    }

    /// Planning › « Récupérer les commandes » : shown once a shop is chosen.
    pub(super) fn shop_sync_button(&mut self, ui: &mut egui::Ui, pal: &Pal) {
        self.poll_shop_reading(ui.ctx());
        let kind = self.storage.settings.shop_kind;
        if kind == ShopKind::None { return; }
        let name = kind.name();
        let (ready, reading) = (self.shop_key().is_some(), self.shop.busy());
        let label = if reading { tr!(fr: "Lecture des commandes…", en: "Reading the orders…").to_owned() } else { tr!(fr: format!("⟳  Récupérer les commandes {name}"), en: format!("⟳  Get the {name} orders")) };
        if btn_enabled(ui, pal, ready && !reading, &label, Btn::Secondary) { self.start_shop_reading(ui.ctx(), false); }
        let last = &self.storage.settings.shop_synced_at;
        let hint = if !ready { tr!(fr: "Réglez d’abord la boutique (Système › Site & boutique).", en: "Set up the shop first (System › Website & shop).").to_owned() }
            else if last.is_empty() { tr!(fr: "Commandes jamais récupérées.", en: "Orders never read.").to_owned() }
            else { tr!(fr: format!("Dernière lecture des commandes : {last}"), en: format!("Orders last read: {last}")) };
        ui.label(text(hint, 13.0, pal.muted));
        self.shop_note(ui, pal);
    }

    fn shop_note(&self, ui: &mut egui::Ui, pal: &Pal) {
        if self.shop.note.is_empty() || self.shop.busy() { return; }
        ui.add(egui::Label::new(text(&self.shop.note, 15.0, pal.ink)).wrap());
        ui.add_space(4.0);
    }

    /// Settings card: which shop, its address, its read-only key, how it names things.
    pub(super) fn card_shop(&mut self, ui: &mut egui::Ui, pal: &Pal) {
        self.poll_shop_reading(ui.ctx());
        let key = self.shop_key();
        let name = self.storage.settings.shop_kind.name();
        let summary = match (self.storage.settings.shop_kind, key.is_some()) {
            (ShopKind::None, _) => tr!(fr: "Non reliée", en: "Not linked").to_owned(),
            (_, true) => tr!(fr: format!("Reliée : {name}"), en: format!("Linked: {name}")),
            (_, false) => tr!(fr: format!("{name} · il manque la clé"), en: format!("{name} · the key is missing")),
        };
        fold(ui, pal, "shop", tr!(fr: "Boutique en ligne", en: "Online shop"), &summary, false, |ui| {
            ui.label(text(tr!(fr: "Facultatif. Les locations payées sur votre boutique arrivent dans le planning : date, tirages, livre d’or vidéo. Lecture seule, toujours à la main.",
                 en: "Optional. Rentals paid on your shop come into the planning: date, prints, video guest book. Read only, always by hand."), 14.0, pal.muted));
            let mut choice = match self.storage.settings.shop_kind { ShopKind::None => 0, ShopKind::WooCommerce => 1, ShopKind::PrestaShop => 2, ShopKind::Shopify => 3 };
            segmented_wide(ui, pal, &mut choice, &[(0, tr!(fr: "Aucune", en: "None")), (1, "WooCommerce"), (2, "PrestaShop"), (3, "Shopify")]);
            let kind = match choice { 1 => ShopKind::WooCommerce, 2 => ShopKind::PrestaShop, 3 => ShopKind::Shopify, _ => ShopKind::None };
            self.storage.settings.shop_kind = kind;
            if kind == ShopKind::None { return; }
            let field = |ui: &mut egui::Ui, value: &mut String, width: f32, hint: &str, secret: bool, limit: usize| {
                ui.add(egui::TextEdit::singleline(value).password(secret).font(ui::body(17.0)).desired_width(width).margin(Vec2::new(12.0, 10.0)).hint_text(hint).char_limit(limit));
            };
            ui.add_space(6.0);
            let (hint, example) = if kind == ShopKind::Shopify {
                (tr!(fr: "Celle qui finit par .myshopify.com.", en: "The one ending in .myshopify.com."), "….myshopify.com")
            } else { (tr!(fr: "Page d’accueil de la boutique.", en: "The shop’s home page."), "https://…") };
            row(ui, pal, tr!(fr: "Adresse de la boutique", en: "Shop address"), hint, |ui| field(ui, &mut self.storage.settings.shop_url, 300.0, example, false, 200));
            divider(ui, pal);
            if let Some(saved) = &key {
                row(ui, pal, tr!(fr: "Clé de la boutique", en: "Shop key"), &saved.mask(), |ui| {
                    if btn(ui, pal, tr!(fr: "Oublier la clé", en: "Forget the key"), Btn::Danger).clicked() {
                        self.status = match shop::forget_key(&self.storage.root) {
                            Ok(()) => { crate::log::info("Shop key forgotten in maintenance"); tr!(fr: "Clé oubliée", en: "Key forgotten").into() }
                            Err(error) => tr!(fr: format!("Impossible d'oublier la clé : {error}"), en: format!("Cannot forget the key: {error}")),
                        };
                        self.shop.key = None;
                    }
                });
            } else {
                let (id_label, id_hint, secret_label, secret_hint, where_to) = match kind {
                    ShopKind::WooCommerce => (tr!(fr: "Clé client", en: "Consumer key"), "ck_…", tr!(fr: "Secret client", en: "Consumer secret"), "cs_…",
                        tr!(fr: "WooCommerce › Réglages › Avancé › API REST, droit « Lecture ».", en: "WooCommerce › Settings › Advanced › REST API, “Read” permission.")),
                    ShopKind::Shopify => (tr!(fr: "Identifiant client", en: "Client ID"), "", tr!(fr: "Secret client", en: "Client secret"), "",
                        tr!(fr: "Dev Dashboard Shopify › votre application › Paramètres.", en: "Shopify Dev Dashboard › your app › Settings.")),
                    _ => ("", "", tr!(fr: "Clé du webservice", en: "Webservice key"), "",
                        tr!(fr: "PrestaShop › Paramètres avancés › Webservice, droits « Afficher ».", en: "PrestaShop › Advanced Parameters › Webservice, “View” permissions.")),
                };
                if kind.needs_id() {
                    row(ui, pal, id_label, where_to, |ui| field(ui, &mut self.shop.id_entry, 300.0, id_hint, false, 200));
                }
                row(ui, pal, secret_label, if kind.needs_id() { "" } else { where_to }, |ui| {
                    if btn_enabled(ui, pal, !self.shop.secret_entry.trim().is_empty(), tr!(fr: "Enregistrer", en: "Save"), Btn::Primary) {
                        let saved = Key::new(kind, &self.storage.settings.shop_url, &self.shop.id_entry, &self.shop.secret_entry)
                            .and_then(|key| shop::save_key(&self.storage.root, &key).map_err(|error| error.to_string()));
                        self.status = match saved {
                            Ok(()) => {
                                crate::log::info(format!("{} key saved in maintenance", kind.name()));
                                self.shop.id_entry.clear();
                                self.shop.secret_entry.clear();
                                self.shop.key = None;
                                tr!(fr: "Clé enregistrée", en: "Key saved").into()
                            }
                            Err(error) => tr!(fr: format!("Clé non enregistrée : {error}"), en: format!("Key not saved: {error}")),
                        };
                    }
                    field(ui, &mut self.shop.secret_entry, 220.0, secret_hint, true, 200);
                });
            }
            divider(ui, pal);
            row(ui, pal, tr!(fr: "Champ de la date", en: "Date field"), tr!(fr: "Nom du champ rempli par le client. Vide : « Date de l’événement », « Date de location », « Date »…", en: "Name of the field the client fills in. Empty: “Event date”, “Rental date”, “Date”…"),
                |ui| field(ui, &mut self.storage.settings.shop_date_field, 260.0, tr!(fr: "automatique", en: "automatic"), false, 80));
            divider(ui, pal);
            row(ui, pal, tr!(fr: "Produits de location", en: "Rental products"), tr!(fr: "Références (SKU) séparées par des virgules. Vide : tout produit commandé avec une date.", en: "References (SKU) separated by commas. Empty: any product ordered with a date."),
                |ui| field(ui, &mut self.storage.settings.shop_products, 260.0, tr!(fr: "tous", en: "all"), false, 400));
            divider(ui, pal);
            let reading = self.shop.busy();
            row(ui, pal, tr!(fr: "Tester la boutique", en: "Test the shop"), tr!(fr: "Lit les commandes sans toucher au planning.", en: "Reads the orders without touching the planning."), |ui| {
                let label = if reading { tr!(fr: "Lecture…", en: "Reading…") } else { tr!(fr: "Tester", en: "Test") };
                if btn_enabled(ui, pal, key.is_some() && !reading, label, Btn::Secondary) { self.start_shop_reading(ui.ctx(), true); }
            });
            self.shop_note(ui, pal);
        });
    }
}
