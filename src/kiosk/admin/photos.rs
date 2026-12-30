// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Maintenance › Événements › Photos & export › « Photos » of a stored event: browse its photos and
//! delete the ones that must not be kept, nor be in the event's ZIP or online gallery.
//! Thumbnails are decoded on the `bs-photo-thumbs` thread, one page (12) at a time, so
//! memory stays small whatever the number of photos.

use super::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

const PER_PAGE: usize = 12;
const COLUMNS: usize = 4;

struct Photo {
    session: String,
    filename: String,
    /// What is shown: the print (with its frame) when it exists, else the original.
    path: PathBuf,
}

pub struct PhotoBrowser {
    folder: String,
    photos: Vec<Photo>,
    page: usize,
    thumbs: HashMap<usize, TextureHandle>,
    thumbs_rx: Option<Receiver<(usize, ColorImage)>>,
    selected: Option<usize>,
    big: Option<TextureHandle>,
    big_rx: Option<Receiver<ColorImage>>,
    confirm: bool,
}

/// Decodes and shrinks one photo (worker thread only).
fn small(path: &std::path::Path, edge: u32) -> Option<ColorImage> {
    let photo = image::open(path).ok()?.to_rgb8();
    let photo = crate::compositor::fit_within(&photo, edge).unwrap_or(photo);
    Some(ColorImage::from_rgb([photo.width() as usize, photo.height() as usize], photo.as_raw()))
}

impl Kiosk {
    pub(super) fn open_photo_browser(&mut self, ctx: &egui::Context, folder: String) {
        let mut sessions: Vec<&crate::model::Session> = self.storage.sessions.iter().filter(|s| s.folder == folder).collect();
        sessions.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        let photos = sessions.iter().flat_map(|session| session.shots.iter().rev().map(|shot| {
            let framed = self.storage.framed_path(session, shot);
            let path = if framed.is_file() { framed } else { self.storage.shot_path(session, shot) };
            Photo { session: session.id.clone(), filename: shot.filename.clone(), path }
        })).collect();
        let mut browser = PhotoBrowser { folder, photos, page: 0, thumbs: HashMap::new(), thumbs_rx: None, selected: None, big: None, big_rx: None, confirm: false };
        load_page(&mut browser, ctx);
        self.photos = Some(browser);
    }

