// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
use crate::{durable_file, image_io, model::{data_root, Session, Settings, Shot}};
use chrono::Local;
use image::ImageFormat;
use std::{fs, io, path::{Path, PathBuf}};

/// Framed prints of an event, next to its originals: `sessions/<event>/cadre/`.
const FRAMED_DIR: &str = "cadre";
/// Video guest book of an event: `sessions/<event>/guestbook/`.
const GUESTBOOK_DIR: &str = "guestbook";
/// Its name before 0.35.0.
const OLD_GUESTBOOK_DIR: &str = "livre-d-or";
/// BoothSoft's own notes on an event (which photo belongs to which session), hidden from
/// whoever opens the folder, and left out of the ZIP and of the USB backup.
const MANIFEST_DIR: &str = ".boothsoft";

pub struct Storage {
    pub root: PathBuf,
    pub settings: Settings,
    pub sessions: Vec<Session>,
}

impl Storage {
    pub fn open() -> io::Result<Self> {
        let root = data_root();
        fs::create_dir_all(root.join("sessions"))?;
        // A damaged settings file must NOT silently reset the administrator PIN.
        let settings = match durable_file::read_limited(&root.join("settings.json"), 256 * 1024) {
            Ok(data) => serde_json::from_slice::<Settings>(&data)
                .map_err(io::Error::other)?.normalized(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Settings::default(),
            Err(error) => return Err(error),
        };
        // Events saved before 0.35.0 (one folder per session) take the current layout.
        tidy_events(&root.join("sessions"));
        let mut sessions = Vec::new();
        // sessions/<event-folder>/.boothsoft/<session-id>/session.json. Still read where they are:
        // sessions left in their own folder, in an event or directly in sessions/.
        let mut budget = 20_000usize;
        for entry in fs::read_dir(root.join("sessions"))?.take(10_000).flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue; };
            let path = entry.path();
            if !real_dir(&path) { continue; }
            if path.join("session.json").is_file() {
                if let Some(session) = read_session(&path, &name, "") { sessions.push(session); }
            } else if valid_folder(&name) {
                for id in session_folders(&path.join(MANIFEST_DIR)) {
                    if budget == 0 { break; }
                    budget -= 1;
                    if let Some(session) = read_gathered_session(&path, &id, &name) { sessions.push(session); }
                }
                for id in session_folders(&path) {
                    if budget == 0 { break; }
                    budget -= 1;
                    if let Some(session) = read_session(&path.join(&id), &id, &name) { sessions.push(session); }
                }
            }
        }
        sessions.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        Ok(Self { root, settings, sessions })
    }

    pub fn save_settings(&self) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(&self.settings).map_err(io::Error::other)?;
        durable_file::replace(&self.root.join("settings.json"), &json)
    }

    pub fn new_session(&mut self) -> io::Result<Session> {
        let now = Local::now();
        let event = self.settings.current_event(now.naive_local());
        let directory = self.root.join("sessions").join(&event.folder);
        create_manifest_dir(&directory)?;
        // The id starts the name of every photo: the date and time, readable in the folder.
        // Never one already used (two sessions in a second, a clock set back).
        let stamp = now.format("%Y%m%d-%H%M%S").to_string();
        let taken = |id: &str| self.sessions.iter().any(|s| s.id == id)
            || directory.join(MANIFEST_DIR).join(id).exists() || directory.join(shot_name(id, 1)).exists();
        let id = std::iter::once(stamp.clone()).chain((2..1000).map(|n| format!("{stamp}-{n}")))
            .find(|id| !taken(id)).ok_or_else(|| io::Error::new(io::ErrorKind::AlreadyExists, "No free session id"))?;
        let session = Session {
            event_name: event.name,
            folder: event.folder,
            id,
            started_at: now.to_rfc3339(),
            shots: Vec::new(),
        };
        let directory = self.session_dir(&session);
        // An existing directory means collision or a stale prior session.
        // Never overwrite the corresponding manifest.
        fs::create_dir(&directory)?;
        if let Err(error) = self.persist_session(&session) {
            let _ = fs::remove_dir(&directory);
            return Err(error);
        }
        self.sessions.insert(0, session.clone());
        Ok(session)
    }

    /// Paths for the next capture. The image worker writes the JPEGs; the UI
    /// registers the shot only after both files are successfully persisted.
    pub fn next_shot_targets(&self, session: &Session) -> (PathBuf, PathBuf) {
        // After the last one, not after the count: a photo deleted in between frees no name.
        let number = session.shots.last().and_then(|shot| shot_number(&shot.filename)).unwrap_or(0) + 1;
        let shot = Shot { filename: shot_name(&session.id, number), taken_at: String::new() };
        (self.shot_path(session, &shot), self.framed_path(session, &shot))
    }

    pub fn register_shot(&mut self, session: &mut Session, path: &Path) -> io::Result<()> {
        let expected = self.next_shot_targets(session).0;
        if path != expected || !path.is_file() {
            return Err(io::Error::other("Processed photo path mismatch"));
        }
        let filename = path.file_name().and_then(|file| file.to_str())
            .ok_or_else(|| io::Error::other("Invalid photo filename"))?.to_owned();
        session.shots.push(Shot { filename, taken_at: Local::now().to_rfc3339() });
        if let Err(error) = self.persist_session(session) {
            session.shots.pop();
            return Err(error);
        }
        if let Some(record) = self.sessions.iter_mut().find(|item| item.id == session.id) {
            *record = session.clone();
        }
        Ok(())
    }

    pub fn remove_last_shot(&mut self, session: &mut Session) -> io::Result<()> {
        let Some(shot) = session.shots.pop() else { return Ok(()); };
        // Persist the new manifest before removing files. If the save fails,
        // both the active state and the original photo remain intact.
        if let Err(error) = self.persist_session(session) {
            session.shots.push(shot);
            return Err(error);
        }
        if let Some(record) = self.sessions.iter_mut().find(|item| item.id == session.id) {
            *record = session.clone();
        }
        // Cleanup is best effort after commit. A leftover orphan is safer than
        // a manifest referencing a photo that was already deleted.
        let _ = fs::remove_file(self.shot_path(session, &shot));
        let _ = fs::remove_file(self.framed_path(session, &shot));
        Ok(())
    }

    /// Deletes one photo chosen in maintenance (original and print), so it is neither kept
    /// nor in the event's ZIP or online gallery later. The manifest is saved first, like
    /// `remove_last_shot`. Returns the deleted files' paths relative to `sessions/`, to
    /// remove the USB backup copies too.
    pub fn delete_shot(&mut self, session_id: &str, filename: &str) -> io::Result<Vec<PathBuf>> {
        let Some(mut session) = self.sessions.iter().find(|s| s.id == session_id).cloned() else {
            return Err(io::Error::new(io::ErrorKind::NotFound, "Unknown session"));
        };
        let Some(index) = session.shots.iter().position(|shot| shot.filename == filename) else {
            return Err(io::Error::new(io::ErrorKind::NotFound, "Unknown photo"));
        };
        let shot = session.shots.remove(index);
        self.persist_session(&session)?;
        let files = [self.shot_path(&session, &shot), self.framed_path(&session, &shot)];
        let base = self.root.join("sessions");
        let mut removed = Vec::new();
        for file in files {
            if fs::remove_file(&file).is_ok() {
                if let Ok(relative) = file.strip_prefix(&base) { removed.push(relative.to_path_buf()); }
            }
        }
        if let Some(record) = self.sessions.iter_mut().find(|item| item.id == session.id) { *record = session; }
        Ok(removed)
    }

    pub fn shot_path(&self, session: &Session, shot: &Shot) -> PathBuf {
        self.photo_dir(session, shot).join(&shot.filename)
    }

    pub fn export_shot(&self, session: &Session, shot: &Shot) -> io::Result<PathBuf> {
        let export_dir = self.root.join("print-exports");
        fs::create_dir_all(&export_dir)?;
        let dest = export_dir.join(flat_name(&session.id, &shot.filename));
        fs::copy(self.shot_path(session, shot), &dest)?;
        Ok(dest)
    }

    pub fn disk_location(&self) -> &Path {
        &self.root
    }

    /// Event folders under `sessions/`, sorted.
    /// An event was renamed or moved in the planning: its photos follow (`sessions/<old>` →
    /// `sessions/<new>`), unless the new folder already holds something. Returns whether the
    /// folder was moved.
    pub fn move_event_folder(&mut self, old: &str, new: &str) -> io::Result<bool> {
        let safe = |name: &str| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !safe(old) || !safe(new) || old == new { return Ok(false); }
        let (from, to) = (self.root.join("sessions").join(old), self.root.join("sessions").join(new));
        if !from.is_dir() || to.exists() { return Ok(false); }
        fs::rename(&from, &to)?;
        for session in self.sessions.iter_mut().filter(|s| s.folder == old) { session.folder = new.to_owned(); }
        Ok(true)
    }

    pub fn event_folders(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.root.join("sessions")) else { return Vec::new() };
        let mut names: Vec<String> = entries.filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            // A folder holding session.json is a session from before event folders, not an event.
            .filter(|e| !e.path().join("session.json").exists())
            .filter_map(|e| e.file_name().to_str().map(str::to_owned))
            .filter(|name| !name.starts_with('.'))
            .collect();
        names.sort();
        names
    }

    /// Deletes an event's folder (photos, prints, guest book) and forgets its sessions.
    /// Only plain folder names are accepted: never a path.
    pub fn delete_event(&mut self, folder: &str) -> io::Result<()> {
        if folder.is_empty() || folder.contains(['/', '\\']) || folder.contains("..") {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid event folder"));
        }
        fs::remove_dir_all(self.root.join("sessions").join(folder))?;
        self.sessions.retain(|session| session.folder != folder);
        Ok(())
    }

    /// Folder of the session's manifest: hidden in the event folder, or the session's own
    /// folder when it was left there (before 0.35.0).
    pub fn session_dir(&self, session: &Session) -> PathBuf {
        let base = self.root.join("sessions");
        if session.folder.is_empty() { return base.join(&session.id); }
        let event = base.join(&session.folder);
        let own = event.join(&session.id);
        if own.join("session.json").is_file() { own } else { event.join(MANIFEST_DIR).join(&session.id) }
    }

    /// Folder of an original photo: the event's, shared by all its sessions, or the
    /// session's own for a photo named as before 0.35.0.
    fn photo_dir(&self, session: &Session, shot: &Shot) -> PathBuf {
        let mut dir = self.root.join("sessions");
        if !session.folder.is_empty() { dir.push(&session.folder); }
        if old_shot(shot) { dir.push(&session.id); }
        dir
    }

    /// The framed (printed) version of a stored shot.
    pub fn framed_path(&self, session: &Session, shot: &Shot) -> PathBuf {
        let dir = self.photo_dir(session, shot);
        if old_shot(shot) { dir.join(framed_name(&shot.filename)) } else { dir.join(FRAMED_DIR).join(&shot.filename) }
    }

    fn persist_session(&self, session: &Session) -> io::Result<()> {
        let content = serde_json::to_vec_pretty(session).map_err(io::Error::other)?;
        durable_file::replace(&self.session_dir(session).join("session.json"), &content)
    }
}

