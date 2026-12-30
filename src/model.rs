// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
use serde::{Deserialize, Serialize};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub event_name: String,
    /// Selected folder in the installed themes directory; never a filesystem path.
    pub theme_id: String,
    pub frame_path: String,
    pub camera_index: u32,
    /// Camera provider of an operator's build (`docs/EXTENSIONS.md`); empty = webcam.
    pub camera_provider: String,
    pub shots_per_session: u8,
    pub photo_timeout_seconds: u16,
    pub session_limit: u32,
    pub print_enabled: bool,
    pub printer_name: String,
    pub admin_pin_hash: String,
    pub demo_mode: bool,
    pub fullscreen: bool,
    /// Live-view frame rate. 30 by default; lower it on machines without a GPU,
    /// where every displayed frame is rendered by the CPU.
    pub live_fps: u8,
    /// Photo brightness asked of the camera, in thirds of a stop (-9..=9, 0 = as metered).
    /// Applied by cameras that can (`FrameSource::set_brightness`).
    pub brightness: i8,
    /// Touch keyboard of the maintenance: 0 automatic (hidden once a physical keyboard
    /// types), 1 always, 2 never (`docs/specs/TOUCH_KEYBOARD.md`).
    pub touch_keyboard: u8,
    /// Countdown before each photo, in seconds (3..=10, default 7).
    pub countdown_seconds: u8,
    /// Autofocus during the countdown (2 s before the photo). Off by default: in a dim room
    /// the camera's live-view autofocus hunts and can leave the photo blurred; the focus
    /// set once on the camera (lens on MF) is then more reliable.
    pub camera_autofocus: bool,
    /// Camera settings chosen in maintenance (ISO, speed, white balance…): see `camera::Tuning`.
    /// Absent = left to the camera.
    pub camera_controls: std::collections::BTreeMap<String, u32>,
    /// Prints per roll of the printer's paper (and ribbon), 0 = not counted
    /// (`docs/specs/PRINTER_STATUS.md`).
    pub paper_roll_capacity: u16,
    /// Printer drawn on the printer card's animation (`kiosk/printer_3d.rs`): "" recognised
    /// from the queue, "generic", or an id of `printer_models::MODELS`.
    pub printer_model: String,
    /// Copy the photos to a USB key when one is plugged in (`docs/specs/USB_BACKUP.md`).
    pub usb_backup: bool,
    /// Inactivity before the attract screen ("veille") replaces the live view.
    pub sleep_minutes: u16,
    /// While asleep, wake up to the live view when someone walks up to the booth.
    pub wake_on_motion: bool,
    /// Most copies a guest can order for one photo (still capped by the event quota).
    pub max_copies: u8,
    /// Bumped when a new default must be applied once to existing installations.
    pub defaults_version: u8,
    /// Scheduled events: photos taken during an event's hours are stored in its
    /// own folder and count against its own print quota. Outside every slot the
    /// default event (`event_name`) applies.
    pub events: Vec<EventSlot>,
    /// Event chosen by hand in maintenance (« Utiliser maintenant », to test or to run an
    /// event outside its hours): its folder (`EventSlot::folder`). Empty: the schedule decides.
    pub active_event: String,
    /// Last successful « Synchroniser avec le site » (`YYYY-MM-DD HH:MM`, local time).
    pub site_synced_at: String,
    /// Burst mode offered on the live view (« Une photo » stays preselected): one countdown,
    /// then `burst_count` quick photos and a picker.
    pub burst_enabled: bool,
    pub burst_count: u8,
    /// Several photos on one print (`docs/specs/COLLAGE.md`), offered on the live view next
    /// to the other modes. Off by default.
    pub collage_enabled: bool,
    pub collage_layout: crate::collage::CollageLayout,
    /// Video guest book (`docs/specs/GUEST_BOOK.md`): unlocked in maintenance, off by default.
    pub guestbook_enabled: bool,
    /// Longest message, 10…30 s; guests stop when they want.
    pub guestbook_max_seconds: u8,
    /// Shown to guests: "Un message pour …". Empty = current event's name.
    pub guestbook_recipient: String,
    /// Input device name; empty = system default.
    pub guestbook_mic: String,
    /// Operator's website receiving the event ZIP (`docs/specs/GALLERY_UPLOAD.md`).
    /// Empty = sending off (default). The booth key lives in its own file, not here.
    pub upload_url: String,
    /// Online shop whose paid orders fill the planning (`docs/specs/SHOP_ORDERS.md`). Off by
    /// default; its key lives in its own file, not here.
    pub shop_kind: crate::shop_orders::ShopKind,
    pub shop_url: String,
    /// Name of the shop's field holding the event date; empty: the usual names.
    pub shop_date_field: String,
    /// References (SKU) of the rental products, comma separated; empty: every dated product.
    pub shop_products: String,
    /// Last reading of the shop's orders (`YYYY-MM-DD HH:MM`, local time).
    pub shop_synced_at: String,
    /// Software gain ×1, ×2 or ×4 (Faible · Normale · Forte).
    pub guestbook_gain: u8,
    pub guestbook_playback_volume: u8,
    /// The reflex also films each message itself, to its memory card (`docs/specs/GUEST_BOOK.md` § 18).
    pub guestbook_film: bool,
    /// Print orientation: landscape (15×10), portrait (10×15) or the guests' choice.
    pub print_orientation: PrintOrientation,
    /// A frame PNG imported in maintenance replaces the theme's (stored in
    /// `<data>/frames/landscape.png` and `portrait.png`, never a free path).
    pub frame_landscape_custom: bool,
    pub frame_portrait_custom: bool,
    /// Interface language: the computer's (when available, else English) or a fixed one.
    pub language: crate::i18n::LanguageSetting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PrintOrientation {
    #[default]
    Landscape,
    Portrait,
    /// A small switch on the live view; landscape preselected at each session.
    Guest,
}

