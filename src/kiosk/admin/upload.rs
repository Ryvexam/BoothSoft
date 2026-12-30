// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Maintenance › Système › Site & boutique: sending an event's photos to the operator's website
//! (`docs/specs/GALLERY_UPLOAD.md`). Zipping, hashing and HTTP run on the `bs-upload`
//! thread; the page only reads progress counters and a channel.

use super::*;
use crate::gallery_upload::{self as upload, Failure, Phase, Prepared, Published, Server, Started};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering},
    mpsc::{sync_channel, Receiver},
};

/// State of the upload settings and of the sending in progress. Reset when maintenance closes.
#[derive(Default)]
pub struct UploadAdmin {
    /// Saved key, loaded on first display (`None` = not loaded yet).
    key: Option<Option<String>>,
    key_entry: String,
    ping: Option<Receiver<Result<upload::Ping, Failure>>>,
    job: Option<Job>,
    pair: Option<Pair>,
    /// « Télécharger le cadre » in progress: booking and downloaded files.
    frames: Option<Receiver<Result<FramesFetched, Failure>>>,
    /// Booking whose frames are being downloaded (`None`: the next one).
    frames_for: Option<String>,
    /// « Aperçu » of an event's frames over a photo.
    preview: Option<FramePreview>,
    /// « Synchroniser » in progress.
    sync: Option<Receiver<Result<SyncResult, Failure>>>,
}

/// « Synchroniser » : the bookings, the number of frame files updated, the refusals.
type SyncResult = (Vec<crate::model::SiteEvent>, usize, Vec<String>);

/// Preview of an event's frames: computed on a worker thread, then shown in a dialog.
struct FramePreview {
    name: String,
    rx: Option<Receiver<Vec<(bool, egui::ColorImage)>>>,
    textures: Vec<(bool, egui::TextureHandle)>,
}

/// Frames of one booking brought up to date in `frames/events/<reference>/`.
struct FramesFetched {
    booking: upload::Booking,
    /// Orientations present now (landscape, portrait).
    present: (bool, bool),
    changed: usize,
}

/// QR code modules: width and dark cells.
type Qr = (usize, Vec<bool>);

/// « Connecter avec un QR code » in progress: the website's QR code, then the key.
struct Pair {
    rx: Receiver<PairMsg>,
    cancel: Arc<AtomicBool>,
    shown: Option<(upload::Pairing, Option<Qr>)>,
}

enum PairMsg {
    Started(upload::Pairing),
    Done(Result<(String, String), Failure>),
}

impl Drop for Pair {
    // Leaving maintenance or cancelling stops the waiting thread.
    fn drop(&mut self) { self.cancel.store(true, Ordering::Relaxed); }
}

impl UploadAdmin {
    pub fn job_idle(&self) -> bool { self.job.is_none() }
    pub fn busy(&self) -> bool { self.ping.is_some() || self.pair.is_some() || self.frames.is_some() || self.sync.is_some() || self.job.as_ref().is_some_and(|job| job.rx.is_some()) }
}

struct Job {
    folder: String,
    server: Server,
    stage: Stage,
    rx: Option<Receiver<Msg>>,
    phase: Arc<AtomicU8>,
    done: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    code: String,
    error: String,
    prepared: Option<Prepared>,
    started: Option<Started>,
}

enum Stage { Preparing, Code, Starting, Confirm, Sending, Done(Published, Option<(usize, Vec<bool>)>), Failed }

enum Msg {
    Prepared(Result<Prepared, String>),
    Started(Result<Started, Failure>),
    Sent(Result<Published, Failure>),
}

fn phase_code(phase: Phase) -> u8 { match phase { Phase::Zip => 0, Phase::Hash => 1, Phase::Send => 2, Phase::Publish => 3 } }

impl Job {
    /// Runs `work` on the upload thread; its answer arrives through `rx`.
    fn spawn(&mut self, ctx: &egui::Context, work: impl FnOnce(&dyn Fn(Phase, u64, u64), &AtomicBool) -> Msg + Send + 'static) {
        let (tx, rx) = sync_channel(1);
        let (phase, done, total, cancel) = (Arc::clone(&self.phase), Arc::clone(&self.done), Arc::clone(&self.total), Arc::clone(&self.cancel));
        let wake = ctx.clone();
        let spawned = std::thread::Builder::new().name("bs-upload".into()).spawn(move || {
            let report = |p: Phase, d: u64, t: u64| {
                phase.store(phase_code(p), Ordering::Relaxed);
                done.store(d, Ordering::Relaxed);
                total.store(t, Ordering::Relaxed);
                wake.request_repaint_after(Duration::from_millis(100));
            };
            let _ = tx.send(work(&report, &cancel));
            wake.request_repaint_after(Duration::from_millis(1));
        });
        match spawned {
            Ok(_) => self.rx = Some(rx),
            Err(error) => { self.error = error.to_string(); self.stage = Stage::Failed; }
        }
    }

    fn clean(&self) {
        if let Some(prepared) = &self.prepared { let _ = std::fs::remove_file(&prepared.zip); }
    }
}

impl Kiosk {
    pub(super) fn upload_key(&mut self) -> Option<String> {
        if self.upload.key.is_none() { self.upload.key = Some(upload::load_key(&self.storage.root)); }
        self.upload.key.clone().flatten()
    }

    /// Address and key both set: the « Envoyer en ligne » buttons appear.
    pub(super) fn upload_ready(&mut self) -> bool {
        !self.storage.settings.upload_url.trim().is_empty() && self.upload_key().is_some()
    }

    pub(super) fn upload_busy(&self) -> bool { self.upload.busy() }