/// Named inside its session's own folder (`photo-01.jpg`), before 0.35.0.
fn old_shot(shot: &Shot) -> bool { shot.filename.starts_with("photo-") }

/// `photo-01.jpg` → `photo-01-cadre.jpg`
fn framed_name(filename: &str) -> String {
    format!("{}-cadre.jpg", filename.trim_end_matches(".jpg"))
}

/// `20261114-203512` and 1 → `20261114-203512-01.jpg`
fn shot_name(session_id: &str, number: usize) -> String { format!("{session_id}-{number:02}.jpg") }

/// `…-01.jpg` → 1
fn shot_number(filename: &str) -> Option<usize> {
    filename.strip_suffix(".jpg")?.rsplit_once('-')?.1.parse().ok()
}

fn create_manifest_dir(event_dir: &Path) -> io::Result<()> {
    let dir = event_dir.join(MANIFEST_DIR);
    if dir.is_dir() { return Ok(()); }
    fs::create_dir_all(&dir)?;
    // The leading dot hides it everywhere but on Windows. Cosmetic: a failure changes nothing.
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN};
        let path: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        // SAFETY: NUL-terminated path, alive during the call.
        unsafe { SetFileAttributesW(path.as_ptr(), FILE_ATTRIBUTE_HIDDEN); }
    }
    Ok(())
}

