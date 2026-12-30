// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! The printer looks after itself (`docs/specs/PRINTER_STATUS.md`, roadmap Z3/Z4):
//! its state comes from the system queue (`printer_status.rs`), printed jobs are
//! confirmed by themselves, the paper left is counted, and a small card on the guest
//! screens says what to do at the printer (paper, ribbon, jam, cover, cable).

use super::*;
use crate::{paper::PaperCounter, printer_models::PrinterModel, printer_status::{Health, PrinterState, PrinterWatch}};
use std::collections::{HashMap, HashSet};

/// After this long out of the queue without having been seen, a job counts as printed.
const UNSEEN_PRINTED_AFTER: Duration = Duration::from_secs(180);

pub(super) struct Printing {
    pub watch: PrinterWatch,
    pub health: Health,
    pub watching: Option<String>,
    pub paper: PaperCounter,
    /// Spooler ids seen in the queue (a job that leaves it afterwards was printed).
    seen: HashSet<u32>,
    /// When each of our jobs was handed to the system.
    submitted: HashMap<String, Instant>,
    /// The system's default printer was looked up once.
    pub resolved: bool,
    /// Start of the printer animation on the card.
    pub guide_since: Option<Instant>,
    /// Maintenance › « Voir l'animation »: start of the preview.
    pub preview: Option<Instant>,
}

impl Printing {
    pub fn new(ctx: &egui::Context, root: &std::path::Path) -> Self {
        let wake = ctx.clone();
        Self {
            watch: PrinterWatch::start(Arc::new(move || wake.request_repaint_after(WAKE))),
            health: Health::default(),
            watching: None,
            paper: PaperCounter::open(root),
            seen: HashSet::new(),
            submitted: HashMap::new(),
            resolved: false,
            guide_since: None,
            preview: None,
        }
    }

    pub fn job_submitted(&mut self, job_id: &str) { self.submitted.insert(job_id.to_owned(), Instant::now()); }
}

/// `BOOTHSOFT_PRINTER_STATE=paper-out|ribbon-out|jam|open|offline`: shows that card
/// whatever the printer says (demonstrations, screenshots, tests).
fn forced_state() -> Option<PrinterState> {
    Some(match std::env::var("BOOTHSOFT_PRINTER_STATE").ok()?.as_str() {
        "paper-out" => PrinterState::PaperOut,
        "ribbon-out" => PrinterState::RibbonOut,
        "jam" => PrinterState::PaperJam,
        "open" => PrinterState::CoverOpen,
        "offline" => PrinterState::Offline,
        _ => return None,
    })
}

/// What the card on the guest screens says, and whether printing is stopped.
pub(super) struct PrinterCard {
    pub title: String,
    pub body: String,
    pub stopped: bool,
    /// Animated printer showing what to do (`printer_3d.rs`).
    pub guide: Option<super::printer_3d::Guide>,
}

impl Kiosk {
    /// Every frame (cheap): follows the chosen printer, reads the watcher's news.
    pub(super) fn printer_tick(&mut self) {
        let wanted = if self.storage.settings.print_enabled && !self.storage.settings.demo_mode {
            let chosen = self.storage.settings.printer_name.trim();
            if chosen.is_empty() { self.system_printer.clone() } else { Some(chosen.to_owned()) }
        } else { None };
        if wanted != self.printing.watching {
            self.printing.watch.watch(wanted.clone());
            self.printing.watching = wanted;
            self.printing.health = Health::default();
        }
        while let Ok(health) = self.printing.watch.events.try_recv() {
            let before = std::mem::replace(&mut self.printing.health, health);
            let now = &self.printing.health.state;
            // Paper or ribbon was out and the printer works again: a new roll is in.
            if before.state.roll_finished() && matches!(now, PrinterState::Ready | PrinterState::Printing) {
                self.printing.paper.roll_changed();
                let _ = self.printing.paper.save(&self.storage.root);
                crate::log::info("Paper: new roll detected (printer back after paper or ribbon out)");
            }
            self.confirm_printed_jobs();
        }
    }

    /// Our jobs that left the system queue without an error have been printed.
    fn confirm_printed_jobs(&mut self) {
        let health = &self.printing.health;
        if matches!(health.state, PrinterState::Unknown | PrinterState::Offline) { return; }
        let queued: HashSet<u32> = health.jobs.iter().map(|j| j.id).collect();
        self.printing.seen.extend(queued.iter().copied());
        let blocked = health.state.blocked();
        let done: Vec<String> = self.print_jobs.jobs.iter()
            .filter(|(_, job)| job.status == crate::print_jobs::JobStatus::Submitted)
            .filter_map(|(id, job)| {
                let spool = job.spooler_id.as_deref()?.trim().parse::<u32>().ok()?;
                if queued.contains(&spool) { return None; }
                let seen = self.printing.seen.contains(&spool);
                let old = self.printing.submitted.get(id).is_none_or(|at| at.elapsed() >= UNSEEN_PRINTED_AFTER);
                (seen || (old && !blocked)).then(|| id.clone())
            }).collect();
        if done.is_empty() { return; }
        let jobs_path = self.storage.root.join("print-jobs.json");
        let ledger_path = self.storage.root.join("print-ledger.json");
        for id in done {
            match self.print_jobs.confirm(&mut self.print_ledger, &id, &jobs_path, &ledger_path) {
                Ok(()) => {
                    self.printing.paper.printed_one();
                    self.printing.submitted.remove(&id);
                    crate::log::info(format!("Print {id} printed (left the system queue)"));
                }
                Err(error) => crate::log::info(format!("Print {id}: confirmation failed: {error}")),
            }
        }
        let _ = self.printing.paper.save(&self.storage.root);
    }