    /// Settings card: website address, booth key, connection test.
    pub(super) fn card_gallery_upload(&mut self, ui: &mut egui::Ui, pal: &Pal) {
        if let Some(result) = self.upload.ping.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.upload.ping = None;
            self.status = match result {
                Ok(ping) if ping.two_factor => tr!(fr: format!("Connexion réussie : {}", ping.booth), en: format!("Connected: {}", ping.booth)),
                Ok(ping) => tr!(fr: format!("Connexion réussie ({}), mais la double authentification n'est pas activée sur le site : les envois seront refusés.", ping.booth),
                                en: format!("Connected ({}), but two-factor authentication is off on the website: sendings will be refused.", ping.booth)),
                Err(failure) => tr!(fr: format!("Connexion impossible : {failure}"), en: format!("Connection failed: {failure}")),
            };
        }
        self.poll_pairing();
        let key = self.upload_key();
        let address = self.storage.settings.upload_url.trim();
        let summary = match (address.is_empty(), key.is_some()) {
            (true, _) => tr!(fr: "Non relié", en: "Not linked").to_owned(),
            (false, true) => tr!(fr: format!("Relié : {address}"), en: format!("Linked: {address}")),
            (false, false) => tr!(fr: format!("{address} · il manque la clé de la borne"), en: format!("{address} · the booth key is missing")),
        };
        fold(ui, pal, "site", tr!(fr: "Votre site", en: "Your website"), &summary, self.upload.pair.is_some(), |ui| {
            ui.label(text(tr!(fr: "Facultatif. Après l'événement, envoie le ZIP de l'événement à votre site, qui publie une galerie privée pour le client. Seule sortie réseau de la borne, toujours à la main.",
                 en: "Optional. After the event, sends the event's ZIP to your website, which publishes a private gallery for the client. The booth's only network exit, always by hand."), 14.0, pal.muted));
            row(ui, pal, tr!(fr: "Adresse du site", en: "Website address"), tr!(fr: "Vide : envoi désactivé.", en: "Empty: sending off."), |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.storage.settings.upload_url)
                    .font(ui::body(17.0)).desired_width(300.0).margin(Vec2::new(12.0, 10.0)).hint_text("https://…").char_limit(200));
            });
            divider(ui, pal);
            match &key {
                Some(saved) => {
                    let masked = upload::mask(saved);
                    row(ui, pal, tr!(fr: "Clé de la borne", en: "Booth key"), &masked, |ui| {
                        if btn(ui, pal, tr!(fr: "Oublier la clé", en: "Forget the key"), Btn::Danger).clicked() {
                            self.status = match upload::forget_key(&self.storage.root) {
                                Ok(()) => { crate::log::info("Upload key forgotten in maintenance"); tr!(fr: "Clé oubliée", en: "Key forgotten").into() }
                                Err(error) => tr!(fr: format!("Impossible d'oublier la clé : {error}"), en: format!("Cannot forget the key: {error}")),
                            };
                            self.upload.key = None;
                        }
                    });
                }
                None => {
                    row(ui, pal, tr!(fr: "Clé de la borne", en: "Booth key"), tr!(fr: "Créée sur le site (bsk_…), affichée une seule fois.", en: "Created on the website (bsk_…), shown only once."), |ui| {
                        let valid = upload::valid_key(&self.upload.key_entry).is_ok();
                        if btn_enabled(ui, pal, valid, tr!(fr: "Enregistrer", en: "Save"), Btn::Primary) {
                            self.status = match upload::save_key(&self.storage.root, &self.upload.key_entry) {
                                Ok(()) => { crate::log::info("Upload key saved in maintenance"); tr!(fr: "Clé enregistrée", en: "Key saved").into() }
                                Err(error) => tr!(fr: format!("Clé non enregistrée : {error}"), en: format!("Key not saved: {error}")),
                            };
                            self.upload.key_entry.clear();
                            self.upload.key = None;
                        }
                        ui.add(egui::TextEdit::singleline(&mut self.upload.key_entry).password(true)
                            .font(ui::body(17.0)).desired_width(240.0).margin(Vec2::new(12.0, 10.0)).hint_text("bsk_…").char_limit(200));
                    });
                }
            }
            divider(ui, pal);
            self.pairing_row(ui, pal, key.is_some());
            divider(ui, pal);
            let testing = self.upload.ping.is_some();
            row(ui, pal, tr!(fr: "Tester la connexion", en: "Test the connection"), tr!(fr: "Vérifie l'adresse et la clé.", en: "Checks the address and the key."), |ui| {
                let label = if testing { tr!(fr: "Test…", en: "Testing…") } else { tr!(fr: "Tester", en: "Test") };
                if btn_enabled(ui, pal, key.is_some() && !testing, label, Btn::Secondary) {
                    match Server::new(&self.storage.settings.upload_url, key.as_deref().unwrap_or_default()) {
                        Ok(server) => {
                            let (tx, rx) = sync_channel(1);
                            let wake = ui.ctx().clone();
                            if std::thread::Builder::new().name("bs-upload-ping".into()).spawn(move || {
                                let _ = tx.send(upload::ping(&server));
                                wake.request_repaint_after(Duration::from_millis(1));
                            }).is_ok() { self.upload.ping = Some(rx); }
                        }
                        Err(error) => self.status = error,
                    }
                }
            });
        });
    }

    /// Format du tirage › « Cadre de l'événement » : downloads the frames chosen on the website
    /// for the booth's current or next booking (landscape, portrait) and installs them like an
    /// imported PNG (`docs/specs/EVENT_FRAMES.md` § 11).
    /// Planning › « Synchroniser avec le site » : adds and updates the website's bookings of this booth.
    pub(super) fn site_sync_button(&mut self, ui: &mut egui::Ui, pal: &Pal) {
        if let Some(result) = self.upload.sync.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.upload.sync = None;
            self.status = match result {
                Err(failure) => tr!(fr: format!("Synchronisation impossible : {failure}"), en: format!("Sync failed: {failure}")),
                Ok((site, frames, refused)) => {
                    self.storage.settings.site_synced_at = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
                    let (report, saved, quotas) = self.apply_bookings(ui.ctx(), &site, |reference| !crate::shop_orders::is_shop_reference(reference));
                    crate::log::info(format!("Site sync: {} bookings, {} added, {} updated, {} removed, {} frame file(s) updated, {} quota(s) set, saved {saved}, refused [{}]", site.len(), report.added, report.updated, report.removed, frames, quotas, refused.join(" | ")));
                    let mut message = tr!(fr: format!("Synchronisé : {} location(s), {} ajoutée(s), {} mise(s) à jour, {} retirée(s), {} cadre(s) téléchargé(s), {} quota(s) de tirages réglé(s).", site.len(), report.added, report.updated, report.removed, frames, quotas),
                        en: format!("Synced: {} booking(s), {} added, {} updated, {} removed, {} frame(s) downloaded, {} print quota(s) set.", site.len(), report.added, report.updated, report.removed, frames, quotas));
                    if !saved { message.push_str(tr!(fr: " Non enregistré : corrigez les réglages puis enregistrez.", en: " Not saved: fix the settings, then save.")); }
                    if !refused.is_empty() { message.push_str(&tr!(fr: format!(" Refusé : {}", refused.join(" ; ")), en: format!(" Refused: {}", refused.join("; ")))); }
                    message
                }
            };
        }
        let ready = self.upload_ready();
        // A shop and no website: only the shop's button.
        if !ready && self.storage.settings.shop_kind != crate::shop_orders::ShopKind::None { return; }
        let syncing = self.upload.sync.is_some();
        let label = if syncing { tr!(fr: "Synchronisation…", en: "Syncing…") } else { tr!(fr: "⟳  Synchroniser avec le site", en: "⟳  Sync with the website") };
        if btn_enabled(ui, pal, ready && !syncing, label, Btn::Secondary) {
            if let Some(server) = self.site_server() {
                let (tx, rx) = sync_channel(1);
                let wake = ui.ctx().clone();
                let root = self.storage.root.clone();
                if std::thread::Builder::new().name("bs-site-sync".into()).spawn(move || {
                    // The planning, then each booking's frames (only those that changed).
                    let result = upload::site_events(&server).map(|events| {
                        let (mut changed, mut refused) = (0, Vec::new());
                        for (event, links) in &events {
                            match sync_event_frames(&server, &root, &event.reference, links) {
                                Ok((n, _)) => changed += n,
                                Err(failure) => refused.push(format!("{} : {failure}", event.name)),
                            }
                        }
                        (events.into_iter().map(|(event, _)| event).collect(), changed, refused)
                    });
                    let _ = tx.send(result);
                    wake.request_repaint_after(Duration::from_millis(1));
                }).is_ok() { self.upload.sync = Some(rx); }
            }
        }
        if !ready {
            ui.label(text(tr!(fr: "Réglez d'abord l'envoi en ligne (Système › Site & boutique).", en: "Set up online sending first (System › Website & shop)."), 13.0, pal.muted));
        } else if !self.storage.settings.site_synced_at.is_empty() {
            ui.label(text(tr!(fr: format!("Dernière synchronisation : {}", self.storage.settings.site_synced_at), en: format!("Last sync: {}", self.storage.settings.site_synced_at)), 13.0, pal.muted));
        } else {
            ui.label(text(tr!(fr: "Jamais synchronisé avec le site.", en: "Never synced with the website."), 13.0, pal.muted));
        }
    }

    /// Bookings of the website or of the shop into the planning, saved at once: a sync must
    /// not be lost by leaving maintenance without saving. Returns what changed, whether it was
    /// saved, and the number of print quotas set.
    pub(super) fn apply_bookings(&mut self, ctx: &egui::Context, bookings: &[crate::model::SiteEvent], from_source: impl Fn(&str) -> bool) -> (crate::model::SyncReport, bool, usize) {
        let now = chrono::Local::now().naive_local();
        // The event chosen by hand stays chosen when the site moves or renames it.
        let active = self.storage.settings.active_event.clone();
        let active_ref = self.storage.settings.events.iter().find(|e| !active.is_empty() && e.folder() == active).map(|e| e.reference.clone()).filter(|r| !r.is_empty());
        let report = crate::model::merge_site_events(&mut self.storage.settings.events, bookings, now, from_source);
        if let Some(event) = active_ref.and_then(|r| self.storage.settings.events.iter().find(|e| e.reference == r)) {
            self.storage.settings.active_event = event.folder();
        }
        self.frame_path_loaded.clear();
        // Frames of bookings that left the planning (cancelled, moved to another booth).
        for reference in &report.gone {
            if let Some(dir) = upload::event_frame_file(&self.storage.root, reference, false).and_then(|p| p.parent().map(std::path::Path::to_path_buf)) {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
        // (A renamed booking's photos and quota follow at that moment.)
        let saved = self.save_admin_settings(ctx);
        let quotas = self.apply_synced_quotas(&report.quotas);
        (report, saved, quotas)
    }

    /// Prints sold on the website become the event's print quota. A quota changed by hand on
    /// the booth (different from what the last sync had set) is kept. Returns how many were set.
    fn apply_synced_quotas(&mut self, quotas: &[crate::model::SyncedQuota]) -> usize {
        let path = self.storage.root.join("print-ledger.json");
        let mut set = 0;
        for quota in quotas.iter().filter(|q| q.prints > 0) {
            let current = self.print_ledger.events.get(&quota.event).map_or(0, |e| e.included);
            if current == quota.prints || !(current == 0 || Some(current) == quota.previous) { continue; }
            let outstanding = self.print_jobs.outstanding(&quota.event);
            match self.print_ledger.update_included(&quota.event, quota.prints, outstanding, &path) {
                Ok(()) => set += 1,
                Err(error) => crate::log::info(format!("Print quota of {} not set to {}: {error}", quota.event, quota.prints)),
            }
        }
        set
    }

    fn site_server(&mut self) -> Option<Server> {
        let key = self.upload_key().unwrap_or_default();
        match Server::new(&self.storage.settings.upload_url, &key) {
            Ok(server) => Some(server),
            Err(error) => { self.status = error; None }
        }
    }

    /// Starts downloading the frames of one booking (`Some(reference)`) or of the next one.
    pub(super) fn start_frames_download(&mut self, ctx: &egui::Context, reference: Option<String>) {
        if self.upload.frames.is_some() { return; }
        let Some(server) = self.site_server() else { return };
        let root = self.storage.root.clone();
        let (tx, rx) = sync_channel(1);
        let wake = ctx.clone();
        let wanted = reference.clone();
        if std::thread::Builder::new().name("bs-frames".into()).spawn(move || {
            let _ = tx.send(fetch_frames(&server, &root, wanted.as_deref()));
            wake.request_repaint_after(Duration::from_millis(1));
        }).is_ok() { self.upload.frames = Some(rx); self.upload.frames_for = reference; }
    }

    /// Planning › « Aperçu » : the event's frames over the last photo taken (or a test image).
    pub(super) fn start_frame_preview(&mut self, ctx: &egui::Context, reference: &str, name: &str) {
        let files: Vec<(bool, std::path::PathBuf)> = [false, true].into_iter()
            .filter_map(|portrait| upload::event_frame_file(&self.storage.root, reference, portrait).filter(|p| p.is_file()).map(|p| (portrait, p))).collect();
        if files.is_empty() {
            self.status = tr!(fr: "Pas encore de cadre pour cet événement : synchronisez ou téléchargez les cadres.", en: "No frame for this event yet: sync or download the frames.").into();
            return;
        }
        let sessions = self.storage.root.join("sessions");
        let (tx, rx) = sync_channel(1);
        let wake = ctx.clone();
        if std::thread::Builder::new().name("bs-frame-preview".into()).spawn(move || {
            let photo = latest_photo(&sessions).unwrap_or_else(crate::camera::demo_frame);
            let images = files.iter().filter_map(|(portrait, path)| {
                let frame = crate::compositor::load_print_frame(path).ok()?;
                let print = crate::compositor::compose(&photo, Some(&frame));
                let small = crate::compositor::fit_within(&print, 900).unwrap_or(print);
                Some((*portrait, egui::ColorImage::from_rgb([small.width() as usize, small.height() as usize], small.as_raw())))
            }).collect();
            let _ = tx.send(images);
            wake.request_repaint_after(Duration::from_millis(1));
        }).is_ok() {
            self.upload.preview = Some(FramePreview { name: name.to_owned(), rx: Some(rx), textures: Vec::new() });
        }
    }

    /// The preview dialog, over the maintenance page.
    pub(super) fn render_frame_preview(&mut self, ctx: &egui::Context, full: Rect, pal: &Pal) {
        let Some(preview) = self.upload.preview.as_mut() else { return };
        if let Some(images) = preview.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            preview.rx = None;
            preview.textures = images.into_iter().map(|(portrait, image)| (portrait, ctx.load_texture(if portrait { "frame-preview-portrait" } else { "frame-preview-landscape" }, image, egui::TextureOptions::LINEAR))).collect();
        }
        let mut close = false;
        let outside = modal(ctx, "frame-preview", full, pal, (full.width() - 80.0).min(1100.0), |ui| {
            ui.label(RichText::new(tr!(fr: format!("Aperçu du tirage · {}", preview.name), en: format!("Print preview · {}", preview.name))).font(ui::display(26.0)).color(pal.ink));
            ui.label(text(tr!(fr: "Cadres du site sur la dernière photo prise (ou une image de test).", en: "Website frames over the last photo taken (or a test image)."), 14.0, pal.muted));
            ui.add_space(10.0);
            if preview.rx.is_some() {
                ui.label(text(tr!(fr: "Préparation…", en: "Preparing…"), 16.0, pal.muted));
            } else {
                let height = (full.height() - 300.0).clamp(240.0, 460.0);
                ui.horizontal(|ui| {
                    for (_, texture) in &preview.textures {
                        let size = texture.size_vec2();
                        ui.add(egui::Image::new(texture).fit_to_exact_size(Vec2::new(size.x * height / size.y, height)).corner_radius(8));
                        ui.add_space(12.0);
                    }
                });
            }
            ui.add_space(14.0);
            if ui.add(egui::Button::new(strong(tr!(fr: "Fermer", en: "Close"), 16.0, pal.ink)).fill(pal.surface)
                .stroke(Stroke::new(1.0_f32, ui::alpha(pal.ink, 60))).corner_radius(12).min_size(Vec2::new(150.0, 54.0))).clicked() { close = true; }
        });
        if close || outside { self.upload.preview = None; }
    }

    /// Booking whose frames are downloading right now (`Some("")`: the next one).
    pub(super) fn frames_downloading(&self) -> Option<String> {
        self.upload.frames.as_ref().map(|_| self.upload.frames_for.clone().unwrap_or_default())
    }

    /// Installs downloaded frames when the thread is done.
    pub(super) fn poll_frames_download(&mut self) {
        if let Some(result) = self.upload.frames.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.upload.frames = None;
            self.upload.frames_for = None;
            self.status = match result {
                Err(failure) => tr!(fr: format!("Cadres non téléchargés : {failure}"), en: format!("Frames not downloaded: {failure}")),
                Ok(fetched) => {
                    self.frame_path_loaded.clear();
                    crate::log::info(format!("Website frames for {}: {} file(s) updated, landscape {}, portrait {}", fetched.booking.reference, fetched.changed, fetched.present.0, fetched.present.1));
                    // Words, not ✓: the interface font has no check mark (it showed as an empty box).
                    let has = |b: bool| if b { tr!(fr: "oui", en: "yes") } else { tr!(fr: "non", en: "no") };
                    if !fetched.present.0 && !fetched.present.1 {
                        tr!(fr: format!("Pas encore de cadre choisi sur le site pour {} ({}).", fetched.booking.client, day_label(&fetched.booking.start_date)),
                            en: format!("No frame chosen on the website yet for {} ({}).", fetched.booking.client, day_label(&fetched.booking.start_date)))
                    } else {
                        tr!(fr: format!("Cadres de {} ({}) à jour (paysage : {}, portrait : {}). Utilisés pendant cet événement.", fetched.booking.reference, day_label(&fetched.booking.start_date), has(fetched.present.0), has(fetched.present.1)),
                            en: format!("Frames of {} ({}) up to date (landscape: {}, portrait: {}). Used during this event.", fetched.booking.reference, day_label(&fetched.booking.start_date), has(fetched.present.0), has(fetched.present.1)))
                    }
                }
            };
        }
    }

    fn poll_pairing(&mut self) {
        let Some(message) = self.upload.pair.as_ref().and_then(|pair| pair.rx.try_recv().ok()) else { return };
        match message {
            PairMsg::Started(pairing) => {
                let qr = upload::qr_modules(&pairing.url);
                if let Some(pair) = self.upload.pair.as_mut() { pair.shown = Some((pairing, qr)); }
            }
            PairMsg::Done(result) => {
                self.upload.pair = None;
                self.status = match result.map_err(|f| f.message).and_then(|(key, booth)| {
                    upload::save_key(&self.storage.root, &key).map(|()| booth).map_err(|e| e.to_string())
                }) {
                    Ok(booth) => {
                        crate::log::info(format!("Upload key received by QR code ({booth})"));
                        self.upload.key = None;
                        tr!(fr: format!("Borne connectée au site : {booth}"), en: format!("Booth connected to the website: {booth}"))
                    }
                    Err(error) => tr!(fr: format!("Connexion par QR code impossible : {error}"), en: format!("QR code connection failed: {error}")),
                };
            }
        }
    }

    /// « Connecter avec un QR code »: no key to type, the owner scans and confirms on the website.
    fn pairing_row(&mut self, ui: &mut egui::Ui, pal: &Pal, has_key: bool) {
        if let Some(pair) = &self.upload.pair {
            let mut cancel = false;
            match &pair.shown {
                Some((pairing, qr)) => {
                    ui.vertical_centered(|ui| {
                        if let Some((width, modules)) = qr { qr_code(ui, *width, modules, 280.0); }
                        ui.add_space(10.0);
                        ui.label(text(&pairing.user_code, 34.0, pal.ink));
                        ui.add_space(6.0);
                        ui.label(text(tr!(fr: "Scannez avec votre téléphone connecté au site, vérifiez que ce code est le même, puis confirmez. La borne reçoit sa clé toute seule.",
                                          en: "Scan with your phone signed in to the website, check that this code matches, then confirm. The booth receives its key by itself."), 15.0, pal.muted));
                        ui.add_space(8.0);
                        if btn(ui, pal, tr!(fr: "Annuler", en: "Cancel"), Btn::Secondary).clicked() { cancel = true; }
                    });
                }
                None => {
                    row(ui, pal, tr!(fr: "Connecter avec un QR code", en: "Connect with a QR code"), tr!(fr: "Demande au site…", en: "Asking the website…"), |ui| {
                        if btn(ui, pal, tr!(fr: "Annuler", en: "Cancel"), Btn::Secondary).clicked() { cancel = true; }
                    });
                }
            }
            if cancel { self.upload.pair = None; }
            return;
        }
        let hint = if has_key { tr!(fr: "Remplace la clé actuelle.", en: "Replaces the current key.") } else { tr!(fr: "Sans recopier de clé : scannez le QR code avec votre téléphone.", en: "No key to copy: scan the QR code with your phone.") };
        let address = self.storage.settings.upload_url.clone();
        row(ui, pal, tr!(fr: "Connecter avec un QR code", en: "Connect with a QR code"), hint, |ui| {
            if btn_enabled(ui, pal, upload::normalize_address(&address).is_ok(), tr!(fr: "Afficher le QR code", en: "Show the QR code"), Btn::Primary) {
                let (tx, rx) = std::sync::mpsc::sync_channel(2);
                let cancel = Arc::new(AtomicBool::new(false));
                let stop = Arc::clone(&cancel);
                let wake = ui.ctx().clone();
                let spawned = std::thread::Builder::new().name("bs-upload-pair".into()).spawn(move || {
                    match upload::pair_start(&address) {
                        Ok(pairing) => {
                            let _ = tx.send(PairMsg::Started(pairing.clone()));
                            wake.request_repaint_after(Duration::from_millis(1));
                            let _ = tx.send(PairMsg::Done(upload::pair_wait(&address, &pairing, &stop)));
                        }
                        Err(failure) => { let _ = tx.send(PairMsg::Done(Err(failure))); }
                    }
                    wake.request_repaint_after(Duration::from_millis(1));
                });
                if spawned.is_ok() {
                    crate::log::info("Upload: QR code connection started");
                    self.upload.pair = Some(Pair { rx, cancel, shown: None });
                }
            }
        });
    }

    /// « Envoyer en ligne » on a stored event: zips and hashes it, then asks for the code.
    pub(super) fn start_gallery_upload(&mut self, ctx: &egui::Context, folder: String) {
        let key = self.upload_key().unwrap_or_default();
        let server = match Server::new(&self.storage.settings.upload_url, &key) {
            Ok(server) => server,
            Err(error) => { self.status = error; return; }
        };
        let mut job = Job {
            folder: folder.clone(), server, stage: Stage::Preparing, rx: None,
            phase: Arc::default(), done: Arc::default(), total: Arc::default(), cancel: Arc::default(),
            code: String::new(), error: String::new(), prepared: None, started: None,
        };
        let sessions = self.storage.root.join("sessions");
        let work = self.storage.root.join("uploads");
        let frame = self.guestbook_frame(&job.folder);
        job.spawn(ctx, move |report, _| {
            // Guest book messages inside the event frame, next to the originals (both are sent).
            if let Some(frame) = frame { let _ = crate::guestbook::frame_messages(&sessions.join(&folder), &frame, &|d, t| report(Phase::Zip, d as u64, t as u64)); }
            Msg::Prepared(upload::prepare(&sessions, &folder, &work, report).map_err(|e| e.to_string()))
        });
        crate::log::info(format!("Upload of event {} started in maintenance", job.folder));
        self.upload.job = Some(job);
    }

    /// The sending dialog: progress, two-factor code, booking check, link and QR code.
    pub(super) fn render_upload_dialog(&mut self, ctx: &egui::Context, full: Rect, pal: &Pal) {
        let Some(job) = self.upload.job.as_mut() else { return };
        if let Some(msg) = job.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            job.rx = None;
            match msg {
                Msg::Prepared(Ok(prepared)) => { job.prepared = Some(prepared); job.stage = Stage::Code; }
                Msg::Prepared(Err(error)) => { job.error = tr!(fr: format!("Préparation du ZIP impossible : {error}"), en: format!("Cannot prepare the ZIP: {error}")); job.stage = Stage::Failed; }
                // Wrong or used code: type another one.
                Msg::Started(Err(failure)) if failure.code == 401 => { job.error = failure.message; job.code.clear(); job.stage = Stage::Code; }
                Msg::Started(Err(failure)) => { job.error = failure.message; job.stage = Stage::Failed; }
                Msg::Started(Ok(started)) => { job.started = Some(started); job.error.clear(); job.stage = Stage::Confirm; }
                Msg::Sent(Ok(published)) => {
                    crate::log::info(format!("Event {} published online ({} photos, {} videos)", job.folder, published.photos, published.videos));
                    let qr = upload::qr_modules(&published.url);
                    job.clean();
                    job.stage = Stage::Done(published, qr);
                }
                Msg::Sent(Err(failure)) => {
                    crate::log::info(format!("Upload of event {} failed: {}", job.folder, failure.message));
                    job.error = failure.message;
                    job.stage = Stage::Failed;
                }
            }
        }
        let mut close = false;
        let mut retry = false;
        let outside = modal(ctx, "gallery-upload", full, pal, 600.0, |ui| {
            let title = match &job.stage {
                Stage::Done(..) => tr!(fr: "Galerie en ligne", en: "Gallery online"),
                Stage::Failed => tr!(fr: "Envoi interrompu", en: "Sending interrupted"),
                _ => tr!(fr: "Envoyer en ligne", en: "Send online"),
            };
            ui.label(RichText::new(title).font(ui::display(28.0)).color(pal.ink));
            ui.label(text(job.folder.clone(), 15.0, pal.muted));
            ui.add_space(6.0);
            let (done, total) = (job.done.load(Ordering::Relaxed), job.total.load(Ordering::Relaxed));
            let fraction = if total == 0 { 0.0 } else { done as f32 / total as f32 };
            match &job.stage {
                Stage::Preparing => {
                    let line = if job.phase.load(Ordering::Relaxed) == 0 {
                        tr!(fr: format!("Préparation du ZIP… {done} / {total} fichiers"), en: format!("Preparing the ZIP… {done} / {total} files"))
                    } else {
                        tr!(fr: format!("Vérification du ZIP… {done} / {total} Mo"), en: format!("Checking the ZIP… {done} / {total} MB"))
                    };
                    progress(ui, pal, fraction, pal.primary);
                    ui.label(text(line, 15.0, pal.muted));
                }
                Stage::Code | Stage::Starting => {
                    let size = job.prepared.as_ref().map_or(0, |p| p.size);
                    ui.label(text(tr!(fr: format!("ZIP prêt ({}). Saisissez le code à 6 chiffres de l'application d'authentification du site.", crate::disk::human(size)),
                                      en: format!("ZIP ready ({}). Enter the 6-digit code of the website's authenticator app.", crate::disk::human(size))), 16.0, pal.ink));
                    if !job.error.is_empty() { ui.label(text(job.error.clone(), 14.0, pal.warn)); }
                    let starting = matches!(job.stage, Stage::Starting);
                    if code_pad(ui, pal, &mut job.code, !starting) {
                        let (server, prepared, code) = (job.server.clone(), job.prepared.clone().expect("prepared"), job.code.clone());
                        job.stage = Stage::Starting;
                        job.error.clear();
                        job.spawn(ctx, move |_, _| Msg::Started(upload::start(&server, &prepared, &code)));
                    }
                    if starting { ui.label(text(tr!(fr: "Vérification du code…", en: "Checking the code…"), 14.0, pal.muted)); }
                }
                Stage::Confirm => {
                    let started = job.started.clone().expect("started");
                    let booking = &started.reservation;
                    let day = day_label(&booking.start_date);
                    let size = crate::disk::human(job.prepared.as_ref().map_or(0, |p| p.size));
                    ui.label(strong(tr!(fr: format!("Envoyer les photos de {} ({day}) ?", booking.client), en: format!("Send the photos of {} ({day})?", booking.client)), 19.0, pal.ink));
                    ui.label(text(tr!(fr: format!("Réservation {} · {size}. Vérifiez que c'est le bon événement.", booking.reference),
                                      en: format!("Booking {} · {size}. Check it is the right event.", booking.reference)), 15.0, pal.muted));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if btn(ui, pal, tr!(fr: "Annuler", en: "Cancel"), Btn::Secondary).clicked() { close = true; }
                        if btn(ui, pal, tr!(fr: "Envoyer", en: "Send"), Btn::Primary).clicked() {
                            let (server, prepared, started) = (job.server.clone(), job.prepared.clone().expect("prepared"), started.clone());
                            job.stage = Stage::Sending;
                            job.spawn(ctx, move |report, cancel| Msg::Sent(upload::send(&server, &prepared, &started, report, cancel)));
                        }
                    });
                }
                Stage::Sending => {
                    let line = if job.phase.load(Ordering::Relaxed) == 3 {
                        tr!(fr: "Envoi terminé. Le site publie la galerie…", en: "Sending done. The website is publishing the gallery…").to_string()
                    } else {
                        tr!(fr: format!("Envoi… morceau {} / {total}", (done + 1).min(total)), en: format!("Sending… piece {} / {total}", (done + 1).min(total)))
                    };
                    progress(ui, pal, if job.phase.load(Ordering::Relaxed) == 3 { 1.0 } else { fraction }, pal.primary);
                    ui.label(text(line, 15.0, pal.muted));
                    ui.label(text(tr!(fr: "Une coupure réseau est reprise automatiquement.", en: "A network cut is retried automatically."), 13.5, pal.muted));
                    if btn(ui, pal, tr!(fr: "Arrêter l'envoi", en: "Stop sending"), Btn::Danger).clicked() { job.cancel.store(true, Ordering::Relaxed); }
                }
                Stage::Done(published, qr) => {
                    ui.label(text(tr!(fr: format!("En ligne : {} photo(s), {} vidéo(s). Le client a reçu le lien par e-mail.", published.photos, published.videos),
                                      en: format!("Online: {} photo(s), {} video(s). The client received the link by e-mail.", published.photos, published.videos)), 16.0, pal.ink));
                    if let Some((width, modules)) = qr { ui.vertical_centered(|ui| qr_code(ui, *width, modules, 260.0)); }
                    ui.label(strong(published.url.clone(), 14.0, pal.ink));
                    if btn(ui, pal, tr!(fr: "Fermer", en: "Close"), Btn::Primary).clicked() { close = true; }
                }
                Stage::Failed => {
                    ui.label(text(job.error.clone(), 16.0, pal.warn));
                    ui.horizontal(|ui| {
                        if btn(ui, pal, tr!(fr: "Fermer", en: "Close"), Btn::Secondary).clicked() { close = true; }
                        if job.prepared.is_some() && btn(ui, pal, tr!(fr: "Recommencer", en: "Try again"), Btn::Primary).clicked() { retry = true; }
                    });
                }
            }
        });
        // A tap outside closes, except while something runs.
        if outside && job.rx.is_none() && !matches!(job.stage, Stage::Sending | Stage::Starting) { close = true; }
        if retry {
            job.code.clear();
            job.error.clear();
            job.started = None;
            job.cancel.store(false, Ordering::Relaxed);
            job.stage = Stage::Code;
        }
        if close {
            job.cancel.store(true, Ordering::Relaxed);
            job.clean();
            self.upload.job = None;
        }
    }
}