/// A folder, not a link to one.
fn real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink())
}

/// Folders of `dir` that hold a session's manifest, sorted.
fn session_folders(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut ids: Vec<String> = entries.flatten()
        .filter(|e| real_dir(&e.path()) && e.path().join("session.json").is_file())
        .filter_map(|e| e.file_name().to_str().map(str::to_owned)).collect();
    ids.sort();
    ids
}

/// Gives every event under `sessions` the current layout: photos of all its sessions
/// together, prints in `cadre/`, messages in `guestbook/`. Files are only renamed, never
/// copied, never over another one, so it is quick and can be cut at any point: the next
/// start finishes it. Also run on the USB key, whose copies must keep the same names.
pub fn tidy_events(sessions: &Path) {
    let Ok(entries) = fs::read_dir(sessions) else { return };
    for entry in entries.flatten() {
        let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
        if !valid_folder(&name) || !real_dir(&path) || path.join("session.json").is_file() { continue; }
        let old = path.join(OLD_GUESTBOOK_DIR);
        if real_dir(&old) {
            if let Err(error) = move_all(&old, &path.join(GUESTBOOK_DIR)) {
                crate::log::info(format!("Event {name}: guest book folder not renamed: {error}"));
            }
        }
        let mut moved = 0;
        for id in session_folders(&path) {
            match tidy_session(&path, &name, &id) {
                Ok(()) => moved += 1,
                Err(error) => crate::log::info(format!("Event {name}: session {id} left in its folder: {error}")),
            }
        }
        if moved > 0 { crate::log::info(format!("Event {name}: photos of {moved} session(s) gathered in the event folder")); }
    }
}