    /// The printer's state in words, for maintenance.
    pub(super) fn printer_state_label(&self) -> String {
        let state = match &self.printing.health.state {
            PrinterState::Unknown => tr!(fr: "État inconnu", en: "State unknown").to_owned(),
            PrinterState::Ready => tr!(fr: "Prête", en: "Ready").to_owned(),
            PrinterState::Printing => tr!(fr: "Impression en cours", en: "Printing").to_owned(),
            PrinterState::PaperOut => tr!(fr: "Plus de papier", en: "Out of paper").to_owned(),
            PrinterState::RibbonOut => tr!(fr: "Ruban terminé", en: "Ribbon finished").to_owned(),
            PrinterState::PaperJam => tr!(fr: "Papier coincé", en: "Paper jam").to_owned(),
            PrinterState::CoverOpen => tr!(fr: "Capot ouvert", en: "Cover open").to_owned(),
            PrinterState::Offline => tr!(fr: "Éteinte ou débranchée", en: "Off or unplugged").to_owned(),
            PrinterState::Paused => tr!(fr: "File en pause", en: "Queue paused").to_owned(),
            PrinterState::Error(words) => tr!(fr: format!("Problème : {words}"), en: format!("Problem: {words}")),
        };
        match self.paper_left() {
            Some(left) => tr!(fr: format!("{state} · papier : {left} tirage(s)"), en: format!("{state} · paper: {left} print(s)")),
            None => state,
        }
    }