/// `2026-12-12` → `12/12/2026` in French, unchanged in English.
fn day_label(iso: &str) -> String {
    match (iso.get(0..4), iso.get(5..7), iso.get(8..10)) {
        (Some(y), Some(m), Some(d)) if iso.len() == 10 => tr!(fr: format!("{d}/{m}/{y}"), en: iso.to_string()),
        _ => iso.to_string(),
    }
}

/// Six dots and a touch keypad; physical digits work too. True when OK is pressed.
fn code_pad(ui: &mut egui::Ui, pal: &Pal, code: &mut String, enabled: bool) -> bool {
    let mut submit = false;
    if enabled {
        for event in ui.input(|i| i.events.clone()) {
            match event {
                egui::Event::Text(t) => for c in t.chars().filter(char::is_ascii_digit) { if code.len() < 6 { code.push(c); } },
                egui::Event::Key { key: egui::Key::Backspace, pressed: true, .. } => { code.pop(); }
                egui::Event::Key { key: egui::Key::Enter, pressed: true, .. } if code.len() == 6 => submit = true,
                _ => {}
            }
        }
    }
    ui.vertical_centered(|ui| {
        let (dots, _) = ui.allocate_exact_size(Vec2::new(6.0 * 34.0, 22.0), Sense::hover());
        for i in 0..6 {
            let center = Pos2::new(dots.left() + 17.0 + i as f32 * 34.0, dots.center().y);
            if i < code.len() { ui.painter().circle_filled(center, 9.0, pal.primary); }
            else { ui.painter().circle_stroke(center, 9.0, Stroke::new(2.0_f32, ui::alpha(pal.ink, 70))); }
        }
        ui.add_space(10.0);
        let (key, gap) = (72.0, 12.0);
        let (grid, _) = ui.allocate_exact_size(Vec2::new(3.0 * key + 2.0 * gap, 4.0 * key + 3.0 * gap), Sense::hover());
        for (i, label) in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "⌫", "0", "OK"].iter().enumerate() {
            let rect = Rect::from_min_size(grid.min + Vec2::new((i % 3) as f32 * (key + gap), (i / 3) as f32 * (key + gap)), Vec2::splat(key));
            let ok = *label == "OK";
            let active = enabled && (!ok || code.len() == 6);
            let response = ui.interact(rect, ui.id().with(("upload-key", i)), if active { Sense::click() } else { Sense::hover() });
            let fill = if ok { if active { pal.primary } else { ui::alpha(pal.primary, 70) } } else if response.is_pointer_button_down_on() { ui::alpha(pal.ink, 30) } else { pal.bg };
            ui.painter().rect(rect, CornerRadius::same(255), fill, Stroke::new(1.0_f32, if ok { Color32::TRANSPARENT } else { pal.line }), StrokeKind::Inside);
            let color = if ok { pal.on_primary } else if active { pal.ink } else { pal.muted };
            if *label == "⌫" { backspace_glyph(ui.painter(), rect.center(), color); }
            else { ui.painter().text(rect.center(), Align2::CENTER_CENTER, *label, ui::bold(if ok { 20.0 } else { 26.0 }), color); }
            if response.clicked() {
                match *label {
                    "⌫" => { code.pop(); }
                    "OK" => submit = true,
                    digit => if code.len() < 6 { code.push_str(digit); },
                }
            }
        }
    });
    submit && code.len() == 6
}

