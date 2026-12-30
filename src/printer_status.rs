// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! What the printer is doing, read from the operating system's print queue
//! (`docs/specs/PRINTER_STATUS.md`, roadmap Z3).
//!
//! The `bs-printer-watch` thread asks the queue every few seconds (one cheap system
//! call, the interface is woken only when something changed): out of paper or ribbon,
//! jam, cover open, offline, paused, and which of our print jobs are still queued.
//! A job that left the queue without an error has been printed: the booth confirms it
//! by itself (no more « à vérifier »).

use crate::printer_models::PrinterModel;
use std::{
    sync::{mpsc::{self, Receiver, Sender}, Arc},
    thread,
    time::Duration,
};

/// How often the queue is read.
const POLL: Duration = Duration::from_secs(4);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PrinterState {
    /// Not read yet, or not readable on this system.
    #[default]
    Unknown,
    Ready,
    Printing,
    PaperOut,
    /// Dye-sublimation ribbon (or ink) finished.
    RibbonOut,
    PaperJam,
    CoverOpen,
    /// Unplugged, switched off, or set to work offline.
    Offline,
    /// The queue is paused in the system.
    Paused,
    /// Any other error the printer reports (its own words).
    Error(String),
}

impl PrinterState {
    /// Printing cannot go on until someone does something at the printer.
    pub fn blocked(&self) -> bool {
        matches!(self, Self::PaperOut | Self::RibbonOut | Self::PaperJam | Self::CoverOpen | Self::Offline | Self::Paused | Self::Error(_))
    }

    /// Ends a roll: paper or ribbon out.
    pub fn roll_finished(&self) -> bool { matches!(self, Self::PaperOut | Self::RibbonOut) }

    /// For the log (English).
    pub fn code(&self) -> String {
        match self {
            Self::Error(text) => format!("error ({text})"),
            other => format!("{other:?}").to_lowercase(),
        }
    }
}

/// One job of the system queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpoolJob {
    pub id: u32,
    pub error: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Health {
    pub state: PrinterState,
    /// Jobs still in the system queue.
    pub jobs: Vec<SpoolJob>,
    /// The photo printer model, when the booth knows it.
    pub model: Option<&'static PrinterModel>,
}

/// The driver's own message, short enough for a card.
fn first_words(words: &[String]) -> String {
    words.iter().map(|w| w.trim()).find(|w| !w.is_empty()).unwrap_or("error").chars().take(80).collect()
}

/// What `lpstat -p NAME -l` says about the printer's state: the message under the first
/// line and the alerts, never the description or place typed by the operator.
#[cfg_attr(windows, allow(dead_code))]
fn cups_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    for line in text.lines().skip(1).map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(alerts) = line.strip_prefix("Alerts:") {
            if alerts.trim() != "none" { words.push(alerts.trim().to_owned()); }
        } else if words.is_empty() && !["Form mounted", "Content types", "Printer types", "Description", "Location", "Connection", "Interface", "On fault", "After fault", "Users allowed", "Forms allowed", "Banner required", "Charset sets", "Default ", "(none)", "(all)"].iter().any(|key| line.starts_with(key)) {
            words.push(line.to_owned());
        }
    }
    words
}