fn tidy_session(event_dir: &Path, folder: &str, id: &str) -> io::Result<()> {
    let own = event_dir.join(id);
    let session = read_session(&own, id, folder).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "unreadable session.json"))?;
    // `20261114-203512-345-4242-0` becomes `20261114-203512`, unless another session of
    // that second already took it.
    let short = id.get(..15).filter(|s| {
        s.bytes().enumerate().all(|(i, b)| if i == 8 { b == b'-' } else { b.is_ascii_digit() })
    }).unwrap_or(id);
    let manifest = |id: &str| event_dir.join(MANIFEST_DIR).join(id).join("session.json");
    let id = if manifest(short).exists() { id } else { short };
    if manifest(id).exists() { return Err(io::ErrorKind::AlreadyExists.into()); }
    create_manifest_dir(event_dir)?;
    fs::create_dir_all(event_dir.join(MANIFEST_DIR).join(id))?;
    fs::create_dir_all(event_dir.join(FRAMED_DIR))?;
    for shot in &session.shots {
        let name = flat_name(id, &shot.filename);
        move_file(&own.join(&shot.filename), &event_dir.join(&name))?;
        move_file(&own.join(framed_name(&shot.filename)), &event_dir.join(FRAMED_DIR).join(&name))?;
    }
    // Last: as long as session.json is there, the session is not done. Moved as it is, its
    // photo names are translated when read (`read_gathered_session`).
    move_file(&own.join("session.json"), &manifest(id))?;
    // Only an empty folder goes away.
    let _ = fs::remove_dir(&own);
    Ok(())
}

/// `photo-01.jpg` of session `id` → its name in the event folder.
fn flat_name(id: &str, filename: &str) -> String {
    filename.strip_prefix("photo-").map_or_else(|| filename.to_owned(), |rest| format!("{id}-{rest}"))
}

/// Renames without ever replacing a file. A missing source was moved by an earlier run.
fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if !from.exists() { return Ok(()); }
    if to.exists() { return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} exists", to.display()))); }
    fs::rename(from, to)
}

fn move_all(from: &Path, to: &Path) -> io::Result<()> {
    if !to.exists() { return fs::rename(from, to); }
    for entry in fs::read_dir(from)?.flatten() { move_file(&entry.path(), &to.join(entry.file_name()))?; }
    fs::remove_dir(from)
}

/// A session of the event folder `event_dir`, from `.boothsoft/<id>/session.json`.
fn read_gathered_session(event_dir: &Path, id: &str, folder: &str) -> Option<Session> {
    let mut session = parse_manifest(&event_dir.join(MANIFEST_DIR).join(id).join("session.json"))?;
    // Moved from the old layout: longer id, photos named inside their own folder.
    if session.id != id && !session.id.starts_with(&format!("{id}-")) { return None; }
    session.id = id.to_owned();
    session.folder = folder.to_owned();
    for shot in &mut session.shots { shot.filename = flat_name(id, &shot.filename); }
    valid_session(&session).then_some(session)
}

fn parse_manifest(manifest: &Path) -> Option<Session> {
    let metadata = fs::symlink_metadata(manifest).ok()?;
    if metadata.file_type().is_symlink() || metadata.len() > 64 * 1024 { return None; }
    serde_json::from_slice::<Session>(&fs::read(manifest).ok()?).ok()
}

/// A session in a folder of its own (before 0.35.0).
fn read_session(directory: &Path, id: &str, folder: &str) -> Option<Session> {
    if !valid_session_id(id) { return None; }
    let mut session = parse_manifest(&directory.join("session.json"))?;
    // The folder comes from where the session was found, never from the manifest.
    session.folder = folder.to_owned();
    (session.id == id && valid_session(&session)).then_some(session)
}