/// One scheduled event. Times are local; `end` at or before `start` means the
/// event runs past midnight (a wedding from 18:00 to 03:00).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventSlot {
    pub name: String,
    /// `YYYY-MM-DD`
    pub date: String,
    /// `HH:MM`
    pub start: String,
    /// `HH:MM`
    pub end: String,
    /// Last day (`YYYY-MM-DD`) for an event over several days (a rental from the 24th to
    /// the 26th); empty: the event ends on `date` or, past midnight, the next morning.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub end_date: String,
    /// Booking reference on the operator's website (`DB-…`) for an event brought by
    /// « Synchroniser » ; empty for an event made on the booth.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub reference: String,
    /// The booking's name on the website at the last sync: a name changed on the booth is
    /// kept until the website's own name changes.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub site_name: String,
    /// Prints sold with the website booking (`Some(0)`: digital package, no printing
    /// during this event); `None` for an event made on the booth.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prints: Option<u32>,
    /// Video guest book sold with the website booking; `None`: the booth's own setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guestbook: Option<bool>,
}

impl Default for EventSlot {
    fn default() -> Self {
        Self { name: crate::tr!(fr: "Nouvel événement", en: "New event").into(), date: chrono::Local::now().date_naive().format("%Y-%m-%d").to_string(),
            start: "14:00".into(), end: "02:00".into(), end_date: String::new(), reference: String::new(), site_name: String::new(), prints: None, guestbook: None }
    }
}

/// Events renamed or moved between two versions of the planning: `(before, after)` for each
/// event whose folder changed. Website events are matched by their booking reference; one
/// other event may be matched when it is the only one gone and the only one new.
pub fn moved_events(before: &[EventSlot], after: &[EventSlot]) -> Vec<(EventSlot, EventSlot)> {
    let mut moved = Vec::new();
    for old in before.iter().filter(|e| !e.reference.is_empty()) {
        if let Some(new) = after.iter().find(|e| e.reference == old.reference) {
            if new.folder() != old.folder() { moved.push((old.clone(), new.clone())); }
        }
    }
    let gone: Vec<&EventSlot> = before.iter().filter(|e| e.reference.is_empty() && !after.iter().any(|n| n.folder() == e.folder())).collect();
    let new: Vec<&EventSlot> = after.iter().filter(|e| e.reference.is_empty() && !before.iter().any(|o| o.folder() == e.folder())).collect();
    if let ([old], [new]) = (gone.as_slice(), new.as_slice()) {
        if before.len() == after.len() { moved.push(((*old).clone(), (*new).clone())); }
    }
    moved
}