/// Status bits of a Windows print queue (`PRINTER_STATUS_*`) and job (`JOB_STATUS_*`),
/// plus what the driver writes in words: turned into one state.
pub fn classify(status: u32, work_offline: bool, job_status: &[u32], words: &[String]) -> PrinterState {
    const PAUSED: u32 = 0x1;
    const ERROR: u32 = 0x2;
    const PAPER_JAM: u32 = 0x8;
    const PAPER_OUT: u32 = 0x10;
    const PAPER_PROBLEM: u32 = 0x40;
    const OFFLINE: u32 = 0x80;
    const PRINTING: u32 = 0x400;
    const NOT_AVAILABLE: u32 = 0x1000;
    const NO_TONER: u32 = 0x40000;
    const USER_INTERVENTION: u32 = 0x10_0000;
    const DOOR_OPEN: u32 = 0x40_0000;
    const JOB_ERROR: u32 = 0x2;
    const JOB_PRINTING: u32 = 0x10;
    const JOB_OFFLINE: u32 = 0x20;
    const JOB_PAPEROUT: u32 = 0x40;
    const JOB_BLOCKED: u32 = 0x200;
    const JOB_INTERVENTION: u32 = 0x400;

    // The driver's own words come first: dye-sublimation printers say "ribbon" or
    // "paper end" where the generic bits only say "error".
    // CUPS writes the same things with dashes (« media-empty-error »).
    let text = words.join(" ").to_lowercase().replace(['-', '_'], " ");
    let says = |keys: &[&str]| keys.iter().any(|k| text.contains(k));
    let jobs = job_status.iter().fold(0, |all, s| all | s);
    // The head is too hot: the printer waits and goes on by itself.
    if says(&["cooling", "cool down", "refroidissement"]) { return PrinterState::Printing; }
    if says(&["jam", "bourrage"]) || status & PAPER_JAM != 0 { return PrinterState::PaperJam; }
    if says(&["cover", "door", "capot", "couvercle", "trash box", "scrap box", "waste box", "strip bin", "dust box", "bac à", "bac a "]) || status & DOOR_OPEN != 0 { return PrinterState::CoverOpen; }
    // The wrong roll or ribbon, or one badly set: not finished, so the count of paper goes on.
    if says(&["mismatch", "ribbon error", "paper error", "ribbon missing", "setting error", "paper not ready", "ribbon type"]) { return PrinterState::Error(first_words(words)); }
    if says(&["ribbon", "ruban", "ink end", "no ink", "ink out", "marker supply empty"]) || status & NO_TONER != 0 { return PrinterState::RibbonOut; }
    if says(&["paper end", "paper out", "paper empty", "out of paper", "media end", "no paper", "plus de papier", "fin de papier", "manque de papier", "papier épuisé", "media empty", "media needed"])
        || status & PAPER_OUT != 0 || jobs & JOB_PAPEROUT != 0 {
        return PrinterState::PaperOut;
    }
    if work_offline || status & (OFFLINE | NOT_AVAILABLE) != 0 || jobs & JOB_OFFLINE != 0 || says(&["offline", "hors ligne", "not connected"]) {
        return PrinterState::Offline;
    }
    if status & PAUSED != 0 { return PrinterState::Paused; }
    if status & (ERROR | PAPER_PROBLEM | USER_INTERVENTION) != 0 || jobs & (JOB_ERROR | JOB_BLOCKED | JOB_INTERVENTION) != 0 {
        return PrinterState::Error(first_words(words));
    }
    if status & PRINTING != 0 || jobs & JOB_PRINTING != 0 { return PrinterState::Printing; }
    PrinterState::Ready
}

#[cfg(target_os = "windows")]
pub fn read(printer: &str) -> std::io::Result<Health> {
    use std::{io, iter, mem, ptr, slice};
    use windows_sys::Win32::Graphics::Printing::{
        ClosePrinter, EnumJobsW, GetPrinterW, OpenPrinterW, JOB_INFO_1W, PRINTER_ATTRIBUTE_WORK_OFFLINE, PRINTER_HANDLE,
        PRINTER_INFO_4W, PRINTER_INFO_6,
    };
    if !crate::printer::valid_printer_name(printer) { return Err(io::Error::new(io::ErrorKind::InvalidInput, "printer name")); }
    let name: Vec<u16> = printer.encode_utf16().chain(iter::once(0)).collect();
    let text = |p: *const u16| -> String {
        if p.is_null() { return String::new(); }
        let mut len = 0usize;
        // SAFETY: Windows strings are NUL-terminated; the scan is bounded.
        unsafe { while len < 256 && *p.add(len) != 0 { len += 1; } }
        String::from_utf16_lossy(unsafe { slice::from_raw_parts(p, len) })
    };
    // SAFETY: handles and buffers are owned here and released before returning;
    // Windows writes at most the given sizes into word-aligned buffers.
    unsafe {
        let mut handle: PRINTER_HANDLE = mem::zeroed();
        if OpenPrinterW(name.as_ptr(), &mut handle, ptr::null()) == 0 { return Err(io::Error::last_os_error()); }
        // Level 6: the status bits; level 4: the attributes (work offline).
        let level = |level: u32| -> Option<Vec<usize>> {
            let mut needed = 0u32;
            GetPrinterW(handle, level, ptr::null_mut(), 0, &mut needed);
            let mut info = vec![0usize; (needed as usize).div_ceil(mem::size_of::<usize>()).max(1)];
            (needed > 0 && GetPrinterW(handle, level, info.as_mut_ptr().cast(), (info.len() * mem::size_of::<usize>()) as u32, &mut needed) != 0).then_some(info)
        };
        let Some(six) = level(6) else { let error = io::Error::last_os_error(); ClosePrinter(handle); return Err(error); };
        let status = (*six.as_ptr().cast::<PRINTER_INFO_6>()).dwStatus;
        let attributes = level(4).map_or(0, |four| (*four.as_ptr().cast::<PRINTER_INFO_4W>()).Attributes);
        let count = 64u32;
        let mut needed = 0u32;
        let mut jobs = Vec::new();
        let mut words = Vec::new();
        let mut job_status = Vec::new();
        if count > 0 {
            let mut returned = 0u32;
            EnumJobsW(handle, 0, count, 1, ptr::null_mut(), 0, &mut needed, &mut returned);
            let mut buffer = vec![0usize; (needed as usize).div_ceil(mem::size_of::<usize>()).max(1)];
            if needed > 0 && EnumJobsW(handle, 0, count, 1, buffer.as_mut_ptr().cast(), (buffer.len() * mem::size_of::<usize>()) as u32, &mut needed, &mut returned) != 0 {
                let returned = (returned as usize).min(buffer.len() * mem::size_of::<usize>() / mem::size_of::<JOB_INFO_1W>());
                for job in slice::from_raw_parts(buffer.as_ptr().cast::<JOB_INFO_1W>(), returned) {
                    job_status.push(job.Status);
                    let words_here = text(job.pStatus);
                    if !words_here.is_empty() { words.push(words_here); }
                    jobs.push(SpoolJob { id: job.JobId, error: job.Status & (0x2 | 0x40 | 0x200 | 0x400) != 0 });
                }
            }
        }
        ClosePrinter(handle);
        let state = classify(status, attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0, &job_status, &words);
        Ok(Health { state, jobs, model: None })
    }
}

