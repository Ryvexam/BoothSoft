// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Maintenance → « Appareil photo »: live preview with a sharpness gauge and a magnifier,
//! focus slider, test photo, exposure and colours (`docs/CANON.md`).
//!
//! What is chosen here reaches the camera at once, so the preview shows it; it is only
//! kept once saved. `sync_camera` compares the settings with what was last sent, which
//! also puts the saved values back on the camera after « Annuler ».
use super::*;
use crate::camera::{Captured, Control, ControlState, Controls, Tuning};
use crate::effects::PhotoFilter;
use std::sync::mpsc::{channel, Receiver};

/// Live view of this page: enough to focus, half the cost of the guests' live view.
const PREVIEW_FPS: u8 = 15;
const TEST_TIMEOUT: Duration = Duration::from_secs(25);

/// A decoded test photo and its real size; `None` if it cannot be read.
type Decoded = Option<(ColorImage, [usize; 2])>;

struct TestPhoto {
    texture: TextureHandle,
    /// Size of the photo itself (the texture may be smaller on a modest GPU).
    size: [usize; 2],
    /// Shown pixel for pixel rather than whole.
    full: bool,
    /// Centre of the pixel-for-pixel view, 0..1.
    at: Vec2,
}

#[derive(Default)]
pub struct CameraPage {
    /// The page is on screen: the camera thread sends and measures every frame.
    open: bool,
    source: Option<(String, u32)>,
    sent: Option<(i8, Tuning)>,
    controls: Controls,
    /// Settings the camera refused.
    refused: Option<String>,
    lens_error: Option<String>,
    /// Focus slider, -1..=1, back to 0 when released.
    knob: f32,
    /// Refused while held: wait for the finger to lift before trying again.
    knob_blocked: bool,
    zoom: bool,
    /// Best sharpness seen since the last change of view.
    best: f32,
    test_asked: Option<Instant>,
    test_error: Option<String>,
    test_rx: Option<Receiver<Decoded>>,
    test: Option<TestPhoto>,
}

impl CameraPage {
    /// The brightness and settings of `settings` have just been sent to the camera thread.
    pub fn new(settings: &Settings) -> Self {
        Self { sent: Some((settings.brightness, settings.camera_controls.clone())), ..Default::default() }
    }

    pub fn showing_live(&self) -> bool { self.open }

    pub fn on_controls(&mut self, controls: Controls) { self.controls = controls; }

    pub fn on_tuned(&mut self, result: Result<(), String>) {
        if let Err(error) = &result { crate::log::info(format!("Camera settings not applied: {error}")); }
        self.refused = result.err();
        self.best = 0.0;
    }

    pub fn on_lens(&mut self, result: Result<(), String>) {
        self.knob_blocked = result.is_err();
        self.lens_error = result.err();
    }

    /// The camera came back: its live view is whole again.
    pub fn on_connected(&mut self) { self.zoom = false; self.best = 0.0; }

    pub fn on_error(&mut self, error: &str) {
        if self.test_asked.take().is_some() { self.test_error = Some(error.to_owned()); }
    }

    /// Takes the photo if this page asked for it; hands it back otherwise.
    pub fn take_test(&mut self, ctx: &egui::Context, photo: Captured) -> Option<Captured> {
        if self.test_asked.take().is_none() { return Some(photo); }
        if !self.open { return None; }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        let max = ctx.input(|i| i.max_texture_side).min(8192) as u32;
        self.test_rx = Some(rx);
        std::thread::Builder::new().name("bs-test-photo".into()).spawn(move || {
            let _ = tx.send(decode(photo, max));
            ctx.request_repaint_after(WAKE);
        }).ok();
        None
    }
}

/// Worker thread only: the photo as the screen needs it, and its real size.
fn decode(photo: Captured, max: u32) -> Decoded {
    let photo = match photo {
        Captured::Rgb(image) => image,
        Captured::Jpeg(jpeg) => {
            let mut pixels = Vec::new();
            let (width, height) = crate::mjpeg::decode(&jpeg, &mut pixels, false, crate::mjpeg::Quality::Photo).ok()?;
            image::RgbImage::from_raw(width, height, pixels)?
        }
    };
    let size = [photo.width() as usize, photo.height() as usize];
    let shown = crate::compositor::fit_within(&photo, max).unwrap_or(photo);
    Some((ColorImage::from_rgb([shown.width() as usize, shown.height() as usize], shown.as_raw()), size))
}