/// A booking of this booth on the operator's website (`GET /api/booth/events`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteEvent {
    pub reference: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    /// Prints sold (0: none); `None` when the website does not say.
    pub prints: Option<u32>,
    /// Video guest book option; `None` when the website does not say.
    pub guestbook: Option<bool>,
}

/// Prints of a website booking after a sync, for the print ledger: `previous` is what the
/// last sync had set, so a quota changed by hand on the booth is recognised and kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncedQuota { pub event: String, pub previous: Option<u32>, pub prints: u32 }

/// What « Synchroniser » changed in the planning.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport { pub added: usize, pub updated: usize, pub removed: usize, pub quotas: Vec<SyncedQuota>, pub gone: Vec<String> }

/// Brings the website's bookings into the planning. A booking already there (same
/// reference) gets its dates, and its name when the website's name changed (a name set on
/// the booth is kept); hours set on the booth are kept. A new one becomes
/// an event from 10:00 on its first day to 12:00 on its last (rental pick-up to return).
/// An event that came from the website and is no longer listed there (cancelled, moved to
/// another booth) is removed if it has not started; events made on the booth, or brought by
/// another source (`from_source` is false for their reference), are never touched.
pub fn merge_site_events(events: &mut Vec<EventSlot>, site: &[SiteEvent], now: NaiveDateTime, from_source: impl Fn(&str) -> bool) -> SyncReport {
    let mut report = SyncReport::default();
    for booking in site {
        let date = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok();
        let (Some(start), Some(end)) = (date(&booking.start_date), date(&booking.end_date)) else { continue };
        let end_date = if end > start { end.format("%Y-%m-%d").to_string() } else { String::new() };
        let name: String = booking.name.trim().chars().take(80).collect();
        match events.iter_mut().find(|e| e.reference == booking.reference) {
            Some(slot) => {
                // Synced before names were tracked: a different name was set on the booth.
                if slot.site_name.is_empty() { slot.site_name = name.clone(); }
                let renamed_on_site = slot.site_name != name;
                let options = (booking.prints.or(slot.prints), booking.guestbook.or(slot.guestbook));
                let changed = renamed_on_site || slot.date != start.format("%Y-%m-%d").to_string() || slot.end_date != end_date || (slot.prints, slot.guestbook) != options;
                if let Some(prints) = booking.prints {
                    report.quotas.push(SyncedQuota { event: if renamed_on_site { name.clone() } else { slot.name.clone() }, previous: slot.prints, prints });
                }
                if changed {
                    if renamed_on_site { slot.name = name.clone(); slot.site_name = name; }
                    slot.date = start.format("%Y-%m-%d").to_string();
                    slot.end_date = end_date;
                    (slot.prints, slot.guestbook) = options;
                    report.updated += 1;
                }
            }
            None => {
                if let Some(prints) = booking.prints { report.quotas.push(SyncedQuota { event: name.clone(), previous: None, prints }); }
                events.push(EventSlot { name: name.clone(), date: start.format("%Y-%m-%d").to_string(), start: "10:00".into(), end: "12:00".into(),
                    end_date, reference: booking.reference.clone(), site_name: name, prints: booking.prints, guestbook: booking.guestbook });
                report.added += 1;
            }
        }
    }
    let before = events.len();
    let keep = |e: &EventSlot| e.reference.is_empty() || !from_source(&e.reference) || site.iter().any(|b| b.reference == e.reference) || e.window().0 <= now;
    report.gone = events.iter().filter(|e| !keep(e)).map(|e| e.reference.clone()).collect();
    events.retain(keep);
    report.removed = before - events.len();
    events.sort_by_key(|event| event.window().0);
    report
}

