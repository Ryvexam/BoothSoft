// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
use crate::{durable_file, image_io, model::{data_root, Session, Settings, Shot}};
use chrono::Local;
use image::ImageFormat;
use std::{fs, io, path::{Path, PathBuf}, sync::atomic::{AtomicU64, Ordering}};

static SESSION_COUNTER: AtomicU64 = AtomicU64::new(0);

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
        let mut sessions = Vec::new();
        // sessions/<event-folder>/<session-id>/ ; legacy sessions sit directly in sessions/.
        let mut budget = 20_000usize;
        for entry in fs::read_dir(root.join("sessions"))?.take(10_000).flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue; };
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else { continue; };
            if !meta.is_dir() || meta.file_type().is_symlink() { continue; }
            if path.join("session.json").is_file() {
                if let Some(session) = read_session(&path, &name, "") { sessions.push(session); }
            } else if valid_folder(&name) {
                let Ok(inner_dir) = fs::read_dir(&path) else { continue; };
                for inner in inner_dir.take(10_000).flatten() {
                    if budget == 0 { break; }
                    budget -= 1;
                    let Some(id) = inner.file_name().to_str().map(str::to_owned) else { continue; };
                    let Ok(meta) = fs::symlink_metadata(inner.path()) else { continue; };
                    if !meta.is_dir() || meta.file_type().is_symlink() { continue; }
                    if let Some(session) = read_session(&inner.path(), &id, &name) { sessions.push(session); }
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
        let sequence = SESSION_COUNTER.fetch_add(1, Ordering::Relaxed);
        let id = format!("{}-{}-{sequence:x}", now.format("%Y%m%d-%H%M%S-%3f"), std::process::id());
        let event = self.settings.current_event(now.naive_local());
        fs::create_dir_all(self.root.join("sessions").join(&event.folder))?;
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
        let filename = format!("photo-{:02}.jpg", session.shots.len() + 1);
        let original = self.session_dir(session).join(&filename);
        // The print (frame applied) sits next to the original, in the event folder.
        let framed = self.session_dir(session).join(framed_name(&filename));
        (original, framed)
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
        let composed = self.session_dir(session).join(framed_name(&shot.filename));
        let _ = fs::remove_file(composed);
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
        self.session_dir(session).join(&shot.filename)
    }

    pub fn export_shot(&self, session: &Session, shot: &Shot) -> io::Result<PathBuf> {
        let export_dir = self.root.join("print-exports");
        fs::create_dir_all(&export_dir)?;
        let dest = export_dir.join(format!("{}-{}", session.id, shot.filename));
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

    pub fn session_dir(&self, session: &Session) -> PathBuf {
        let base = self.root.join("sessions");
        if session.folder.is_empty() { base.join(&session.id) } else { base.join(&session.folder).join(&session.id) }
    }

    /// The framed (printed) version of a stored shot.
    pub fn framed_path(&self, session: &Session, shot: &Shot) -> PathBuf {
        self.session_dir(session).join(framed_name(&shot.filename))
    }

    fn persist_session(&self, session: &Session) -> io::Result<()> {
        let content = serde_json::to_vec_pretty(session).map_err(io::Error::other)?;
        durable_file::replace(&self.session_dir(session).join("session.json"), &content)
    }
}

/// `photo-01.jpg` → `photo-01-cadre.jpg`
fn framed_name(filename: &str) -> String {
    format!("{}-cadre.jpg", filename.trim_end_matches(".jpg"))
}

fn read_session(directory: &Path, id: &str, folder: &str) -> Option<Session> {
    if !valid_session_id(id) { return None; }
    let manifest = directory.join("session.json");
    let metadata = fs::symlink_metadata(&manifest).ok()?;
    if metadata.file_type().is_symlink() || metadata.len() > 64 * 1024 { return None; }
    let mut session = serde_json::from_slice::<Session>(&fs::read(manifest).ok()?).ok()?;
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
            let filename = shot.filename.as_str();
            filename.len() == "photo-01.jpg".len()
                && filename.starts_with("photo-")
                && filename.ends_with(".jpg")
                && filename.as_bytes()[6..8].iter().all(u8::is_ascii_digit)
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
        let relative = prefix.join(entry.file_name());
        if kind.is_dir() { event_files(&entry.path(), &relative, out)?; }
        else if kind.is_file() && !entry.file_name().to_string_lossy().ends_with(".part") { out.push((entry.path(), relative)); }
    }
    Ok(())
}

/// Writes every file of event `folder` (photos, prints, guest book, manifests)
/// into one ZIP at `target`. Photos and videos are stored as they are (already
/// compressed); text files are deflated. Written to `<target>.part`, then
/// renamed: a ZIP that exists is complete. Returns the number of files.
pub fn export_event_zip(sessions: &Path, folder: &str, target: &Path, progress: &dyn Fn(usize, usize)) -> io::Result<usize> {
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
            let name = name.to_string_lossy().replace('\\', "/");
            zip.start_file(name, options).map_err(io::Error::other)?;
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
        fs::create_dir_all(event.join("s1")).unwrap();
        fs::create_dir_all(event.join("livre-d-or")).unwrap();
        fs::write(event.join("s1/photo-01.jpg"), vec![7u8; 5000]).unwrap();
        fs::write(event.join("s1/session.json"), b"{\"id\":\"s1\"}").unwrap();
        fs::write(event.join("livre-d-or/message.avi"), vec![1u8; 300]).unwrap();
        fs::write(event.join("livre-d-or/message.avi.part"), b"half").unwrap();
        let target = root.join("mariage.zip");
        assert_eq!(export_event_zip(&root.join("sessions"), "mariage", &target, &|_, _| {}).unwrap(), 3);
        let mut archive = zip::ZipArchive::new(fs::File::open(&target).unwrap()).unwrap();
        let mut names: Vec<String> = archive.file_names().map(str::to_owned).collect();
        names.sort();
        assert_eq!(names, ["mariage/livre-d-or/message.avi", "mariage/s1/photo-01.jpg", "mariage/s1/session.json"]);
        assert_eq!(archive.by_name("mariage/s1/photo-01.jpg").unwrap().size(), 5000);
        assert!(export_event_zip(&root.join("sessions"), "../x", &target, &|_, _| {}).is_err());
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