/// Part of a picture (0..1) that fills `view` when shown pixel for pixel around `at`.
fn pixel_uv(size: Vec2, view: Vec2, at: Vec2) -> Rect {
    let part = Vec2::new((view.x / size.x).min(1.0), (view.y / size.y).min(1.0));
    let center = Pos2::new(at.x.clamp(part.x / 2.0, 1.0 - part.x / 2.0), at.y.clamp(part.y / 2.0, 1.0 - part.y / 2.0));
    Rect::from_center_size(center, part)
}

/// Slider position to lens speed: nothing around the centre, then 1..=4 on each side.
fn knob_speed(knob: f32) -> i8 {
    if knob.abs() < 0.08 { return 0; }
    ((knob.abs() * 4.0).ceil().clamp(1.0, 4.0) * knob.signum()) as i8
}

/// Next value of a list, `step` further; from outside the list, its nearest end.
fn neighbour(options: &[(u32, String)], current: Option<u32>, step: i32) -> Option<u32> {
    let last = i32::try_from(options.len()).ok()? - 1;
    if last < 0 { return None; }
    let index = match options.iter().position(|(code, _)| Some(*code) == current) {
        Some(index) => (index as i32 + step).clamp(0, last),
        None if step > 0 => 0,
        None => last,
    };
    Some(options[index as usize].0)
}

fn wording(control: Control) -> (&'static str, &'static str) {
    match control {
        Control::Iso => (tr!(fr: "Sensibilité (ISO)", en: "Sensitivity (ISO)"), tr!(fr: "Plus haut : photo plus claire, mais plus de grain.", en: "Higher: brighter photo, but more grain.")),
        Control::Shutter => (tr!(fr: "Vitesse", en: "Shutter speed"), tr!(fr: "Plus lente (1/30 s) : plus clair, mais flou si les invités bougent.", en: "Slower (1/30 s): brighter, but blurred if the guests move.")),
        Control::Aperture => (tr!(fr: "Ouverture", en: "Aperture"), tr!(fr: "Petit chiffre : plus clair, fond plus flou. Grand chiffre : tout le groupe net.", en: "Low number: brighter, blurrier background. High number: the whole group sharp.")),
        Control::WhiteBalance => (tr!(fr: "Balance des blancs", en: "White balance"), tr!(fr: "La couleur de l'éclairage : une valeur fixe donne des photos toutes pareilles.", en: "The colour of the lighting: a fixed value makes every photo alike.")),
        Control::PictureStyle => (tr!(fr: "Style d'image", en: "Picture style"), tr!(fr: "Couleurs, contraste et netteté appliqués par l'appareil.", en: "Colours, contrast and sharpening applied by the camera.")),
        Control::Metering => (tr!(fr: "Mesure de la lumière", en: "Metering"), tr!(fr: "Partie de l'image qui décide de l'exposition automatique.", en: "Part of the picture that decides the automatic exposure.")),
    }
}