/// Event folder names are generated by `model::slug`: ASCII, dashes, bounded.
fn valid_folder(value: &str) -> bool {
    !value.is_empty() && value.len() <= 80 && !value.starts_with('-')
        && value.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn valid_session_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 90
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn valid_session(session: &Session) -> bool {
    valid_session_id(&session.id)
        && (session.folder.is_empty() || valid_folder(&session.folder))
        && session.shots.len() <= 10
        && session.event_name.len() <= 256
        && session.shots.iter().all(|shot| {
            let prefix = if old_shot(shot) { "photo" } else { session.id.as_str() };
            shot.filename.strip_prefix(prefix).and_then(|rest| rest.strip_prefix('-')).and_then(|rest| rest.strip_suffix(".jpg"))
                .is_some_and(|number| number.len() == 2 && number.bytes().all(|b| b.is_ascii_digit()))
        })
}

/// Compose a contact sheet by decoding one input at a time. Avoid retaining
/// every full-resolution image in memory during an administrative export.
pub fn export_contact_sheet(paths: &[PathBuf], output: &Path) -> io::Result<()> {
    if paths.is_empty() { return Err(io::Error::other("No photographs to export")); }
    if paths.len() > 4 { return Err(io::Error::other("Maximum four photos per contact sheet")); }
    const WIDTH: u32 = 1200;
    const HEIGHT: u32 = 1800;
    const MARGIN: u32 = 64;
    const GAP: u32 = 22;
    let bg = image::Rgb([249, 245, 236]);
    let mut canvas = image::RgbImage::from_pixel(WIDTH, HEIGHT, bg);
    let slot_height = (HEIGHT - MARGIN * 2 - GAP * (paths.len() as u32 - 1)) / paths.len() as u32;
    for (index, path) in paths.iter().enumerate() {
        let shot = image_io::read_print_jpeg(path)?;
        let scaled = image::imageops::resize(
            &shot,
            WIDTH - MARGIN * 2,
            slot_height,
            image::imageops::FilterType::Lanczos3,
        );
        let x = (WIDTH - scaled.width()) / 2;
        let y = MARGIN + (index as u32) * (slot_height + GAP)
            + (slot_height - scaled.height()) / 2;
        image::imageops::overlay(&mut canvas, &scaled, x.into(), y.into());
    }
    canvas.save_with_format(output, ImageFormat::Jpeg).map_err(io::Error::other)
}

/// Files of an event folder, relative paths, sorted (for the ZIP export).
fn event_files(dir: &Path, prefix: &Path, out: &mut Vec<(PathBuf, PathBuf)>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        // BoothSoft's own notes are not for whoever receives the event.
        if entry.file_name().to_string_lossy().starts_with('.') { continue; }
        let relative = prefix.join(entry.file_name());
        if kind.is_dir() { event_files(&entry.path(), &relative, out)?; }
        else if kind.is_file() && !entry.file_name().to_string_lossy().ends_with(".part") { out.push((entry.path(), relative)); }
    }
    Ok(())
}

/// How files are named in an event's ZIP.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZipLayout {
    /// Like on the disk: prints in `cadre/`.
    Folders,
    /// Each print beside its original, `X.jpg` and `X-cadre.jpg`: how a website pairs them
    /// (`docs/specs/GALLERY_UPLOAD.md`).
    SideBySide,
}

fn zip_name(relative: &Path, layout: ZipLayout) -> String {
    let name = relative.to_string_lossy().replace('\\', "/");
    if layout == ZipLayout::Folders { return name; }
    match name.split('/').collect::<Vec<_>>()[..] {
        [event, FRAMED_DIR, file] if file.ends_with(".jpg") => format!("{event}/{}", framed_name(file)),
        _ => name,
    }
}