/// CUPS: `lpstat -p NAME -l` says whether the queue is enabled and why it stopped;
/// `lpstat -o NAME` lists its jobs (`NAME-42`).
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn read(printer: &str) -> std::io::Result<Health> {
    use std::process::Command;
    if !crate::printer::valid_printer_name(printer) { return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "printer name")); }
    let state = Command::new("lpstat").args(["-p", printer, "-l"]).env("LC_ALL", "C").output()?;
    let text = String::from_utf8_lossy(&state.stdout).to_string();
    let disabled = text.contains("disabled");
    let mut words = cups_words(&text);
    // Not every `lpstat` lists the alerts: the queue's own attribute does.
    words.extend(crate::printer::cups_attribute(printer, "printer-state-reasons").filter(|reasons| reasons != "none"));
    let listed = Command::new("lpstat").args(["-o", printer]).env("LC_ALL", "C").output()?;
    let jobs = String::from_utf8_lossy(&listed.stdout).lines()
        .filter_map(|line| line.split_whitespace().next()?.rsplit('-').next()?.parse().ok())
        .map(|id| SpoolJob { id, error: false }).collect();
    let state = match classify(if disabled { 0x1 } else { 0 }, false, &[], &words) {
        PrinterState::Ready if text.contains("now printing") => PrinterState::Printing,
        other => other,
    };
    Ok(Health { state, jobs, model: None })
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub fn read(_printer: &str) -> std::io::Result<Health> { Ok(Health::default()) }

/// Background reader of the print queue. `watch(Some(name))` starts watching a
/// printer, `watch(None)` stops (printing off): the thread then sleeps.
pub struct PrinterWatch {
    tx: Sender<Option<String>>,
    pub events: Receiver<Health>,
}