/// Static QR code: drawn once per frame from its modules, nothing animated.
fn qr_code(ui: &mut egui::Ui, width: usize, modules: &[bool], side: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(8), Color32::WHITE);
    let quiet = 4.0;
    let cell = side / (width as f32 + 2.0 * quiet);
    for (index, dark) in modules.iter().enumerate() {
        if !*dark { continue; }
        let (x, y) = ((index % width) as f32, (index / width) as f32);
        let min = rect.min + Vec2::new((x + quiet) * cell, (y + quiet) * cell);
        ui.painter().rect_filled(Rect::from_min_size(min, Vec2::splat(cell + 0.3)), 0.0, Color32::BLACK);
    }
}

/// Asks the website for one booking's frames (or the next booking's) and brings
/// `frames/events/<reference>/` up to date.
fn fetch_frames(server: &Server, root: &std::path::Path, reference: Option<&str>) -> Result<FramesFetched, Failure> {
    let event = upload::event_frames(server, reference)?;
    let (changed, present) = sync_event_frames(server, root, &event.reservation.reference, &event.frames)?;
    Ok(FramesFetched { booking: event.reservation, present, changed })
}

/// Downloads the frames of a booking that changed on the website (ids kept in `ids.txt`),
/// checks each PNG like an imported frame, and removes a frame no longer chosen.
/// Returns how many files changed and which orientations are there now.
pub(super) fn sync_event_frames(server: &Server, root: &std::path::Path, reference: &str, links: &upload::FrameLinks) -> Result<(usize, (bool, bool)), Failure> {
    let fail = |message: String| Failure { code: 0, message };
    let landscape = upload::event_frame_file(root, reference, false).ok_or_else(|| fail(tr!(fr: "Référence de location invalide.", en: "Invalid booking reference.").into()))?;
    let dir = landscape.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
    std::fs::create_dir_all(&dir).map_err(|e| fail(e.to_string()))?;
    let ids_path = dir.join("ids.txt");
    let mut ids: Vec<(String, u64)> = std::fs::read_to_string(&ids_path).unwrap_or_default().lines()
        .filter_map(|l| l.split_once('=')).filter_map(|(k, v)| v.trim().parse().ok().map(|v| (k.trim().to_string(), v))).collect();
    let mut changed = 0;
    for (portrait, link) in [(false, &links.landscape), (true, &links.portrait)] {
        let name = if portrait { "portrait" } else { "landscape" };
        let file = dir.join(format!("{name}.png"));
        let version_key = format!("{name}.version");
        let known = ids.iter().find(|(k, _)| k == name).map(|(_, v)| *v);
        let known_version = ids.iter().find(|(k, _)| *k == version_key).map_or(0, |(_, v)| *v);
        match link {
            Some(link) if known == Some(link.id) && known_version == link.version && file.is_file() => {}
            Some(link) => {
                let bytes = upload::download_frame(server, link)?;
                let tmp = dir.join(format!("{name}.download.png"));
                std::fs::write(&tmp, &bytes).map_err(|e| fail(e.to_string()))?;
                let checked = crate::compositor::load_print_frame(&tmp);
                let result = match checked {
                    Ok(frame) if frame.portrait() == portrait => crate::durable_file::replace(&file, &bytes).map_err(|e| fail(e.to_string())),
                    Ok(_) => Err(fail(tr!(fr: format!("cadre {name} dans le mauvais sens"), en: format!("{name} frame in the wrong orientation")))),
                    Err(error) => Err(fail(tr!(fr: format!("cadre {name} refusé : {error}"), en: format!("{name} frame refused: {error}")))),
                };
                let _ = std::fs::remove_file(&tmp);
                result?;
                ids.retain(|(k, _)| k != name && *k != version_key);
                ids.push((name.to_string(), link.id));
                ids.push((version_key, link.version));
                changed += 1;
            }
            None => {
                if file.is_file() { let _ = std::fs::remove_file(&file); changed += 1; }
                ids.retain(|(k, _)| k != name && *k != version_key);
            }
        }
    }
    let text: String = ids.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    let _ = crate::durable_file::replace(&ids_path, text.as_bytes());
    Ok((changed, (dir.join("landscape.png").is_file(), dir.join("portrait.png").is_file())))
}