/// Writes every file of event `folder` (photos, prints, guest book)
/// into one ZIP at `target`. Photos and videos are stored as they are (already
/// compressed); text files are deflated. Written to `<target>.part`, then
/// renamed: a ZIP that exists is complete. Returns the number of files.
pub fn export_event_zip(sessions: &Path, folder: &str, target: &Path, layout: ZipLayout, progress: &dyn Fn(usize, usize)) -> io::Result<usize> {
    use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};
    if folder.is_empty() || folder.contains(['/', '\\']) || folder.contains("..") {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid event folder"));
    }
    let mut files = Vec::new();
    event_files(&sessions.join(folder), Path::new(folder), &mut files)?;
    files.sort_by(|a, b| a.1.cmp(&b.1));
    let mut part = target.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let result = (|| -> io::Result<()> {
        let mut zip = ZipWriter::new(io::BufWriter::with_capacity(1 << 20, fs::File::create(&part)?));
        for (index, (source, name)) in files.iter().enumerate() {
            progress(index, files.len());
            let size = fs::metadata(source)?.len();
            let compressed = matches!(source.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(),
                Some("json" | "txt" | "log"));
            let options = SimpleFileOptions::default()
                .compression_method(if compressed { CompressionMethod::Deflated } else { CompressionMethod::Stored })
                .large_file(size >= u64::from(u32::MAX));
            zip.start_file(zip_name(name, layout), options).map_err(io::Error::other)?;
            io::copy(&mut fs::File::open(source)?, &mut zip)?;
        }
        let file = zip.finish().map_err(io::Error::other)?.into_inner().map_err(|e| e.into_error())?;
        file.sync_all()
    })();
    if let Err(error) = result { let _ = fs::remove_file(&part); return Err(error); }
    fs::rename(&part, target)?;
    progress(files.len(), files.len());
    Ok(files.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_manifest_rejects_path_traversal() {
        let mut malicious = Session {
            id: "../../escape".into(),
            event_name: "event".into(),
            folder: String::new(),
            started_at: String::new(),
            shots: vec![Shot { filename: "photo-01.jpg".into(), taken_at: String::new() }],
        };
        assert!(!valid_session(&malicious));
        malicious.id = "20261109-130000-123".into();
        malicious.shots[0].filename = "../../settings.json".into();
        assert!(!valid_session(&malicious));
        malicious.shots[0].filename = "photo-01.jpg".into();
        assert!(valid_session(&malicious));
    }

    #[test]
    fn a_photo_deleted_in_maintenance_is_gone_for_good() {
        let root = std::env::temp_dir().join(format!("boothsoft-delete-shot-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("sessions/2026-12-24-noel/s1");
        fs::create_dir_all(&dir).unwrap();
        for file in ["photo-01.jpg", "photo-01-cadre.jpg", "photo-02.jpg", "photo-02-cadre.jpg"] { fs::write(dir.join(file), b"jpeg").unwrap(); }
        fs::write(dir.join("session.json"), b"{}").unwrap(); // left in its own folder
        let shot = |name: &str| Shot { filename: name.into(), taken_at: String::new() };
        let session = Session { id: "s1".into(), event_name: "Noël".into(), folder: "2026-12-24-noel".into(), started_at: String::new(), shots: vec![shot("photo-01.jpg"), shot("photo-02.jpg")] };
        let mut storage = Storage { root: root.clone(), settings: Settings::default(), sessions: vec![session] };
        let removed = storage.delete_shot("s1", "photo-01.jpg").unwrap();
        assert_eq!(removed, [PathBuf::from("2026-12-24-noel/s1/photo-01.jpg"), PathBuf::from("2026-12-24-noel/s1/photo-01-cadre.jpg")]);
        assert!(!dir.join("photo-01.jpg").exists() && !dir.join("photo-01-cadre.jpg").exists());
        assert!(dir.join("photo-02.jpg").exists());
        // The manifest on disk no longer lists it (and so neither does a restart).
        let saved: Session = serde_json::from_slice(&fs::read(dir.join("session.json")).unwrap()).unwrap();
        assert_eq!(saved.shots.len(), 1);
        assert_eq!(storage.sessions[0].shots[0].filename, "photo-02.jpg");
        assert!(storage.delete_shot("s1", "photo-01.jpg").is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_renamed_event_keeps_its_photos() {
        let root = std::env::temp_dir().join(format!("boothsoft-move-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sessions/2026-12-24-noel-en-famille/s1")).unwrap();
        fs::create_dir_all(root.join("sessions/2026-12-31-nouvel-an")).unwrap();
        let mut storage = Storage { root: root.clone(), settings: Settings::default(), sessions: vec![Session {
            id: "s1".into(), event_name: "Noël en famille".into(), folder: "2026-12-24-noel-en-famille".into(), started_at: String::new(), shots: Vec::new() }] };
        assert!(storage.move_event_folder("2026-12-24-noel-en-famille", "2026-12-24-noel-2026").unwrap());
        assert!(root.join("sessions/2026-12-24-noel-2026/s1").is_dir());
        assert_eq!(storage.sessions[0].folder, "2026-12-24-noel-2026");
        // Never over an existing folder, never outside sessions/.
        assert!(!storage.move_event_folder("2026-12-24-noel-2026", "2026-12-31-nouvel-an").unwrap());
        assert!(!storage.move_event_folder("2026-12-24-noel-2026", "../x").unwrap());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn contact_sheet_decodes_stored_photos_one_at_a_time() {
        let root = std::env::temp_dir().join(format!(
            "boothsoft-sheet-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                .expect("clock").as_nanos(),
        ));
        fs::create_dir_all(&root).expect("create fixture");
        let photos: Vec<PathBuf> = (0..2).map(|index| {
            let path = root.join(format!("photo-{index}.jpg"));
            image::RgbImage::from_pixel(100, 80, image::Rgb([30, 90, 130]))
                .save_with_format(&path, ImageFormat::Jpeg).expect("test photo");
            path
        }).collect();
        let output = root.join("sheet.jpg");
        export_contact_sheet(&photos, &output).expect("export sheet");
        assert_eq!(image::open(output).expect("read sheet").width(), 1200);
        fs::remove_dir_all(root).expect("remove fixture");
    }

    #[test]
    fn empty_contact_sheet_is_rejected() {
        let error = export_contact_sheet(&[], Path::new("never-created.jpg"));
        assert!(error.is_err());
    }
    #[test]
    fn new_sessions_do_not_overwrite_existing_manifests() {
        let root = std::env::temp_dir().join(format!("boothsoft-new-session-{}-{}",
            std::process::id(), std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(root.join("sessions")).unwrap();
        let mut storage = Storage { root: root.clone(), settings: Settings::default(), sessions: Vec::new() };
        let first = storage.new_session().unwrap();
        let second = storage.new_session().unwrap();
        assert_ne!(first.id, second.id);
        assert!(storage.session_dir(&first).join("session.json").is_file());
        let folder = crate::model::slug(&storage.settings.event_name);
        assert!(storage.session_dir(&first).starts_with(root.join("sessions").join(folder)));
        assert!(storage.session_dir(&second).join("session.json").is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn events_are_listed_and_deleted_safely() {
        let root = std::env::temp_dir().join(format!("boothsoft-delete-event-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sessions")).unwrap();
        let mut storage = Storage { root: root.clone(), settings: Settings::default(), sessions: Vec::new() };
        let session = storage.new_session().unwrap();
        let folder = session.folder.clone();
        fs::create_dir_all(root.join("sessions/old-event/x")).unwrap();
        // A session from before event folders is not listed as an event.
        fs::create_dir_all(root.join("sessions/20250101-legacy")).unwrap();
        fs::write(root.join("sessions/20250101-legacy/session.json"), b"{}").unwrap();
        let mut expected = vec![folder.clone(), "old-event".to_owned()];
        expected.sort();
        assert_eq!(storage.event_folders(), expected);
        assert!(storage.delete_event("../sessions").is_err());
        assert!(storage.delete_event("").is_err());
        storage.delete_event(&folder).unwrap();
        assert!(storage.sessions.is_empty());
        assert_eq!(storage.event_folders(), vec!["old-event".to_owned()]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_event_exports_as_one_zip() {
        let root = std::env::temp_dir().join(format!("boothsoft-zip-event-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let event = root.join("sessions/mariage");
        for dir in ["cadre", "guestbook", MANIFEST_DIR] { fs::create_dir_all(event.join(dir)).unwrap(); }
        fs::write(event.join("s1-01.jpg"), vec![7u8; 5000]).unwrap();
        fs::write(event.join("cadre/s1-01.jpg"), vec![8u8; 6000]).unwrap();
        fs::create_dir_all(event.join(".boothsoft/s1")).unwrap();
        fs::write(event.join(".boothsoft/s1/session.json"), b"{\"id\":\"s1\"}").unwrap();
        fs::write(event.join("guestbook/message.avi"), vec![1u8; 300]).unwrap();
        fs::write(event.join("guestbook/message.avi.part"), b"half").unwrap();
        let target = root.join("mariage.zip");
        let names = |layout| {
            assert_eq!(export_event_zip(&root.join("sessions"), "mariage", &target, layout, &|_, _| {}).unwrap(), 3);
            let mut archive = zip::ZipArchive::new(fs::File::open(&target).unwrap()).unwrap();
            assert_eq!(archive.by_name("mariage/s1-01.jpg").unwrap().size(), 5000);
            let mut names: Vec<String> = archive.file_names().map(str::to_owned).collect();
            names.sort();
            names
        };
        assert_eq!(names(ZipLayout::Folders), ["mariage/cadre/s1-01.jpg", "mariage/guestbook/message.avi", "mariage/s1-01.jpg"]);
        // The website pairs a print with its original by name, in the same folder.
        assert_eq!(names(ZipLayout::SideBySide), ["mariage/guestbook/message.avi", "mariage/s1-01-cadre.jpg", "mariage/s1-01.jpg"]);
        assert!(export_event_zip(&root.join("sessions"), "../x", &target, ZipLayout::Folders, &|_, _| {}).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn photos_of_all_sessions_share_the_event_folder() {
        let root = std::env::temp_dir().join(format!("boothsoft-flat-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sessions")).unwrap();
        let mut storage = Storage { root: root.clone(), settings: Settings::default(), sessions: Vec::new() };
        let mut session = storage.new_session().unwrap();
        let event = root.join("sessions").join(&session.folder);
        let (original, framed) = storage.next_shot_targets(&session);
        assert_eq!(original, event.join(format!("{}-01.jpg", session.id)));
        assert_eq!(framed, event.join("cadre").join(format!("{}-01.jpg", session.id)));
        fs::write(&original, b"1").unwrap();
        storage.register_shot(&mut session, &original).unwrap();
        let second = storage.next_shot_targets(&session).0;
        fs::write(&second, b"2").unwrap();
        storage.register_shot(&mut session, &second).unwrap();
        fs::create_dir_all(framed.parent().unwrap()).unwrap();
        fs::write(&framed, b"1").unwrap();
        // The first one deleted, print included: the next photo does not take the second one's name.
        let name = format!("{}-01.jpg", session.id);
        let removed = storage.delete_shot(&session.id, &name).unwrap();
        assert_eq!(removed, [Path::new(&session.folder).join(&name), Path::new(&session.folder).join("cadre").join(&name)]);
        assert!(!original.exists() && !framed.exists() && second.is_file());
        assert!(storage.next_shot_targets(&storage.sessions[0]).0.ends_with(format!("{}-03.jpg", session.id)));
        let read = read_gathered_session(&event, &session.id, &session.folder).unwrap();
        assert_eq!(read.shots.len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn gathered_photo_names_are_checked() {
        let mut session = Session { id: "20261109-130000".into(), event_name: String::new(), folder: "lea-hugo".into(), started_at: String::new(),
            shots: vec![Shot { filename: "20261109-130000-01.jpg".into(), taken_at: String::new() }] };
        assert!(valid_session(&session));
        for bad in ["20261109-130000-../x.jpg", "20261109-130001-01.jpg", "20261109-130000-1.jpg", "20261109-130000-01.png"] {
            session.shots[0].filename = bad.into();
            assert!(!valid_session(&session), "{bad}");
        }
    }

    #[test]
    fn events_from_before_are_gathered_without_losing_a_file() {
        let root = std::env::temp_dir().join(format!("boothsoft-tidy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let sessions = root.join("sessions");
        let event = sessions.join("2026-11-14-lea-hugo");
        // Two sessions of the same second, a third cut halfway by a power cut.
        let ids = ["20261114-203512-100-42-0", "20261114-203512-900-42-1", "20261114-210000-000-42-2"];
        for id in ids {
            let dir = event.join(id);
            fs::create_dir_all(&dir).unwrap();
            for file in ["photo-01.jpg", "photo-01-cadre.jpg"] { fs::write(dir.join(file), format!("{id}/{file}")).unwrap(); }
            fs::write(dir.join("session.json"), format!(r#"{{"id":"{id}","started_at":"x","shots":[{{"filename":"photo-01.jpg","taken_at":"x"}}]}}"#)).unwrap();
        }
        fs::rename(event.join(ids[2]).join("photo-01.jpg"), event.join("20261114-210000-01.jpg")).unwrap();
        fs::write(event.join(ids[0]).join("forgotten.jpg"), b"kept").unwrap();
        fs::create_dir_all(event.join("livre-d-or")).unwrap();
        fs::write(event.join("livre-d-or/message-1.avi"), b"video").unwrap();
        // A session from before event folders stays where it is.
        fs::create_dir_all(sessions.join("20250101-120000")).unwrap();
        fs::write(sessions.join("20250101-120000/session.json"), b"{}").unwrap();

        for _ in 0..2 { // The second start changes nothing.
            tidy_events(&sessions);
            assert_eq!(session_folders(&event.join(MANIFEST_DIR)), ["20261114-203512", ids[1], "20261114-210000"]);
            for (new, old) in [("20261114-203512", ids[0]), (ids[1], ids[1]), ("20261114-210000", ids[2])] {
                let session = read_gathered_session(&event, new, "2026-11-14-lea-hugo").unwrap();
                assert_eq!(session.shots[0].filename, format!("{new}-01.jpg"));
                assert_eq!(fs::read_to_string(event.join(format!("{new}-01.jpg"))).unwrap(), format!("{old}/photo-01.jpg"));
                assert_eq!(fs::read_to_string(event.join(format!("cadre/{new}-01.jpg"))).unwrap(), format!("{old}/photo-01-cadre.jpg"));
            }
            assert!(event.join("guestbook/message-1.avi").is_file() && !event.join("livre-d-or").exists());
            assert!(event.join(ids[0]).join("forgotten.jpg").is_file(), "an unknown file is never removed");
            assert!(!event.join(ids[1]).exists());
            assert!(sessions.join("20250101-120000/session.json").is_file());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_retake_persistence_keeps_original_shot() {
        let root = std::env::temp_dir().join(format!("boothsoft-retake-{}-{}",
            std::process::id(), std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(root.join("sessions")).unwrap();
        let mut storage = Storage { root: root.clone(), settings: Settings::default(), sessions: Vec::new() };
        let mut session = storage.new_session().unwrap();
        let shot_path = storage.next_shot_targets(&session).0;
        fs::write(&shot_path, b"photo").unwrap();
        storage.register_shot(&mut session, &shot_path).unwrap();
        // Force an atomic manifest rename failure on every supported OS.
        let manifest = storage.session_dir(&session).join("session.json");
        fs::remove_file(&manifest).unwrap();
        fs::create_dir(&manifest).unwrap();
        assert!(storage.remove_last_shot(&mut session).is_err());
        assert_eq!(session.shots.len(), 1);
        assert!(shot_path.is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn settings_clamp_values() {
        let settings = Settings { shots_per_session: 99, ..Settings::default() }.normalized();
        assert_eq!(settings.shots_per_session, 4);
    }
}
