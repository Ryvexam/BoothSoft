// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Maintenance → Vue d'ensemble: « Mettre à jour » (`docs/specs/UPDATES.md`).
//! The check, the download and the signature check run on the `bs-update`
//! thread; the page only reads a progress counter and a channel.

use super::*;
use crate::update::{self, Release};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{sync_channel, Receiver},
    },
};

/// State of the update card. Reset when maintenance closes (nothing runs then).
#[derive(Default)]
pub struct UpdateAdmin {
    stage: UpdateStage,
    rx: Option<Receiver<Msg>>,
    done: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
enum UpdateStage {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading(Release),
    Installing,
    Failed(String),
}

enum Msg {
    Checked(Result<Option<Release>, String>),
    Downloaded(Result<PathBuf, String>),
}

impl UpdateAdmin {
    pub fn busy(&self) -> bool { self.rx.is_some() }
}

impl Drop for UpdateAdmin {
    // Leaving maintenance stops a download in progress (no network during an event).
    fn drop(&mut self) { self.cancel.store(true, Ordering::Relaxed); }
}

impl Kiosk {
    fn update_spawn(&mut self, ctx: &egui::Context, work: impl FnOnce(&AtomicU64, &AtomicU64, &AtomicBool) -> Msg + Send + 'static) {
        let (tx, rx) = sync_channel(1);
        let (done, total, cancel) = (Arc::clone(&self.update.done), Arc::clone(&self.update.total), Arc::clone(&self.update.cancel));
        let wake = ctx.clone();
        let spawned = std::thread::Builder::new().name("bs-update".into()).spawn(move || {
            let message = work(&done, &total, &cancel);
            let _ = tx.send(message);
            wake.request_repaint_after(Duration::from_millis(1));
        });
        if spawned.is_ok() { self.update.rx = Some(rx); }
    }

    pub(super) fn update_busy(&self) -> bool { self.update.busy() }

    /// Card « Mise à jour »: current version, check, download, install and restart.
    pub(super) fn card_update(&mut self, ui: &mut egui::Ui, pal: &Pal) {
        if let Some(message) = self.update.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.update.rx = None;
            match message {
                Msg::Checked(Ok(Some(release))) => self.update.stage = UpdateStage::Available(release),
                Msg::Checked(Ok(None)) => self.update.stage = UpdateStage::UpToDate,
                Msg::Checked(Err(error)) | Msg::Downloaded(Err(error)) => {
                    crate::log::info(format!("Update: {error}"));
                    self.update.stage = UpdateStage::Failed(error);
                }
                Msg::Downloaded(Ok(staged)) => {
                    let version = match &self.update.stage { UpdateStage::Downloading(r) => r.version.clone(), _ => String::new() };
                    self.update.stage = UpdateStage::Installing;
                    match update::install_dir().ok_or_else(|| std::io::Error::other("no install folder"))
                        .and_then(|dir| update::install(&staged, &dir, &version)) {
                        Ok(_) => {
                            // Everything is on disk already: restart into the new version.
                            update::restart();
                        }
                        Err(error) => {
                            let error = tr!(fr: format!("installation impossible : {error}"), en: format!("cannot install: {error}"));
                            crate::log::info(format!("Update: {error}"));
                            self.update.stage = UpdateStage::Failed(error);
                        }
                    }
                }
            }
        }
        let current = env!("CARGO_PKG_VERSION");
        let subtitle = match &self.update.stage {
            UpdateStage::Idle => tr!(fr: format!("Version installée : {current}. La borne ne cherche jamais seule : rien ne change pendant un événement."), en: format!("Installed version: {current}. The booth never looks by itself: nothing changes during an event.")),
            UpdateStage::Checking => tr!(fr: "Recherche d'une nouvelle version…", en: "Looking for a new version…").into(),
            UpdateStage::UpToDate => tr!(fr: format!("La borne est à jour (version {current})."), en: format!("The booth is up to date (version {current}).")),
            UpdateStage::Available(release) => tr!(fr: format!("Version {} disponible (installée : {current}).", release.version), en: format!("Version {} available (installed: {current}).", release.version)),
            UpdateStage::Downloading(release) => tr!(fr: format!("Téléchargement de la version {}…", release.version), en: format!("Downloading version {}…", release.version)),
            UpdateStage::Installing => tr!(fr: "Installation, la borne redémarre…", en: "Installing, the booth restarts…").into(),
            UpdateStage::Failed(error) => tr!(fr: format!("Mise à jour impossible : {error}"), en: format!("Update failed: {error}")),
        };
        let mut action = None;
        card(ui, pal, tr!(fr: "Mise à jour", en: "Update"), &subtitle, |ui| {
            match &self.update.stage {
                UpdateStage::Available(release) => {
                    if !release.notes.trim().is_empty() {
                        ui.label(text(release.notes.trim(), 14.0, pal.muted));
                        ui.add_space(8.0);
                    }
                    ui.horizontal(|ui| {
                        if btn(ui, pal, &tr!(fr: format!("Mettre à jour vers {}", release.version), en: format!("Update to {}", release.version)), Btn::Primary).clicked() { action = Some(true); }
                        if btn(ui, pal, tr!(fr: "Plus tard", en: "Later"), Btn::Secondary).clicked() { action = Some(false); }
                    });
                }
                UpdateStage::Downloading(_) => {
                    let (done, total) = (self.update.done.load(Ordering::Relaxed), self.update.total.load(Ordering::Relaxed).max(1));
                    progress(ui, pal, done as f32 / total as f32, pal.primary);
                    ui.label(text(format!("{} / {}", crate::disk::human(done), crate::disk::human(total)), 13.5, pal.muted));
                }
                UpdateStage::Checking | UpdateStage::Installing => {}
                _ => {
                    if btn(ui, pal, tr!(fr: "Rechercher une mise à jour", en: "Check for updates"), Btn::Primary).clicked() { action = Some(false); }
                }
            }
        });
        match (action, &self.update.stage) {
            (Some(true), UpdateStage::Available(release)) => {
                let release = release.clone();
                let channel = self.update_channel.clone();
                let work = self.storage.root.join("updates");
                self.update.cancel.store(false, Ordering::Relaxed);
                self.update.done.store(0, Ordering::Relaxed);
                self.update.total.store(release.size, Ordering::Relaxed);
                self.update.stage = UpdateStage::Downloading(release.clone());
                crate::log::info(format!("Update: downloading {}", release.version));
                self.update_spawn(ui.ctx(), move |done, total, cancel| {
                    let _ = std::fs::create_dir_all(&work);
                    Msg::Downloaded(update::download(&release, &channel, &work, &|d, t| { done.store(d, Ordering::Relaxed); total.store(t, Ordering::Relaxed); }, cancel))
                });
            }
            (Some(false), UpdateStage::Available(_)) => self.update.stage = UpdateStage::Idle,
            (Some(false), UpdateStage::Idle | UpdateStage::UpToDate | UpdateStage::Failed(_)) => {
                self.update.stage = UpdateStage::Checking;
                let channel = self.update_channel.clone();
                crate::log::info(format!("Update: checking {}", channel.repo));
                self.update_spawn(ui.ctx(), move |_, _, _| Msg::Checked(update::check(&channel)));
            }
            _ => {}
        }
    }
}