    /// The photo printer model: chosen in maintenance, else recognised from the queue.
    pub(super) fn printer_model(&self) -> Option<&'static PrinterModel> {
        match self.storage.settings.printer_model.as_str() {
            "" => self.recognised_printer(),
            id => crate::printer_models::by_id(id),
        }
    }

    /// The model recognised from the queue or its driver, whatever the setting says.
    pub(super) fn recognised_printer(&self) -> Option<&'static PrinterModel> {
        self.printing.health.model.or_else(|| {
            let chosen = self.storage.settings.printer_name.trim();
            let name = if chosen.is_empty() { self.system_printer.as_deref()? } else { chosen };
            crate::printer_models::recognise(&[name])
        })
    }

    /// Something to do at the printer (maintenance overview turns orange).
    pub(super) fn printer_needs_care(&self) -> bool {
        self.printing.health.state.blocked() || self.paper_left().is_some_and(|left| left <= crate::paper::LOW)
    }

    /// Prints left in the roll, when its capacity is set.
    pub(super) fn paper_left(&self) -> Option<u32> {
        self.printing.paper.left(self.storage.settings.paper_roll_capacity)
    }

    /// The card to show on guest screens, if any.
    pub(super) fn printer_card(&self) -> Option<PrinterCard> {
        if forced_state().is_none() && (!self.storage.settings.print_enabled || self.storage.settings.demo_mode) { return None; }
        use super::printer_3d::Guide;
        let guide_for = |state: &PrinterState| match state {
            PrinterState::PaperOut | PrinterState::RibbonOut => Some(Guide::Media),
            PrinterState::CoverOpen => Some(Guide::Close),
            PrinterState::PaperJam => Some(Guide::Jam),
            _ => None,
        };
        let forced = forced_state();
        let state = forced.as_ref().unwrap_or(&self.printing.health.state);
        let guide = guide_for(state);
        let stopped = |title: &str, body: String| Some(PrinterCard { title: title.to_owned(), body, stopped: true, guide });
        let after = tr!(fr: "Les photos continuent, les tirages sortiront juste après.", en: "Photos go on, prints come out right after.");
        match state {
            PrinterState::PaperOut => stopped(tr!(fr: "Plus de papier", en: "Out of paper"), tr!(fr: format!("Changez le rouleau et le ruban de l’imprimante. {after}"), en: format!("Change the printer’s roll and ribbon. {after}"))),
            PrinterState::RibbonOut => stopped(tr!(fr: "Ruban terminé", en: "Ribbon finished"), tr!(fr: format!("Changez le ruban et le rouleau de l’imprimante. {after}"), en: format!("Change the printer’s ribbon and roll. {after}"))),
            PrinterState::PaperJam => stopped(tr!(fr: "Papier coincé", en: "Paper jam"), tr!(fr: format!("Ouvrez l’imprimante et retirez la feuille coincée. {after}"), en: format!("Open the printer and remove the stuck sheet. {after}"))),
            PrinterState::CoverOpen => stopped(tr!(fr: "Imprimante ouverte", en: "Printer open"), tr!(fr: format!("Refermez bien le capot et remettez le bac à déchets. {after}"), en: format!("Close the top door and put the trash box back. {after}"))),
            PrinterState::Offline => stopped(tr!(fr: "Imprimante éteinte ou débranchée", en: "Printer off or unplugged"), tr!(fr: format!("Allumez-la et vérifiez son câble USB. {after}"), en: format!("Switch it on and check its USB cable. {after}"))),
            PrinterState::Paused => stopped(tr!(fr: "Impression en pause", en: "Printing paused"), tr!(fr: format!("La file d’impression est en pause sur l’ordinateur. {after}"), en: format!("The print queue is paused on the computer. {after}"))),
            PrinterState::Error(words) => stopped(tr!(fr: "L’imprimante signale un problème", en: "The printer reports a problem"), tr!(fr: format!("« {words} ». Éteignez-la puis rallumez-la. {after}"), en: format!("“{words}”. Switch it off and on again. {after}"))),
            _ => match self.paper_left() {
                Some(0) => Some(PrinterCard { title: tr!(fr: "Rouleau sans doute terminé", en: "Roll probably finished").into(),
                    body: tr!(fr: "Prévoyez un rouleau et un ruban neufs.", en: "Have a new roll and ribbon ready.").into(), stopped: false, guide: None }),
                Some(left) if left <= crate::paper::LOW => Some(PrinterCard { title: tr!(fr: "Papier bientôt fini", en: "Paper running low").into(),
                    body: tr!(fr: format!("Environ {left} tirages restants : prévoyez un rouleau et un ruban neufs."), en: format!("About {left} prints left: have a new roll and ribbon ready.")), stopped: false, guide: None }),
                _ => None,
            },
        }
    }

    /// Card in the top-left of the guest screens (below the maintenance corner); with
    /// the animated printer when there is something to do at it.
    pub(super) fn paint_printer_card(&mut self, ui: &egui::Ui) {
        if !matches!(self.screen, Screen::Welcome | Screen::Ready | Screen::Thanks | Screen::Review | Screen::Pick) { return; }
        let Some(card) = self.printer_card() else { self.printing.guide_since = None; return };
        let rect = ui.max_rect();
        let scale = (rect.height() / 800.0).clamp(0.8, 1.6);
        let painter = ui.painter();
        let width = if card.guide.is_some() { 440.0 } else { 380.0 } * scale;
        let model_h = if card.guide.is_some() { 250.0 * scale } else { 0.0 };
        let t = card.guide.map_or(0.0, |_| self.printing.guide_since.get_or_insert_with(Instant::now).elapsed().as_secs_f32());
        let printer = self.printer_model();
        let step = card.guide.map(|g| super::printer_3d::steps(printer, g)[super::printer_3d::step_at(g, t)]);
        let wrap = width - 40.0 * scale;
        let title = painter.layout(card.title, ui::bold(19.0 * scale), Color32::WHITE, wrap);
        let step = step.map(|s| painter.layout(s.to_owned(), ui::bold(16.0 * scale), Color32::WHITE, wrap));
        let body = painter.layout(card.body, ui::body(15.0 * scale), Color32::from_white_alpha(225), wrap);
        let height = model_h + title.size().y + step.as_ref().map_or(0.0, |s| s.size().y + 8.0 * scale) + body.size().y + 34.0 * scale;
        let area = Rect::from_min_size(rect.min + Vec2::new(24.0, 104.0) * scale, Vec2::new(width, height));
        let fill = if card.stopped { Color32::from_rgba_unmultiplied(170, 40, 40, 238) } else { Color32::from_rgba_unmultiplied(150, 95, 10, 238) };
        painter.rect_filled(area, CornerRadius::same(16), fill);
        let mut at = area.min + Vec2::new(20.0, 14.0) * scale;
        if let Some(guide) = card.guide {
            let stage = Rect::from_min_size(area.min + Vec2::new(10.0, 8.0) * scale, Vec2::new(width - 20.0 * scale, model_h - 8.0 * scale));
            painter.rect_filled(stage, CornerRadius::same(12), Color32::from_white_alpha(235));
            super::printer_3d::paint(painter, stage, printer, guide, t, Color32::from_rgb(255, 170, 0));
            at.y += model_h;
            // The animation runs only while this card is up.
            ui.ctx().request_repaint_after(Duration::from_millis(66));
        }
        let title_height = title.size().y;
        painter.galley(at, title, Color32::WHITE);
        at.y += title_height + 6.0 * scale;
        if let Some(step) = step {
            let step_height = step.size().y;
            painter.galley(at, step, Color32::WHITE);
            at.y += step_height + 8.0 * scale;
        }
        painter.galley(at, body, Color32::WHITE);
    }
}