impl EventSlot {
    pub fn date(&self) -> NaiveDate {
        NaiveDate::parse_from_str(&self.date, "%Y-%m-%d").unwrap_or_else(|_| chrono::Local::now().date_naive())
    }
    /// Last calendar day the event occupies: `end_date` when it is later than `date`, else
    /// `date` (a party ending at 02:00 belongs to its evening, not to the next day).
    pub fn last_day(&self) -> NaiveDate {
        NaiveDate::parse_from_str(&self.end_date, "%Y-%m-%d").ok().filter(|d| *d > self.date()).unwrap_or_else(|| self.date())
    }
    /// The event is shown on this day in the maintenance calendar.
    pub fn on_day(&self, day: NaiveDate) -> bool { self.date() <= day && day <= self.last_day() }
    pub fn start_time(&self) -> NaiveTime { parse_time(&self.start, 14) }
    pub fn end_time(&self) -> NaiveTime { parse_time(&self.end, 2) }

    /// When the event is in use: its whole days, from midnight on `date` to 06:00 the morning
    /// after its last day (a party goes on past midnight). No hours to set: once the booth is
    /// on during an event's day, that event is used and it prints. `start` and `end` are still
    /// stored (they come from the website) but no longer decide anything.
    pub fn window(&self) -> (NaiveDateTime, NaiveDateTime) {
        let start = self.date().and_time(NaiveTime::MIN);
        let end = (self.last_day() + chrono::Duration::days(1)).and_time(NaiveTime::from_hms_opt(EVENT_NIGHT_END_HOUR, 0, 0).expect("valid hour"));
        (start, end)
    }

    pub fn contains(&self, now: NaiveDateTime) -> bool {
        let (start, end) = self.window();
        start <= now && now < end
    }

    /// Folder name: `2026-11-14-mariage-lea-hugo`.
    pub fn folder(&self) -> String {
        format!("{}-{}", self.date().format("%Y-%m-%d"), slug(&self.name))
    }
}

/// An event stays in use until this hour the morning after its last day.
pub const EVENT_NIGHT_END_HOUR: u32 = 6;

fn parse_time(value: &str, default_hour: u32) -> NaiveTime {
    NaiveTime::parse_from_str(value, "%H:%M")
        .unwrap_or_else(|_| NaiveTime::from_hms_opt(default_hour, 0, 0).expect("valid hour"))
}

/// The event photos are currently attached to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentEvent {
    pub name: String,
    /// Folder under `sessions/` (ASCII letters, digits and dashes only).
    pub folder: String,
    /// End of the scheduled slot; `None` for the default event.
    pub until: Option<NaiveDateTime>,
    /// Website booking (`DB-…`) of the event, empty for an event made on the booth: its
    /// frames are in `frames/events/<reference>/`.
    pub reference: String,
    /// Prints sold with the website booking (`Some(0)`: no printing during this event).
    pub prints: Option<u32>,
    /// Video guest book sold with the website booking; `None`: the booth's own setting.
    pub guestbook: Option<bool>,
}

/// Lowercase ASCII slug for folder names: accents dropped, never empty, ≤ 60 chars.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let c = match c {
            'à' | 'â' | 'ä' | 'á' | 'À' | 'Â' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'î' | 'ï' | 'í' | 'Î' | 'Ï' => 'i',
            'ô' | 'ö' | 'ó' | 'Ô' | 'Ö' => 'o',
            'ù' | 'û' | 'ü' | 'ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            other => other,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= 60 { break; }
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() { "evenement".into() } else { out }
}

/// Current `defaults_version`. 1: printing on by default (system default printer).
/// 2: burst mode offered by default.
pub const DEFAULTS_VERSION: u8 = 3;