impl Kiosk {
    /// Every frame: opens or closes the page's live view, and sends the camera what changed.
    pub(in crate::kiosk) fn sync_camera(&mut self) {
        let settings = &self.storage.settings;
        let wanted = self.screen == Screen::Admin && self.admin_authorized && self.admin_section == AdminSection::Camera && !settings.demo_mode;
        let source = Some((settings.camera_provider.clone(), settings.camera_index));
        if wanted && (!self.camera_page.open || self.camera_page.source != source) {
            // Opens the camera, or just wakes its live view when it is already the one in use.
            self.camera.send(CameraCommand::Start { provider: settings.camera_provider.clone(), index: settings.camera_index });
            self.camera.send(CameraCommand::SetFrameRate(PREVIEW_FPS.min(settings.live_fps)));
            self.camera.send(CameraCommand::SetPreviewEnabled(true));
            self.camera.send(CameraCommand::FocusAid(true));
            if self.camera_page.source != source { self.camera_page.controls = Controls::default(); }
            self.camera_page.source = source;
            self.camera_page.open = true;
            if let Some(live) = self.live.as_mut() { live.clear(); }
            self.preview_filtered = None;
        } else if !wanted && self.camera_page.open {
            self.camera.send(CameraCommand::FocusAid(false));
            self.camera.send(CameraCommand::Zoom(false));
            self.camera.send(CameraCommand::SetFrameRate(settings.live_fps));
            // Back to the guests: their screen has already asked for its own live view.
            if self.screen == Screen::Admin {
                self.camera.send(CameraCommand::SetPreviewEnabled(false));
                if let Some(live) = self.live.as_mut() { live.clear(); }
                self.preview_filtered = None;
            }
            // Kept: what was sent, what the camera offers, and a test photo still to come.
            let old = std::mem::take(&mut self.camera_page);
            self.camera_page = CameraPage { source: old.source, sent: old.sent, controls: old.controls, refused: old.refused, test_asked: old.test_asked, ..Default::default() };
        }
        let settings = &self.storage.settings;
        let (brightness, tuning) = self.camera_page.sent.as_ref().map_or((None, None), |(b, t)| (Some(*b), Some(t)));
        let new_tuning = tuning != Some(&settings.camera_controls);
        let new_brightness = brightness != Some(settings.brightness);
        if new_tuning || new_brightness {
            if new_brightness { self.camera.send(CameraCommand::SetBrightness(settings.brightness)); }
            if new_tuning { self.camera.send(CameraCommand::SetTuning(settings.camera_controls.clone())); }
            self.camera_page.sent = Some((settings.brightness, settings.camera_controls.clone()));
        }
        if self.camera_page.test_asked.is_some_and(|at| at.elapsed() > TEST_TIMEOUT) {
            self.camera_page.on_error(tr!(fr: "pas de réponse de l'appareil", en: "no answer from the camera"));
        }
    }

    pub(super) fn page_camera(&mut self, ui: &mut egui::Ui, pal: &Pal) {
        // Nothing to adjust without a camera: its choice comes first.
        if self.storage.settings.demo_mode { self.card_camera_choice(ui, pal); return; }
        if self.camera_lost { self.card_camera_choice(ui, pal); }
        self.card_focus(ui, pal);
        let controls = self.camera_page.controls.clone();
        card(ui, pal, tr!(fr: "Exposition", en: "Exposure"), "", |ui| {
            if let Some(refused) = &self.camera_page.refused {
                ui.label(text(tr!(fr: format!("Non appliqué par l'appareil : {refused}"), en: format!("Not applied by the camera: {refused}")), 14.0, pal.warn));
            }
            let hint = match &self.brightness_note {
                Some(note) => tr!(fr: format!("Non appliquée par l'appareil : {note}"), en: format!("Not applied by the camera: {note}")),
                None => tr!(fr: "Plus claires ou plus sombres que la mesure de l'appareil.", en: "Brighter or darker than the camera's metering.").into(),
            };
            row(ui, pal, tr!(fr: "Luminosité des photos", en: "Photo brightness"), &hint, |ui| {
                let mut value = i64::from(self.storage.settings.brightness);
                if stepper(ui, pal, &mut value, -9, 9, 1, brightness_label) { self.storage.settings.brightness = value as i8; }
            });
            for control in [Control::Iso, Control::Shutter, Control::Aperture, Control::Metering] {
                if let Some(state) = controls.items.iter().find(|s| s.control == control) { self.control_row(ui, pal, state); }
            }
            if !controls.mode.is_empty() {
                divider(ui, pal);
                let dial = if controls.mode == "M" { tr!(fr: "Molette de l'appareil sur M : tout est réglable d'ici.".to_owned(), en: "Camera dial on M: everything can be set from here.".to_owned()) } else {
                    tr!(fr: format!("Molette de l'appareil sur {}. Pour choisir la vitesse et l'ouverture, mettez-la sur M.", controls.mode),
                        en: format!("Camera dial on {}. To choose the shutter speed and the aperture, set it to M.", controls.mode))
                };
                ui.label(text(dial, 14.0, pal.muted));
            } else if !self.camera_lost {
                divider(ui, pal);
                ui.label(text(tr!(fr: "Cette caméra se règle toute seule : l'ISO, la vitesse et les couleurs ne sont réglables que sur un appareil photo Canon, Nikon ou Sony.",
                    en: "This camera adjusts itself: ISO, speed and colours can only be set on a Canon, Nikon or Sony camera."), 14.0, pal.muted));
            }
        });
        if !controls.items.is_empty() {
            fold(ui, pal, "camera-colours", tr!(fr: "Couleurs", en: "Colours"), tr!(fr: "Balance des blancs et style d'image.", en: "White balance and picture style."), false, |ui| {
                for control in [Control::WhiteBalance, Control::PictureStyle] {
                    if let Some(state) = controls.items.iter().find(|s| s.control == control) { self.control_row(ui, pal, state); }
                }
            });
        }
        if !self.camera_lost { self.card_camera_choice(ui, pal); }
    }

