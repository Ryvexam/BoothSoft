// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Backup copy on a USB key (`docs/specs/USB_BACKUP.md`).
//!
//! When the setting is on and a removable drive is plugged in, the `bs-usb-backup`
//! thread mirrors the photos (`BoothSoft/sessions`) to `<key>/BoothSoft-backup/sessions`
//! every 10 seconds: only new or changed files are copied, never deleted on the key.
//! A key plugged in during the event catches up with everything taken before.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{mpsc::{self, Receiver, Sender}, Arc},
    thread,
    time::{Duration, SystemTime},
};

const EVERY: Duration = Duration::from_secs(10);
/// Folder created at the root of the key.
pub const FOLDER: &str = "BoothSoft-backup";
/// A file written less than this long ago may still be being written: next round.
const SETTLE: Duration = Duration::from_secs(2);
/// Keep this much free on the key.
const KEEP_FREE: u64 = 50 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupStatus {
    /// The key in use, if one is plugged in.
    pub drive: Option<PathBuf>,
    /// Files copied since the start of BoothSoft.
    pub copied: u64,
    /// Every photo is on the key (as of the last round).
    pub up_to_date: bool,
    /// Last problem, in the system's words (key full, read-only…).
    pub error: Option<String>,
}

/// Removable drives plugged in now (USB keys, SD cards).
#[cfg(target_os = "windows")]
pub fn removable_drives() -> Vec<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const DRIVE_REMOVABLE: u32 = 2;
    // SAFETY: plain queries; the root string is NUL-terminated.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| mask & (1 << i) != 0).filter_map(|i| {
        let letter = char::from(b'A' + i);
        let root: Vec<u16> = format!("{letter}:\\").encode_utf16().chain(std::iter::once(0)).collect();
        (unsafe { GetDriveTypeW(root.as_ptr()) } == DRIVE_REMOVABLE).then(|| PathBuf::from(format!("{letter}:\\")))
    }).collect()
}

/// Removable drives plugged in now: what the desktop mounts under `/media`, `/run/media`
/// (Linux) or `/Volumes` (macOS, except the system disk).
#[cfg(not(target_os = "windows"))]
pub fn removable_drives() -> Vec<PathBuf> {
    let user = std::env::var("USER").unwrap_or_default();
    let bases = [PathBuf::from("/Volumes"), Path::new("/media").join(&user), Path::new("/run/media").join(&user)];
    bases.iter().filter_map(|base| fs::read_dir(base).ok()).flat_map(|entries| entries.flatten())
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && fs::read_link(path).is_err())
        .collect()
}

/// Copies what is missing or changed from `source` to `target` (folders kept, depth 4).
/// Returns (files copied, files waiting for a next round).
pub fn mirror(source: &Path, target: &Path) -> io::Result<(u64, u64)> {
    fn walk(source: &Path, target: &Path, depth: u8, copied: &mut u64, waiting: &mut u64) -> io::Result<()> {
        let Ok(entries) = fs::read_dir(source) else { return Ok(()) };
        for entry in entries.flatten() {
            let kind = entry.file_type()?;
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') || kind.is_symlink() { continue; }
            let (from, to) = (entry.path(), target.join(&name));
            if kind.is_dir() {
                if depth < 4 { walk(&from, &to, depth + 1, copied, waiting)?; }
                continue;
            }
            let meta = entry.metadata()?;
            if fs::metadata(&to).is_ok_and(|done| done.len() == meta.len()) { continue; }
            if meta.modified().ok().and_then(|m| SystemTime::now().duration_since(m).ok()).is_some_and(|age| age < SETTLE) {
                *waiting += 1;
                continue;
            }
            fs::create_dir_all(target)?;
            // Written aside, then renamed: a key pulled out mid-copy leaves no half photo.
            let part = target.join(format!(".{}.part", name.to_string_lossy()));
            fs::copy(&from, &part)?;
            fs::rename(&part, &to)?;
            *copied += 1;
        }
        Ok(())
    }
    let (mut copied, mut waiting) = (0, 0);
    walk(source, target, 0, &mut copied, &mut waiting)?;
    Ok((copied, waiting))
}