    pub(super) fn render_photo_browser(&mut self, ctx: &egui::Context, full: Rect, pal: &Pal) {
        let Some(browser) = self.photos.as_mut() else { return };
        if let Some(rx) = &browser.thumbs_rx {
            while let Ok((index, image)) = rx.try_recv() {
                browser.thumbs.insert(index, ctx.load_texture(format!("photo-thumb-{index}"), image, TextureOptions::LINEAR));
            }
        }
        if let Some(image) = browser.big_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            browser.big = Some(ctx.load_texture("photo-big", image, TextureOptions::LINEAR));
            browser.big_rx = None;
        }
        let mut close = false;
        let mut delete = None;
        let width = (full.width() - 80.0).min(1100.0);
        let pages = browser.photos.len().div_ceil(PER_PAGE).max(1);
        // Height the dialog can use: `modal` puts its top 160 px above the middle.
        let room = full.height() / 2.0 + 160.0 - 56.0 - 24.0;
        let outside = modal(ctx, "photo-browser", full, pal, width, |ui| {
            ui.label(RichText::new(tr!(fr: format!("Photos · {}", browser.folder), en: format!("Photos · {}", browser.folder))).font(ui::display(26.0)).color(pal.ink));
            match browser.selected {
                Some(index) if index < browser.photos.len() => {
                    let photo = &browser.photos[index];
                    ui.label(text(tr!(fr: format!("Photo {} sur {} · {}", index + 1, browser.photos.len(), photo.filename), en: format!("Photo {} of {} · {}", index + 1, browser.photos.len(), photo.filename)), 14.0, pal.muted));
                    ui.add_space(8.0);
                    let height = (room - 175.0).clamp(160.0, 620.0);
                    match &browser.big {
                        Some(texture) => {
                            let size = texture.size_vec2();
                            let scale = (height / size.y).min((width - 56.0) / size.x);
                            ui.vertical_centered(|ui| { ui.add(egui::Image::new(texture).fit_to_exact_size(size * scale).corner_radius(8)); });
                        }
                        None => { ui.allocate_ui(Vec2::new(width - 56.0, height), |ui| ui.label(text(tr!(fr: "Chargement…", en: "Loading…"), 16.0, pal.muted))); }
                    }
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if browser.confirm {
                            ui.label(text(tr!(fr: "Effacée de la borne et de la clé USB, elle ne sera jamais envoyée. C'est définitif.", en: "Erased from the booth and the USB key, it will never be sent. This cannot be undone."), 15.0, pal.warn));
                        }
                    });
                    ui.horizontal(|ui| {
                        let big = |label: &str, fill: Color32, ink: Color32| egui::Button::new(strong(label, 16.0, ink)).fill(fill)
                            .stroke(Stroke::new(1.0_f32, ui::alpha(pal.ink, 60))).corner_radius(12).min_size(Vec2::new(170.0, 56.0));
                        if ui.add(big(tr!(fr: "‹  Toutes les photos", en: "‹  All photos"), pal.surface, pal.ink)).clicked() {
                            browser.selected = None;
                            browser.confirm = false;
                        }
                        if browser.confirm {
                            if ui.add(big(tr!(fr: "Annuler", en: "Cancel"), pal.surface, pal.ink)).clicked() { browser.confirm = false; }
                            if ui.add(big(tr!(fr: "Supprimer définitivement", en: "Delete for good"), pal.warn, Color32::WHITE)).clicked() { delete = Some(index); }
                        } else if ui.add(big(tr!(fr: "Supprimer cette photo", en: "Delete this photo"), pal.surface, pal.warn)).clicked() {
                            browser.confirm = true;
                        }
                    });
                }
                _ => {
                    let hint = if browser.photos.is_empty() { tr!(fr: "Aucune photo dans cet événement.", en: "No photo in this event.").to_owned() }
                        else { tr!(fr: format!("{} photo(s). Touchez une photo pour l'agrandir ou la supprimer.", browser.photos.len()), en: format!("{} photo(s). Tap a photo to enlarge or delete it.", browser.photos.len())) };
                    ui.label(text(hint, 14.0, pal.muted));
                    ui.add_space(8.0);
                    let gap = 12.0;
                    let cell_w = ((width - 56.0 - gap * (COLUMNS as f32 - 1.0)) / COLUMNS as f32).floor();
                    let rows_h = ((room - 150.0) / 3.0 - gap).clamp(80.0, cell_w * 2.0 / 3.0);
                    let cell = Vec2::new(cell_w, rows_h);
                    let start = browser.page * PER_PAGE;
                    let end = (start + PER_PAGE).min(browser.photos.len());
                    for row_start in (start..end).step_by(COLUMNS) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for index in row_start..(row_start + COLUMNS).min(end) {
                                let (rect, response) = ui.allocate_exact_size(cell, Sense::click());
                                let painter = ui.painter();
                                painter.rect_filled(rect, CornerRadius::same(8), pal.bg);
                                match browser.thumbs.get(&index) {
                                    Some(texture) => {
                                        let shown = ui::fit(texture.size_vec2(), rect);
                                        painter.image(texture.id(), shown, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                                    }
                                    None => { painter.text(rect.center(), Align2::CENTER_CENTER, "…", ui::bold(20.0), pal.muted); }
                                }
                                if response.hovered() { painter.rect_stroke(rect, CornerRadius::same(8), Stroke::new(2.0_f32, pal.primary), StrokeKind::Inside); }
                                if response.clicked() {
                                    browser.selected = Some(index);
                                    browser.confirm = false;
                                    browser.big = None;
                                    let (tx, rx) = channel();
                                    let (path, wake) = (browser.photos[index].path.clone(), ui.ctx().clone());
                                    if std::thread::Builder::new().name("bs-photo-big".into()).spawn(move || {
                                        if let Some(image) = small(&path, 1200) { let _ = tx.send(image); }
                                        wake.request_repaint_after(Duration::from_millis(1));
                                    }).is_ok() { browser.big_rx = Some(rx); }
                                }
                            }
                        });
                        ui.add_space(gap - 8.0);
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let nav = |label: &str| egui::Button::new(strong(label, 20.0, pal.ink)).fill(pal.surface)
                            .stroke(Stroke::new(1.0_f32, ui::alpha(pal.ink, 60))).corner_radius(12).min_size(Vec2::new(64.0, 56.0));
                        let mut page = browser.page;
                        if ui.add_enabled(page > 0, nav("‹")).clicked() { page -= 1; }
                        ui.label(strong(tr!(fr: format!("Page {} / {pages}", page + 1), en: format!("Page {} / {pages}", page + 1)), 16.0, pal.ink));
                        if ui.add_enabled(page + 1 < pages, nav("›")).clicked() { page += 1; }
                        if page != browser.page { browser.page = page; load_page(browser, ui.ctx()); }
                        ui.add_space(24.0);
                        if ui.add(egui::Button::new(strong(tr!(fr: "Fermer", en: "Close"), 16.0, pal.ink)).fill(pal.surface)
                            .stroke(Stroke::new(1.0_f32, ui::alpha(pal.ink, 60))).corner_radius(12).min_size(Vec2::new(150.0, 56.0))).clicked() { close = true; }
                    });
                }
            }
        });
        if let Some(index) = delete { self.delete_browsed_photo(ctx, index); }
        // A tap outside closes the grid, but never a photo waiting for confirmation.
        let confirming = self.photos.as_ref().is_some_and(|b| b.selected.is_some());
        if close || (outside && !confirming) { self.photos = None; }
    }

    fn delete_browsed_photo(&mut self, ctx: &egui::Context, index: usize) {
        let Some(browser) = self.photos.as_mut() else { return };
        let Some(photo) = browser.photos.get(index) else { return };
        let (session, filename) = (photo.session.clone(), photo.filename.clone());
        match self.storage.delete_shot(&session, &filename) {
            Ok(removed) => {
                crate::log::info(format!("Photo {}/{session}/{filename} deleted in maintenance", browser.folder));
                self.status = tr!(fr: format!("Photo supprimée ({filename})."), en: format!("Photo deleted ({filename})."));
                // The USB backup copy goes too (best effort, off the interface thread).
                if self.storage.settings.usb_backup && !removed.is_empty() {
                    let _ = std::thread::Builder::new().name("bs-usb-forget".into()).spawn(move || {
                        for drive in crate::usb_backup::removable_drives() {
                            let base = drive.join(crate::usb_backup::FOLDER).join("sessions");
                            for relative in &removed { let _ = std::fs::remove_file(base.join(relative)); }
                        }
                    });
                }
                browser.photos.remove(index);
                browser.selected = None;
                browser.confirm = false;
                browser.big = None;
                browser.page = browser.page.min(browser.photos.len().saturating_sub(1) / PER_PAGE);
                load_page(browser, ctx);
                self.event_sizes = None;
            }
            Err(error) => self.status = tr!(fr: format!("Suppression impossible : {error}"), en: format!("Cannot delete: {error}")),
        }
    }
}

/// Starts decoding the thumbnails of the page shown; the previous page's are dropped.
fn load_page(browser: &mut PhotoBrowser, ctx: &egui::Context) {
    browser.thumbs.clear();
    let start = browser.page * PER_PAGE;
    let paths: Vec<(usize, PathBuf)> = browser.photos.iter().enumerate().skip(start).take(PER_PAGE).map(|(i, p)| (i, p.path.clone())).collect();
    let (tx, rx) = channel();
    let wake = ctx.clone();
    browser.thumbs_rx = std::thread::Builder::new().name("bs-photo-thumbs".into()).spawn(move || {
        for (index, path) in paths {
            let Some(image) = small(&path, 400) else { continue };
            if tx.send((index, image)).is_err() { return; }
            wake.request_repaint_after(Duration::from_millis(1));
        }
    }).ok().map(|_| rx);
}