impl Default for Settings {
    fn default() -> Self {
        Self {
            // New installation: named in the computer's language.
            event_name: match crate::i18n::LanguageSetting::Auto.resolve() { crate::i18n::Lang::Fr => "Votre événement", crate::i18n::Lang::En => "Your event" }.into(),
            // New installation: the bundled Christmas theme (« Noël », `themes/noel`); the
            // safe-mode and fallback theme stays `default` (« Party »).
            theme_id: "noel".into(),
            frame_path: String::new(),
            camera_index: 0,
            camera_provider: String::new(),
            shots_per_session: 1,
            photo_timeout_seconds: 30,
            session_limit: 0,
            print_enabled: true,
            printer_name: String::new(),
            admin_pin_hash: String::new(),
            demo_mode: false,
            fullscreen: true,
            live_fps: 30,
            brightness: 0,
            touch_keyboard: 0,
            countdown_seconds: 7,
            camera_autofocus: false,
            camera_controls: std::collections::BTreeMap::new(),
            paper_roll_capacity: 0,
            printer_model: String::new(),
            usb_backup: false,
            sleep_minutes: 5,
            wake_on_motion: true,
            max_copies: 10,
            defaults_version: DEFAULTS_VERSION,
            events: Vec::new(),
            active_event: String::new(),
            site_synced_at: String::new(),
            burst_enabled: true,
            burst_count: 5,
            collage_enabled: false,
            collage_layout: crate::collage::CollageLayout::Four,
            guestbook_enabled: false,
            guestbook_max_seconds: 30,
            guestbook_recipient: String::new(),
            guestbook_mic: String::new(),
            upload_url: String::new(),
            shop_kind: crate::shop_orders::ShopKind::None,
            shop_url: String::new(),
            shop_date_field: String::new(),
            shop_products: String::new(),
            shop_synced_at: String::new(),
            guestbook_gain: 2,
            guestbook_playback_volume: 80,
            guestbook_film: false,
            print_orientation: PrintOrientation::Landscape,
            frame_landscape_custom: false,
            frame_portrait_custom: false,
            language: crate::i18n::LanguageSetting::Auto,
        }
    }
}

impl Settings {
    /// Apply new defaults once to settings saved by an older version.
    /// Returns true when something changed (the caller saves).
    pub fn migrate(&mut self) -> bool {
        if self.defaults_version >= DEFAULTS_VERSION { return false; }
        if self.defaults_version < 1 { self.print_enabled = true; }
        if self.defaults_version < 2 { self.burst_enabled = true; }
        // 3: the photo screen goes back to the live view after 30 s, not 90.
        if self.defaults_version < 3 && self.photo_timeout_seconds == 90 { self.photo_timeout_seconds = 30; }
        self.defaults_version = DEFAULTS_VERSION;
        true
    }

    pub fn normalized(mut self) -> Self {
        self.shots_per_session = self.shots_per_session.clamp(1, 4);
        self.photo_timeout_seconds = self.photo_timeout_seconds.clamp(15, 300);
        self.camera_index = self.camera_index.min(20);
        self.camera_provider = self.camera_provider.trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(40).collect();
        self.camera_controls.retain(|key, _| key.len() <= 20);
        self.session_limit = self.session_limit.min(100_000);
        self.live_fps = self.live_fps.clamp(10, 30);
        self.brightness = self.brightness.clamp(-9, 9);
        if self.touch_keyboard > 2 { self.touch_keyboard = 0; }
        self.countdown_seconds = self.countdown_seconds.clamp(3, 10);
        self.sleep_minutes = self.sleep_minutes.clamp(1, 60);
        self.max_copies = self.max_copies.clamp(1, 10);
        self.burst_count = self.burst_count.clamp(3, 10);
        self.guestbook_max_seconds = (self.guestbook_max_seconds.clamp(10, 30) / 5) * 5;
        self.guestbook_recipient = self.guestbook_recipient.trim().chars().take(80).collect();
        self.guestbook_mic = self.guestbook_mic.chars().take(200).collect();
        self.upload_url = self.upload_url.trim().chars().take(200).collect();
        self.shop_url = self.shop_url.trim().chars().take(200).collect();
        self.shop_date_field = self.shop_date_field.trim().chars().take(80).collect();
        self.shop_products = self.shop_products.trim().chars().take(400).collect();
        self.guestbook_gain = match self.guestbook_gain { 0 | 1 => 1, 2 | 3 => 2, _ => 4 };
        self.guestbook_playback_volume = self.guestbook_playback_volume.min(100);
        self.events.truncate(100);
        self.events.sort_by_key(|event| event.window().0);
        for event in &mut self.events {
            event.name = event.name.trim().chars().take(80).collect();
            if event.name.is_empty() { event.name = crate::tr!(fr: "Événement", en: "Event").into(); }
            // Canonical forms: anything unparsable becomes a valid default.
            event.date = event.date().format("%Y-%m-%d").to_string();
            event.start = event.start_time().format("%H:%M").to_string();
            event.end = event.end_time().format("%H:%M").to_string();
            event.end_date = NaiveDate::parse_from_str(&event.end_date, "%Y-%m-%d").ok().filter(|d| *d > event.date())
                .map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default();
            event.reference = event.reference.trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(20).collect();
        }
        self
    }