/// Background copier. `set(Some(data folder))` turns it on, `set(None)` off.
pub struct UsbBackup {
    tx: Sender<Option<PathBuf>>,
    pub events: Receiver<BackupStatus>,
}

impl UsbBackup {
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (tx, commands) = mpsc::channel::<Option<PathBuf>>();
        let (reply, events) = mpsc::channel();
        let spawned = thread::Builder::new().name("bs-usb-backup".into()).spawn(move || {
            let mut root: Option<PathBuf> = None;
            let mut status = BackupStatus::default();
            loop {
                let command = if root.is_some() { commands.recv_timeout(EVERY) } else { commands.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected) };
                match command {
                    Ok(next) => root = next,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
                let mut next = BackupStatus { copied: status.copied, ..BackupStatus::default() };
                if let Some(data) = root.as_deref() {
                    let drive = removable_drives().into_iter()
                        .find(|drive| crate::disk::free_bytes(drive).is_some_and(|free| free > KEEP_FREE));
                    if let Some(drive) = drive {
                        // Copies made before 0.35.0 take the names the photos have now, instead of
                        // being copied a second time (once, when the key is plugged in).
                        if status.drive.as_deref() != Some(drive.as_path()) {
                            crate::storage::tidy_events(&drive.join(FOLDER).join("sessions"));
                        }
                        match mirror(&data.join("sessions"), &drive.join(FOLDER).join("sessions")) {
                            Ok((copied, waiting)) => {
                                if copied > 0 { crate::log::info(format!("USB backup: {copied} file(s) copied to {}", drive.display())); }
                                next.copied += copied;
                                next.up_to_date = waiting == 0;
                            }
                            Err(error) => next.error = Some(error.to_string()),
                        }
                        next.drive = Some(drive);
                    }
                }
                if next != status {
                    if next.drive != status.drive {
                        crate::log::info(match &next.drive { Some(d) => format!("USB backup: key {}", d.display()), None => "USB backup: no key".into() });
                    }
                    if let Some(error) = next.error.as_ref().filter(|e| status.error.as_ref() != Some(*e)) {
                        crate::log::info(format!("USB backup failed: {error}"));
                    }
                    status = next.clone();
                    if reply.send(next).is_err() { break; }
                    wake();
                }
            }
        });
        if let Err(error) = spawned { crate::log::info(format!("USB backup not started: {error}")); }
        Self { tx, events }
    }

    pub fn set(&self, data: Option<PathBuf>) { let _ = self.tx.send(data); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_only_what_is_new_and_keeps_folders() {
        let root = std::env::temp_dir().join(format!("boothsoft-usb-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (source, key) = (root.join("sessions"), root.join("key"));
        fs::create_dir_all(source.join("2026-12-05-lea-hugo/cadre")).unwrap();
        fs::write(source.join("2026-12-05-lea-hugo/cadre/20261205-203512-01.jpg"), b"jpeg").unwrap();
        fs::write(source.join("2026-12-05-lea-hugo/20261205-203512-01.jpg"), b"jpeg").unwrap();
        // Written just now: waits for the next round.
        let first = mirror(&source, &key).unwrap();
        assert_eq!(first, (0, 2));
        let old = SystemTime::now() - Duration::from_secs(60);
        for file in ["2026-12-05-lea-hugo/cadre/20261205-203512-01.jpg", "2026-12-05-lea-hugo/20261205-203512-01.jpg"] {
            fs::File::options().write(true).open(source.join(file)).unwrap().set_modified(old).unwrap();
        }
        assert_eq!(mirror(&source, &key).unwrap(), (2, 0));
        assert_eq!(fs::read(key.join("2026-12-05-lea-hugo/cadre/20261205-203512-01.jpg")).unwrap(), b"jpeg");
        assert_eq!(mirror(&source, &key).unwrap(), (0, 0), "nothing new: nothing copied");
        let _ = fs::remove_dir_all(&root);
    }
}