    /// One camera setting: « Par défaut » or one of the values the camera accepts now.
    fn control_row(&mut self, ui: &mut egui::Ui, pal: &Pal, state: &ControlState) {
        let (title, hint) = wording(state.control);
        let id = state.control.id();
        let chosen = self.storage.settings.camera_controls.get(id).copied();
        let label = |code: Option<u32>| code.and_then(|code| state.options.iter().find(|(c, _)| *c == code)).map_or("–", |(_, label)| label.as_str());
        divider(ui, pal);
        row(ui, pal, title, hint, |ui| {
            if state.options.is_empty() {
                ui.label(text(tr!(fr: "Réglé par l'appareil", en: "Set by the camera"), 15.0, pal.muted));
                if chosen.is_some() && btn(ui, pal, tr!(fr: "Par défaut", en: "Default"), Btn::Secondary).clicked() {
                    self.storage.settings.camera_controls.remove(id);
                }
                return;
            }
            let mut next = chosen;
            if matches!(state.control, Control::Iso | Control::Shutter | Control::Aperture) {
                let current = chosen.or(state.value);
                let round = |ui: &mut egui::Ui, sign: &str, step: i32, next: &mut Option<u32>| {
                    let target = neighbour(&state.options, current, step).filter(|t| Some(*t) != current);
                    let button = egui::Button::new(strong(sign, 20.0, pal.ink)).fill(pal.bg).stroke(Stroke::new(1.0_f32, pal.line)).corner_radius(22).min_size(Vec2::new(44.0, 44.0));
                    if ui.add_enabled(target.is_some(), button).clicked() { *next = target; }
                };
                round(ui, "+", 1, &mut next);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(96.0, 44.0), Sense::hover());
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, label(current), ui::bold(17.0), if chosen.is_some() { pal.ink } else { pal.muted });
                round(ui, "−", -1, &mut next);
                if chosen.is_some() && btn(ui, pal, tr!(fr: "Par défaut", en: "Default"), Btn::Secondary).clicked() { next = None; }
            } else {
                let default = tr!(fr: "Par défaut", en: "Default");
                let shown = match chosen { Some(_) => label(chosen).to_owned(), None => format!("{default} ({})", label(state.value)) };
                egui::ComboBox::from_id_salt(("camera-control", id)).width(260.0).height(420.0)
                    .selected_text(text(shown, 15.0, pal.ink))
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(chosen.is_none(), default).clicked() { next = None; }
                        for (code, label) in &state.options {
                            if ui.selectable_label(chosen == Some(*code), label).clicked() { next = Some(*code); }
                        }
                    });
            }
            if next != chosen {
                match next {
                    Some(code) => { self.storage.settings.camera_controls.insert(id.into(), code); }
                    None => { self.storage.settings.camera_controls.remove(id); }
                }
            }
        });
    }

    // ------------------------------------------------------- preview and focus

    fn card_focus(&mut self, ui: &mut egui::Ui, pal: &Pal) {
        if let Some(result) = self.camera_page.test_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.camera_page.test_rx = None;
            match result {
                Some((image, size)) => {
                    let texture = ui.ctx().load_texture("camera-test-photo", image, TextureOptions::LINEAR);
                    self.camera_page.test = Some(TestPhoto { texture, size, full: false, at: Vec2::splat(0.5) });
                }
                None => self.camera_page.test_error = Some(tr!(fr: "photo illisible", en: "unreadable photo").into()),
            }
        }
        card(ui, pal, "", "", |ui| {
            ui.horizontal_top(|ui| {
                let side = 248.0;
                let width = (ui.available_width() - side - 18.0).max(240.0);
                let (rect, response) = ui.allocate_exact_size(Vec2::new(width, (width / 1.5).round()), Sense::click_and_drag());
                self.paint_preview(ui, rect, &response);
                ui.add_space(8.0);
                ui.vertical(|ui| { ui.set_width(side); self.preview_tools(ui, pal); });
            });
            if self.camera_page.controls.lens {
                ui.add_space(6.0);
                self.focus_slider(ui, pal);
            }
            // Webcams focus by themselves.
            if self.camera_page.controls.lens || self.storage.settings.camera_autofocus {
                divider(ui, pal);
                row(ui, pal, tr!(fr: "Mise au point automatique", en: "Autofocus"),
                    tr!(fr: "Refaite 2 s avant chaque photo, à la place du réglage ci-dessus. À éviter dans une salle sombre : l'appareil cherche et peut rater.",
                        en: "Done again 2 s before each photo, instead of the setting above. Avoid in a dark room: the camera hunts and can miss."), |ui| {
                    toggle(ui, pal, &mut self.storage.settings.camera_autofocus);
                });
            }
        });
    }

    /// The live view as the photo will be (not mirrored), or the test photo.
    fn paint_preview(&mut self, ui: &egui::Ui, rect: Rect, response: &egui::Response) {
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.rect_filled(rect, 0.0, Color32::from_rgb(18, 20, 19));
        let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        let tag = |label: &str| {
            let text = painter.layout_no_wrap(label.to_owned(), ui::bold(14.0), Color32::WHITE);
            let pill = Rect::from_min_size(rect.left_top() + Vec2::splat(12.0), text.size() + Vec2::new(20.0, 10.0));
            painter.rect_filled(pill, 8.0, Color32::from_black_alpha(170));
            painter.galley(pill.min + Vec2::new(10.0, 5.0), text, Color32::WHITE);
        };
        if let Some(test) = self.camera_page.test.as_mut() {
            let size = Vec2::new(test.size[0] as f32, test.size[1] as f32);
            if test.full {
                let ppp = ui.ctx().pixels_per_point();
                let view = rect.size() * ppp;
                if response.dragged() { test.at -= response.drag_delta() * ppp / size; }
                let uv = pixel_uv(size, view, test.at);
                test.at = uv.center().to_vec2();
                painter.image(test.texture.id(), ui::fit(uv.size() * size, rect), uv, Color32::WHITE);
                tag(tr!(fr: "Photo test à 100 % : faites glisser", en: "Test photo at 100%: drag it"));
            } else {
                painter.image(test.texture.id(), ui::fit(size, rect), whole, Color32::WHITE);
                tag(&tr!(fr: format!("Photo test, {} × {}", test.size[0], test.size[1]), en: format!("Test photo, {} × {}", test.size[0], test.size[1])));
            }
            return;
        }
        if self.camera_lost || self.camera_size().is_none() {
            ui::icon(&painter, rect.center() - Vec2::new(0.0, 20.0), 48.0, Color32::from_white_alpha(160), Icon::Camera);
            let label = if self.camera_lost { tr!(fr: "Appareil photo non connecté", en: "Camera not connected") } else { tr!(fr: "Connexion à l'appareil photo…", en: "Connecting to the camera…") };
            painter.text(rect.center() + Vec2::new(0.0, 34.0), Align2::CENTER_CENTER, label, ui::body(17.0), Color32::from_white_alpha(200));
            return;
        }
        let size = self.camera_size().expect("checked");
        // A camera without its own magnifier: the middle of its picture, enlarged.
        let uv = if self.camera_page.zoom && !self.camera_page.controls.zoom { Rect::from_center_size(Pos2::new(0.5, 0.5), Vec2::splat(1.0 / 3.0)) } else { whole };
        let area = ui::fit(size, rect);
        if !self.live.as_ref().is_some_and(|live| live.paint_part(&painter, area, uv, PhotoFilter::Original, 0.0, live_gl::Shade::default())) {
            if let Some(texture) = &self.preview_filtered { painter.image(texture.id(), area, uv, Color32::WHITE); }
        }
        if self.camera_page.zoom { tag(tr!(fr: "Loupe : centre de l'image", en: "Magnifier: middle of the picture")); }
    }

    fn preview_tools(&mut self, ui: &mut egui::Ui, pal: &Pal) {
        let wide = |ui: &mut egui::Ui, enabled: bool, label: &str, primary: bool| {
            let (fill, ink) = if primary { (pal.primary, pal.on_primary) } else { (pal.surface, pal.ink) };
            let button = egui::Button::new(strong(label, 15.0, ink)).fill(fill).corner_radius(10)
                .stroke(if primary { Stroke::NONE } else { Stroke::new(1.0_f32, ui::alpha(pal.ink, 60)) })
                .min_size(Vec2::new(ui.available_width(), 46.0));
            ui.add_enabled(enabled, button).clicked()
        };
        if self.camera_page.test.is_some() {
            ui.label(RichText::new(tr!(fr: "Photo test", en: "Test photo")).font(ui::display(20.0)).color(pal.ink));
            ui.label(text(tr!(fr: "Une vraie photo de l'appareil, avec les réglages actuels. Elle n'est ni enregistrée ni imprimée.",
                en: "A real photo from the camera, with the current settings. It is neither saved nor printed."), 14.0, pal.muted));
            let full = self.camera_page.test.as_ref().is_some_and(|t| t.full);
            if wide(ui, true, if full { tr!(fr: "Voir en entier", en: "See it whole") } else { tr!(fr: "Voir à 100 %", en: "See it at 100%") }, !full) {
                if let Some(test) = self.camera_page.test.as_mut() { test.full = !full; }
            }
            if wide(ui, true, tr!(fr: "Retour au direct", en: "Back to live"), full) { self.camera_page.test = None; }
        } else {
            let ready = !self.camera_lost && self.camera_size().is_some();
            let now = if ready { self.camera.sharpness() } else { 0.0 };
            self.camera_page.best = self.camera_page.best.max(now);
            let share = if self.camera_page.best > 0.0 { now / self.camera_page.best } else { 0.0 };
            ui.label(RichText::new(tr!(fr: "Netteté", en: "Sharpness")).font(ui::display(20.0)).color(pal.ink));
            progress(ui, pal, share, if share > 0.95 { pal.ok } else { pal.accent });
            ui.label(text(tr!(fr: "Barre pleine : le plus net vu jusqu'ici. Dépassez ce point, puis revenez dessus.",
                en: "Full bar: the sharpest seen so far. Go past that point, then come back to it."), 13.5, pal.muted));
            if ui.add(egui::Button::new(strong(tr!(fr: "Recommencer la mesure", en: "Start measuring again"), 13.5, pal.ink)).frame(false)).clicked() { self.camera_page.best = 0.0; }
            let zoom = self.camera_page.zoom;
            if wide(ui, ready, if zoom { tr!(fr: "Voir toute l'image", en: "See the whole picture") } else { tr!(fr: "Loupe", en: "Magnifier") }, zoom) {
                self.camera_page.zoom = !zoom;
                self.camera_page.best = 0.0;
                self.camera.send(CameraCommand::Zoom(!zoom));
            }
            if self.camera_page.controls.lens && wide(ui, ready, tr!(fr: "Mise au point auto", en: "Autofocus once"), false) {
                self.camera_page.best = 0.0;
                self.camera.send(CameraCommand::Focus);
            }
        }
        let busy = self.camera_page.test_asked.is_some() || self.camera_page.test_rx.is_some();
        let label = if busy { tr!(fr: "Photo en cours…", en: "Taking it…") } else if self.camera_page.test.is_some() { tr!(fr: "Reprendre une photo", en: "Take another") } else { tr!(fr: "Photo test", en: "Test photo") };
        if wide(ui, !busy && !self.camera_lost, label, self.camera_page.test.is_none()) {
            self.camera_page.zoom = false;
            self.camera_page.test_error = None;
            self.camera_page.test_asked = Some(Instant::now());
            self.camera.send(CameraCommand::Zoom(false));
            self.camera.send(CameraCommand::Capture);
            ui.ctx().request_repaint_after(TEST_TIMEOUT + Duration::from_millis(100));
        }
        if let Some(error) = &self.camera_page.test_error {
            ui.label(text(tr!(fr: format!("Photo ratée : {error}"), en: format!("Photo failed: {error}")), 13.5, pal.warn));
        }
    }

    /// Closer … farther. The kit moves the lens but never says where it is: the slider sets
    /// the direction and the speed, and comes back to the centre when released.
    fn focus_slider(&mut self, ui: &mut egui::Ui, pal: &Pal) {
        let ready = !self.camera_lost;
        ui.label(strong(tr!(fr: "Mise au point", en: "Focus"), 16.0, pal.ink));
        ui.add_enabled_ui(ready, |ui| ui.horizontal(|ui| {
            let step = |ui: &mut egui::Ui, label: &str| ui.add(egui::Button::new(strong(label, 15.0, pal.ink)).fill(pal.bg)
                .stroke(Stroke::new(1.0_f32, pal.line)).corner_radius(10).min_size(Vec2::new(112.0, 56.0))).clicked();
            if step(ui, tr!(fr: "− Plus près", en: "− Closer")) { self.camera.send(CameraCommand::DriveLens(-1)); }
            let width = ui.available_width() - 112.0 - ui.spacing().item_spacing.x;
            let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 56.0), Sense::click_and_drag());
            let page = &mut self.camera_page;
            let track = rect.shrink2(Vec2::new(24.0, 0.0));
            let held = response.is_pointer_button_down_on();
            if let Some(at) = response.interact_pointer_pos().filter(|_| held) {
                page.knob = ((at.x - track.center().x) / (track.width() / 2.0)).clamp(-1.0, 1.0);
                let speed = if page.knob_blocked { 0 } else { knob_speed(page.knob) };
                self.camera.send(CameraCommand::LensSpeed(speed));
                // Repeated while held: the lens stops by itself without it.
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            } else if page.knob != 0.0 {
                page.knob = 0.0;
                page.knob_blocked = false;
                self.camera.send(CameraCommand::LensSpeed(0));
            }
            let page = &self.camera_page;
            let painter = ui.painter();
            let bar = Rect::from_center_size(track.center(), Vec2::new(track.width(), 8.0));
            painter.rect_filled(bar, 4.0, ui::alpha(pal.ink, 36));
            for i in -4..=4 {
                let x = track.center().x + track.width() / 2.0 * i as f32 / 4.0;
                painter.vline(x, (rect.center().y + 12.0)..=(rect.center().y + if i == 0 { 24.0 } else { 18.0 }), Stroke::new(2.0_f32, ui::alpha(pal.ink, 90)));
            }
            let x = track.center().x + page.knob * track.width() / 2.0;
            painter.rect_filled(Rect::from_two_pos(Pos2::new(track.center().x, bar.top()), Pos2::new(x, bar.bottom())), 4.0, pal.primary);
            painter.circle(Pos2::new(x, rect.center().y), 20.0, pal.primary, Stroke::new(3.0_f32, pal.surface));
            if step(ui, tr!(fr: "Plus loin +", en: "Farther +")) { self.camera.send(CameraCommand::DriveLens(1)); }
        }));
        let manual = self.camera_page.controls.lens_wants_manual;
        match &self.camera_page.lens_error {
            Some(error) if manual => ui.label(text(tr!(fr: format!("L'objectif n'a pas bougé : {error}."), en: format!("The lens did not move: {error}.")), 13.5, pal.warn)),
            Some(error) => ui.label(text(tr!(fr: format!("L'objectif n'a pas bougé ({error}). Il est peut-être en bout de course, ou son interrupteur est sur MF : mettez-le sur AF."),
                en: format!("The lens did not move ({error}). It may be at the end of its travel, or its switch is on MF: set it to AF.")), 13.5, pal.warn)),
            None if manual => ui.label(text(tr!(fr: "Faites glisser et maintenez : plus loin du centre, plus vite. Relâchez pour arrêter. Les boutons avancent d'un cran fin. Appareil en mise au point manuelle (MF).",
                en: "Drag and hold: farther from the centre, faster. Release to stop. The buttons move by one fine step. Camera on manual focus (MF)."), 13.5, pal.muted)),
            None => ui.label(text(tr!(fr: "Faites glisser et maintenez : plus loin du centre, plus vite. Relâchez pour arrêter. Les boutons avancent d'un cran fin. Interrupteur de l'objectif sur AF.",
                en: "Drag and hold: farther from the centre, faster. Release to stop. The buttons move by one fine step. Lens switch on AF."), 13.5, pal.muted)),
        };
    }

    fn card_camera_choice(&mut self, ui: &mut egui::Ui, pal: &Pal) {
        // Unfolded when there is something to choose: camera lost, or demo mode.
        let summary = if self.storage.settings.demo_mode { tr!(fr: "Mode démo", en: "Demo mode").to_owned() } else { self.camera_label() };
        let low = matches!(self.camera_info.power, camera::Power::Battery(level) if level <= 20);
        let open = self.storage.settings.demo_mode || self.camera_lost || low;
        fold(ui, pal, "camera-choice", tr!(fr: "Caméra utilisée", en: "Camera in use"), &summary, open, |ui| {
            let hint = if self.device_scan.is_some() { tr!(fr: "Recherche…", en: "Searching…").to_owned() } else { tr!(fr: format!("{} caméra(s) détectée(s)", self.cameras.len()), en: format!("{} camera(s) found", self.cameras.len())) };
            row(ui, pal, tr!(fr: "Caméra", en: "Camera"), &hint, |ui| {
                if btn_enabled(ui, pal, self.device_scan.is_none(), tr!(fr: "Actualiser", en: "Refresh"), Btn::Secondary) { self.refresh_devices(ui.ctx()); }
                egui::ComboBox::from_id_salt("system-camera").width(260.0)
                    .selected_text(text(self.camera_label(), 15.0, pal.ink))
                    .show_ui(ui, |ui| {
                        let settings = &mut self.storage.settings;
                        for camera in &self.cameras {
                            let selected = camera.index == settings.camera_index && camera.provider == settings.camera_provider;
                            if ui.selectable_label(selected, &camera.name).clicked() {
                                settings.camera_index = camera.index;
                                // ISO, speed… are in each maker's own codes.
                                if settings.camera_provider != camera.provider { settings.camera_controls.clear(); }
                                settings.camera_provider.clone_from(&camera.provider);
                            }
                        }
                    });
            });
            if let Some(info) = self.camera_info_label().filter(|_| !self.storage.settings.demo_mode && !self.camera_lost) {
                divider(ui, pal);
                ui.label(text(if low { tr!(fr: format!("{info} — batterie faible : branchez l'appareil sur secteur."), en: format!("{info} — low battery: plug the camera into mains power.")) } else { info },
                    14.0, if low { pal.warn } else { pal.muted }));
            }
            divider(ui, pal);
            row(ui, pal, tr!(fr: "Mode démo", en: "Demo mode"), tr!(fr: "Photos de démonstration, sans caméra branchée.", en: "Demo photos, no camera plugged in."), |ui| {
                toggle(ui, pal, &mut self.storage.settings.demo_mode);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slider_rests_in_the_middle_and_speeds_up_outwards() {
        assert_eq!([0.0, 0.05, 0.1, 0.4, 1.0, -0.1, -1.0].map(knob_speed), [0, 0, 1, 2, 4, -1, -4]);
    }

    #[test]
    fn values_step_through_what_the_camera_offers() {
        let options: Vec<(u32, String)> = [0x48, 0x50, 0x58].map(|c| (c, String::new())).into();
        assert_eq!(neighbour(&options, Some(0x50), 1), Some(0x58));
        assert_eq!(neighbour(&options, Some(0x58), 1), Some(0x58));
        assert_eq!(neighbour(&options, None, -1), Some(0x58));
        assert_eq!(neighbour(&[], Some(1), 1), None);
    }

    #[test]
    fn pixel_view_stays_inside_the_photo() {
        let uv = pixel_uv(Vec2::new(3000.0, 2000.0), Vec2::new(600.0, 400.0), Vec2::new(0.0, 1.0));
        assert!(uv.min.x.abs() < 1e-5 && (uv.max.y - 1.0).abs() < 1e-5 && (uv.width() - 0.2).abs() < 1e-5);
    }
}