    /// Scheduled event covering `now`, else the default event.
    pub fn current_event(&self, now: NaiveDateTime) -> CurrentEvent {
        // Chosen by hand: wins over the schedule, at least for the next day.
        if let Some(slot) = self.events.iter().find(|slot| !self.active_event.is_empty() && slot.folder() == self.active_event) {
            let until = slot.window().1.max(now + chrono::Duration::days(1));
            return CurrentEvent { name: slot.name.clone(), folder: slot.folder(), until: Some(until), reference: slot.reference.clone(), prints: slot.prints, guestbook: slot.guestbook };
        }
        if let Some(slot) = self.events.iter().find(|slot| slot.contains(now)) {
            return CurrentEvent { name: slot.name.clone(), folder: slot.folder(), until: Some(slot.window().1), reference: slot.reference.clone(), prints: slot.prints, guestbook: slot.guestbook };
        }
        CurrentEvent { name: self.event_name.clone(), folder: slug(&self.event_name), until: None, reference: String::new(), prints: None, guestbook: None }
    }

    /// Photos taken in one burst (1 when burst mode is off).
    pub fn burst_size(&self) -> u8 {
        if self.burst_enabled { self.burst_count.clamp(3, 10) } else { 1 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shot {
    pub filename: String,
    pub taken_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub event_name: String,
    /// Event folder under `sessions/`; empty for sessions saved before events
    /// existed (stored directly in `sessions/`).
    #[serde(default)]
    pub folder: String,
    pub id: String,
    pub started_at: String,
    pub shots: Vec<Shot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// Attract screen shown after inactivity ("veille"): static artwork, the
    /// camera only watches for someone walking up (4 frames/s, nothing displayed).
    Welcome,
    Ready,
    Countdown,
    Processing,
    Review,
    Admin,
    Error,
    /// Short thank-you after a session, then back to Welcome.
    Thanks,
    /// After a burst: carousel to pick photos and copies per photo.
    Pick,
    /// Guest book: microphone test with a live level meter.
    MicCheck,
    /// Guest book: 3 s countdown, then the video message is recorded.
    Recording,
    /// Guest book: the message plays back once; keep it or record again.
    MessageReview,
}

pub fn data_root() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("BoothSoft")
}

#[cfg(test)]
mod theme_setting_tests {
    use super::Settings;

    #[test]
    fn events_cover_their_whole_day_and_the_night_after() {
        use chrono::NaiveDate;
        let slot = super::EventSlot { name: "Mariage Léa & Hugo".into(), date: "2026-11-14".into(), start: "18:00".into(), end: "03:00".into(), ..Default::default() };
        let at = |d: u32, h: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap().and_hms_opt(h, 0, 0).unwrap();
        // The hours typed do not matter: the whole day, then the night until 06:00.
        assert!(!slot.contains(at(13, 23)));
        assert!(slot.contains(at(14, 0)));
        assert!(slot.contains(at(14, 9)));
        assert!(slot.contains(at(15, 5)));
        assert!(!slot.contains(at(15, 6)));
        assert_eq!(slot.folder(), "2026-11-14-mariage-lea-hugo");
        let settings = Settings { events: vec![slot], ..Settings::default() };
        assert_eq!(settings.current_event(at(14, 20)).name, "Mariage Léa & Hugo");
        assert_eq!(settings.current_event(at(16, 20)).name, settings.event_name);
    }

    #[test]
    fn slugs_are_safe_folder_names() {
        assert_eq!(super::slug("../../etc"), "etc");
        assert_eq!(super::slug("   "), "evenement");
        assert!(super::slug(&"é".repeat(200)).len() <= 60);
    }

    #[test]
    fn older_settings_default_to_bundled_theme() {
        let settings: Settings = serde_json::from_str(r#"{"event_name":"Legacy event"}"#)
            .expect("old settings should remain compatible");
        assert_eq!(settings.theme_id, "noel");
    }

    #[test]
    fn selected_theme_survives_settings_serialization() {
        let settings = Settings { theme_id: "my-brand".into(), ..Settings::default() };
        let data = serde_json::to_string(&settings).expect("serialize settings");
        let restored: Settings = serde_json::from_str(&data).expect("restore settings");
        assert_eq!(restored.theme_id, "my-brand");
    }

    #[test]
    fn calendar_days_of_an_event() {
        use super::EventSlot;
        use chrono::NaiveDate;
        let day = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d").expect("date");
        // Past midnight: still only its evening.
        let party = EventSlot { date: "2026-12-24".into(), start: "18:00".into(), end: "02:00".into(), ..EventSlot::default() };
        assert!(party.on_day(day("2026-12-24")));
        assert!(!party.on_day(day("2026-12-25")));
        // Rental over several days: every day up to `end_date`.
        let rental = EventSlot { end_date: "2026-12-26".into(), ..party.clone() };
        assert!(rental.on_day(day("2026-12-25")) && rental.on_day(day("2026-12-26")));
        assert!(!rental.on_day(day("2026-12-23")) && !rental.on_day(day("2026-12-27")));
        // An end date before the start is ignored.
        let odd = EventSlot { end_date: "2026-12-20".into(), ..party };
        assert_eq!(odd.last_day(), day("2026-12-24"));
    }

    #[test]
    fn site_events_join_the_planning() {
        use super::{merge_site_events, EventSlot, SiteEvent};
        let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 12).unwrap().and_hms_opt(18, 0, 0).unwrap();
        let mut events = vec![EventSlot { name: "Local".into(), date: "2026-12-20".into(), ..Default::default() },
            EventSlot { name: "Annulé".into(), date: "2026-12-30".into(), reference: "DB-OLD".into(), ..Default::default() }];
        let site = vec![SiteEvent { reference: "DB-2M5ANC".into(), name: "Noël en famille".into(), start_date: "2026-12-24".into(), end_date: "2026-12-26".into(), prints: Some(300), guestbook: Some(true) }];
        let report = merge_site_events(&mut events, &site, now, |_| true);
        assert_eq!((report.added, report.updated, report.removed), (1, 0, 1));
        assert_eq!(report.gone, ["DB-OLD"]);
        assert_eq!(report.quotas, [super::SyncedQuota { event: "Noël en famille".into(), previous: None, prints: 300 }]);
        // The same answer again changes nothing; more prints sold on the site are passed on.
        assert_eq!(merge_site_events(&mut events, &site, now, |_| true).updated, 0);
        let more = vec![SiteEvent { prints: Some(600), ..site[0].clone() }];
        let again = merge_site_events(&mut events, &more, now, |_| true);
        assert_eq!((again.updated, again.quotas[0].previous, again.quotas[0].prints), (1, Some(300), 600));
        assert_eq!(merge_site_events(&mut events, &site, now, |_| true).quotas[0].previous, Some(600));
        let noel = events.iter().find(|e| e.reference == "DB-2M5ANC").unwrap();
        let (start, end) = noel.window();
        assert_eq!(start.to_string(), "2026-12-24 00:00:00");
        assert_eq!(end.to_string(), "2026-12-27 06:00:00");
        assert!(events.iter().any(|e| e.name == "Local"));
        // Hours set on the booth survive a new sync; a renamed booking is updated.
        events.iter_mut().find(|e| e.reference == "DB-2M5ANC").unwrap().start = "16:00".into();
        let renamed = vec![SiteEvent { name: "Noël".into(), ..site[0].clone() }];
        assert_eq!(merge_site_events(&mut events, &renamed, now, |_| true).updated, 1);
        let noel = events.iter().find(|e| e.reference == "DB-2M5ANC").unwrap();
        assert_eq!((noel.name.as_str(), noel.start.as_str()), ("Noël", "16:00"));
        // Renamed on the booth: kept while the website's name stays the same.
        events.iter_mut().find(|e| e.reference == "DB-2M5ANC").unwrap().name = "Noël 2026".into();
        assert_eq!(merge_site_events(&mut events, &renamed, now, |_| true).updated, 0);
        assert_eq!(events.iter().find(|e| e.reference == "DB-2M5ANC").unwrap().name, "Noël 2026");
        // Synced before names were tracked, and renamed on the booth: kept too.
        let slot = events.iter_mut().find(|e| e.reference == "DB-2M5ANC").unwrap();
        slot.site_name.clear();
        merge_site_events(&mut events, &renamed, now, |_| true);
        assert_eq!(events.iter().find(|e| e.reference == "DB-2M5ANC").unwrap().name, "Noël 2026");
    }


    #[test]
    fn the_shop_and_the_website_never_remove_each_other_s_events() {
        use super::{merge_site_events, EventSlot, SiteEvent};
        use crate::shop_orders::{is_shop_reference, ShopKind};
        let now = "2026-12-20T12:00:00".parse().unwrap();
        let slot = |reference: &str| EventSlot { name: reference.into(), date: "2026-12-30".into(), reference: reference.into(), ..Default::default() };
        let left = |events: &[EventSlot]| events.iter().map(|e| e.reference.clone()).collect::<Vec<_>>();
        let all = vec![slot(""), slot("DB-1"), slot("WOO-1"), slot("WOO-2")];
        let order = SiteEvent { reference: "WOO-2".into(), name: "Léa".into(), start_date: "2026-12-30".into(), end_date: "2026-12-30".into(), prints: None, guestbook: None };
        let mut events = all.clone();
        let report = merge_site_events(&mut events, &[order], now, |r| r.starts_with(ShopKind::WooCommerce.prefix()));
        assert_eq!((left(&events), report.gone), (vec![String::new(), "DB-1".into(), "WOO-2".into()], vec!["WOO-1".to_owned()]));
        let mut events = all;
        merge_site_events(&mut events, &[], now, |r| !is_shop_reference(r));
        assert_eq!(left(&events), ["", "WOO-1", "WOO-2"]);
    }

    #[test]
    fn an_event_chosen_by_hand_wins_over_the_schedule() {
        use super::{EventSlot, Settings};
        let noel = EventSlot { name: "Noël en famille".into(), date: "2026-12-24".into(), ..Default::default() };
        let mut settings = Settings { events: vec![noel.clone()], ..Settings::default() };
        let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 12).unwrap().and_hms_opt(18, 0, 0).unwrap();
        assert_eq!(settings.current_event(now).name, settings.event_name);
        settings.active_event = noel.folder();
        let current = settings.current_event(now);
        assert_eq!((current.name.as_str(), current.folder), ("Noël en famille", noel.folder()));
        // A chosen event that was deleted no longer counts.
        settings.events.clear();
        assert_eq!(settings.current_event(now).name, settings.event_name);
    }


    #[test]
    fn renamed_events_are_recognised() {
        use super::{moved_events, EventSlot};
        let site = EventSlot { name: "Noël en famille".into(), date: "2026-12-24".into(), reference: "DB-2M5ANC".into(), ..Default::default() };
        let local = EventSlot { name: "Mariage".into(), date: "2026-11-14".into(), ..Default::default() };
        let other = EventSlot { name: "Gala".into(), date: "2026-11-20".into(), ..Default::default() };
        let before = vec![site.clone(), local.clone(), other.clone()];
        let after = vec![EventSlot { name: "Noël 2026".into(), ..site.clone() }, EventSlot { date: "2026-11-15".into(), ..local.clone() }, other.clone()];
        let moved = moved_events(&before, &after);
        assert_eq!(moved.len(), 2);
        assert_eq!((moved[0].0.name.as_str(), moved[0].1.name.as_str()), ("Noël en famille", "Noël 2026"));
        assert_eq!(moved[1].1.folder(), "2026-11-15-mariage");
        // A deleted event and a new one are not a rename.
        assert!(moved_events(&before, &[site.clone(), other.clone()]).is_empty());
        let both = [local.clone(), other];
        assert!(moved_events(std::slice::from_ref(&local), &both).is_empty());
    }

}