impl PrinterWatch {
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (tx, commands) = mpsc::channel::<Option<String>>();
        let (reply, events) = mpsc::channel();
        let spawned = thread::Builder::new().name("bs-printer-watch".into()).spawn(move || {
            let mut printer: Option<String> = None;
            let mut last: Option<Health> = None;
            let mut model = None;
            loop {
                let command = if printer.is_some() { commands.recv_timeout(POLL) } else { commands.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected) };
                match command {
                    Ok(next) => { if next != printer { last = None; model = next.as_deref().and_then(crate::printer::model_of); } printer = next; }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
                let Some(name) = printer.as_deref() else { continue };
                let mut health = read(name).unwrap_or(Health { state: PrinterState::Offline, ..Health::default() });
                health.model = model;
                if last.as_ref() != Some(&health) {
                    if last.as_ref().map(|l| &l.state) != Some(&health.state) {
                        crate::log::info(format!("Printer {name}: {}", health.state.code()));
                    }
                    last = Some(health.clone());
                    if reply.send(health).is_err() { break; }
                    wake();
                }
            }
        });
        if let Err(error) = spawned { crate::log::info(format!("Printer watch not started: {error}")); }
        Self { tx, events }
    }

    pub fn watch(&self, printer: Option<String>) { let _ = self.tx.send(printer); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_bits_and_driver_words_become_one_state() {
        assert_eq!(classify(0, false, &[], &[]), PrinterState::Ready);
        assert_eq!(classify(0x10, false, &[], &[]), PrinterState::PaperOut);
        assert_eq!(classify(0x2, false, &[0x2], &["Ribbon End".into()]), PrinterState::RibbonOut);
        assert_eq!(classify(0, false, &[0x400], &["Paper End".into()]), PrinterState::PaperOut);
        assert_eq!(classify(0, true, &[], &[]), PrinterState::Offline);
        assert_eq!(classify(0x80, false, &[], &[]), PrinterState::Offline);
        assert_eq!(classify(0x1, false, &[], &[]), PrinterState::Paused);
        assert_eq!(classify(0x40_0000, false, &[], &[]), PrinterState::CoverOpen);
        assert_eq!(classify(0x8, false, &[], &[]), PrinterState::PaperJam);
        // The words of a dye-sublimation driver (DNP QW410 status monitor).
        assert_eq!(classify(0x2, false, &[0x2], &["No trash box".into()]), PrinterState::CoverOpen);
        assert_eq!(classify(0x2, false, &[0x2], &["Top Door open".into()]), PrinterState::CoverOpen);
        assert_eq!(classify(0x2, false, &[0x2], &["Paper end".into()]), PrinterState::PaperOut);
        assert_eq!(classify(0, false, &[0x10], &[]), PrinterState::Printing);
        assert_eq!(classify(0x2, false, &[], &["Head temperature".into()]), PrinterState::Error("Head temperature".into()));
        // Words of the DNP, Citizen, HiTi, Sinfonia and Mitsubishi manuals.
        let says = |words: &str| classify(0x2, false, &[0x2], &[words.to_owned()]);
        for (words, state) in [
            ("Door is Open", PrinterState::CoverOpen), ("No Scrap Box", PrinterState::CoverOpen), ("Cover Open", PrinterState::CoverOpen),
            ("Ribbon end", PrinterState::RibbonOut), ("Ribbon Out", PrinterState::RibbonOut), ("Paper Out", PrinterState::PaperOut),
            ("Paper Jam", PrinterState::PaperJam), ("Bourrage papier", PrinterState::PaperJam), ("Cooling head", PrinterState::Printing), ("Head Cool Down", PrinterState::Printing),
            ("Ribbon Mismatch", PrinterState::Error("Ribbon Mismatch".into())), ("Ribbon error", PrinterState::Error("Ribbon error".into())),
            ("Paper size setting error", PrinterState::Error("Paper size setting error".into())),
            ("media-empty-error", PrinterState::PaperOut), ("marker-supply-empty-error", PrinterState::RibbonOut), ("cover-open-report", PrinterState::CoverOpen),
        ] { assert_eq!(says(words), state, "{words}"); }
        assert!(!says("Ribbon Mismatch").roll_finished(), "the paper count goes on");
        assert!(PrinterState::PaperOut.blocked() && PrinterState::PaperOut.roll_finished());
        assert!(!PrinterState::Printing.blocked());
    }

    #[test]
    fn cups_state_ignores_what_the_operator_typed() {
        let text = |message: &str, alerts: &str| format!("printer Borne is idle.  enabled since Wed\n{message}\tForm mounted:\n\tContent types: any\n\tPrinter types: unknown\n\tDescription: Imprimante papier, ruban door\n\tAlerts: {alerts}\n\tLocation: back door\n\tConnection: direct\n\tInterface: /etc/cups/ppd/Borne.ppd\n\tOn fault: no alert\n\tAfter fault: continue\n\tUsers allowed:\n\t\t(all)\n\tForms allowed:\n\t\t(none)\n\tBanner required\n\tCharset sets:\n\t\t(none)\n\tDefault pitch:\n\tDefault page size:\n\tDefault port settings:\n");
        assert_eq!(classify(0, false, &[], &cups_words(&text("", "none"))), PrinterState::Ready);
        assert_eq!(classify(0, false, &[], &cups_words(&text("", "media-empty-error"))), PrinterState::PaperOut);
        assert_eq!(classify(0, false, &[], &cups_words(&text("\tRibbon end\n", "none"))), PrinterState::RibbonOut);
    }
}