/// The most recent photo taken (not a framed print), for the frame preview.
fn latest_photo(sessions: &std::path::Path) -> Option<image::RgbImage> {
    let mut best: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
    for event in std::fs::read_dir(sessions).ok()?.filter_map(Result::ok) {
        // Originals are directly in the event folder, prints in a folder of their own.
        let Ok(files) = std::fs::read_dir(event.path()) else { continue };
        for file in files.filter_map(Result::ok) {
            if !file.file_name().to_string_lossy().ends_with(".jpg") { continue; }
            let Ok(modified) = file.metadata().and_then(|m| m.modified()) else { continue };
            if best.as_ref().is_none_or(|(t, _)| modified > *t) { best = Some((modified, file.path())); }
        }
    }
    image::open(best?.1).ok().map(|i| i.to_rgb8())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// End-to-end sync against a running copy of the operator's website (not run by default):
    /// `BS_E2E_URL=http://127.0.0.1:4321 BS_E2E_KEY=bsk_… cargo test e2e_site_sync -- --ignored`.
    #[test]
    #[ignore = "needs a running website"]
    fn e2e_site_sync() {
        let (Ok(url), Ok(key)) = (std::env::var("BS_E2E_URL"), std::env::var("BS_E2E_KEY")) else { panic!("BS_E2E_URL and BS_E2E_KEY") };
        let server = Server::new(&url, &key).expect("server");
        // `BS_E2E_ROOT` keeps the downloaded frames between two runs (to check what a
        // change on the website does); otherwise a fresh folder.
        let kept = std::env::var("BS_E2E_ROOT").ok().map(std::path::PathBuf::from);
        let root = kept.clone().unwrap_or_else(|| std::env::temp_dir().join(format!("bs-e2e-{}", std::process::id())));
        if kept.is_none() { let _ = std::fs::remove_dir_all(&root); }
        let events = upload::site_events(&server).expect("events");
        assert!(!events.is_empty(), "the website lists this booth's bookings");
        let mut planning = Vec::new();
        let site: Vec<_> = events.iter().map(|(e, _)| e.clone()).collect();
        let now = chrono::Local::now().naive_local();
        let report = crate::model::merge_site_events(&mut planning, &site, now, |_| true);
        assert_eq!(report.added, events.len());
        let mut framed = 0;
        for (event, links) in &events {
            let (changed, present) = sync_event_frames(&server, &root, &event.reference, links).expect("frames");
            assert_eq!(present, (links.landscape.is_some(), links.portrait.is_some()));
            if kept.is_none() { assert_eq!(changed, usize::from(present.0) + usize::from(present.1)); }
            else { println!("{}: {changed} file(s) changed", event.reference); }
            for (portrait, there) in [(false, present.0), (true, present.1)] {
                if !there { continue; }
                let file = upload::event_frame_file(&root, &event.reference, portrait).unwrap();
                let frame = crate::compositor::load_print_frame(&file).expect("a valid print frame");
                assert_eq!(frame.portrait(), portrait);
                framed += 1;
            }
            // A second sync downloads nothing.
            assert_eq!(sync_event_frames(&server, &root, &event.reference, links).expect("frames again").0, 0);
            println!("{} · {} · {} → {} · prints {:?} · guest book {:?} · frames {:?}", event.reference, event.name, event.start_date, event.end_date, event.prints, event.guestbook, present);
        }
        assert!(framed > 0, "at least one booking has a chosen frame");
        assert_eq!(crate::model::merge_site_events(&mut planning, &site, now, |_| true).updated, 0);
        // A wrong key is refused with the website's own message.
        let refused = upload::site_events(&Server::new(&url, &format!("bsk_{}", "x".repeat(43))).unwrap()).unwrap_err();
        assert_eq!(refused.code, 401);
        if kept.is_none() { let _ = std::fs::remove_dir_all(root); }
    }
}
