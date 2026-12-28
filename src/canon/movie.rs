// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Movies filmed by the camera itself, for the guest book (`docs/specs/GUEST_BOOK.md` § 18).
//!
//! The camera only films to its memory card. Once stopped it announces the file, which
//! is then fetched in small blocks between the other calls, so that the live view and
//! the photos go on, and deleted from the card once it is safe on the computer.
//! Only files announced after our own recordings are ever deleted.
use super::{sdk, sdk::Ref, Engine};
use crate::camera::MovieDone;
use std::{collections::VecDeque, ffi::{c_void, CStr}, fs, path::{Path, PathBuf}, ptr, sync::atomic::Ordering, time::{Duration, Instant}};

/// The camera closes and announces its file within a second or two; no file after this: no card.
const ANNOUNCED_WITHIN: Duration = Duration::from_secs(15);
/// Block fetched between two live images (≈ 20 ms), and when nothing else is asked.
const BLOCK_BUSY: u64 = 512 << 10;
const BLOCK_QUIET: u64 = 4 << 20;
/// Consecutive "camera busy" answers accepted while fetching.
const BUSY_TRIES: u32 = 100;

struct Movie {
    /// `message-….avi`: the live-view copy of the same message, which exists as long as the message does.
    message: PathBuf,
    done: MovieDone,
    stopped: Instant,
    file: Option<Transfer>,
}

struct Transfer { item: Ref, stream: Ref, part: PathBuf, target: PathBuf, size: u64, got: u64, busy: u32 }

#[derive(Default)]
pub(super) struct Movies {
    filming: Option<(PathBuf, MovieDone)>,
    waiting: VecDeque<Movie>,
}

impl Movies {
    /// A block can be fetched right now.
    pub(super) fn fetching(&self) -> bool { self.filming.is_none() && self.waiting.front().is_some_and(|m| m.file.is_some()) }
}

/// The message was discarded (or never started): its movie is not wanted.
/// The `.part` is looked at first: the recorder renames it to the final name.
fn discarded(message: &Path) -> bool { !crate::avi::part_path(message).exists() && !message.exists() }

impl Engine {
    pub(super) fn start_movie(&mut self, message: PathBuf, done: MovieDone) -> Result<(), String> {
        if self.movies.filming.is_some() { self.stop_movie(); }
        let Some(session) = self.session.as_ref() else { return Err("Canon camera not connected".into()) };
        if self.api.as_ref().is_none_or(|api| api.movies.is_none()) { return Err("this Canon kit cannot fetch movies".into()); }
        session.events.capture_error.store(0, Ordering::Relaxed);
        session.events.films.store(true, Ordering::Relaxed);
        // A movie still not announced is given up: the next announcement is for this one.
        while let Some(at) = self.movies.waiting.iter().position(|m| m.file.is_none()) {
            if let Some(late) = self.movies.waiting.remove(at) { (late.done)(Err("no movie announced by the camera".into())); }
        }
        self.release_created();
        // Movies go to the card only, whatever the kit is asked for.
        let started = self.set_u32_patiently(sdk::PROP_SAVE_TO, sdk::SAVE_TO_CAMERA)
            .and_then(|()| self.set_u32_patiently(sdk::PROP_RECORD, sdk::RECORD_START));
        if let Err(code) = started {
            self.photos_to_computer();
            return Err(format!("{} (memory card in the camera?)", sdk::error_text(self.check(code))));
        }
        crate::log::info("Canon: filming to the memory card");
        self.movies.filming = Some((message, done));
        Ok(())
    }

    pub(super) fn stop_movie(&mut self) {
        let Some((message, done)) = self.movies.filming.take() else { return };
        if let Err(code) = self.set_u32_patiently(sdk::PROP_RECORD, sdk::RECORD_STOP) {
            crate::log::info(format!("Canon: end of the movie refused ({})", sdk::error_text(code)));
        }
        self.photos_to_computer();
        self.movies.waiting.push_back(Movie { message, done, stopped: Instant::now(), file: None });
    }

    fn photos_to_computer(&self) {
        if let Err(code) = self.set_u32_patiently(sdk::PROP_SAVE_TO, sdk::SAVE_TO_HOST) {
            crate::log::info(format!("Canon: photos to the computer refused ({})", sdk::error_text(code)));
        }
        self.announce_capacity();
    }

    /// After every job and every quiet moment: one step of the oldest movie to fetch.
    pub(super) fn movie_tick(&mut self, quiet: bool) {
        if self.movies.filming.is_some() || self.movies.waiting.is_empty() { return; }
        if self.movies.waiting[0].file.is_none() { self.pump(); }
        // Taken out for the time of the step: `close` (camera gone) then sees the others only.
        let Some(mut movie) = self.movies.waiting.pop_front() else { return };
        match self.movie_step(&mut movie, quiet) {
            Ok(None) => self.movies.waiting.push_front(movie),
            Ok(Some(saved)) => if let Some(path) = saved { (movie.done)(Ok(path)); },
            Err(error) => {
                if let Some(file) = movie.file.take() { self.drop_transfer(file, true); }
                (movie.done)(Err(error));
            }
        }
    }

    /// `Ok(None)`: not finished. `Ok(Some(None))`: discarded with its message.
    fn movie_step(&mut self, movie: &mut Movie, quiet: bool) -> Result<Option<Option<PathBuf>>, String> {
        let gone = || "Canon camera disconnected before the movie was fetched (it stays on the card)".to_owned();
        if self.session.as_ref().is_none_or(|s| s.events.shutdown.load(Ordering::Relaxed)) { return Err(gone()); }
        let Some(file) = movie.file.as_mut() else {
            movie.file = self.announced_movie(&movie.message)?;
            if movie.file.is_none() && movie.stopped.elapsed() > ANNOUNCED_WITHIN {
                return Err("no movie announced by the camera (memory card missing, full or locked?)".into());
            }
            return Ok(None);
        };
        let api = super::api_of(self);
        if discarded(&movie.message) {
            // SAFETY: the item is ours until released below.
            if file.got < file.size { unsafe { (api.EdsDownloadCancel)(file.item); } }
            if let Some(file) = movie.file.take() { self.delete_from_card(&file); self.drop_transfer(file, false); }
            return Ok(Some(None));
        }
        if file.got < file.size {
            let block = (file.size - file.got).min(if quiet { BLOCK_QUIET } else { BLOCK_BUSY });
            // SAFETY: open item and file stream; repeated calls continue where the last one stopped.
            let code = unsafe { (api.EdsDownload)(file.item, block, file.stream) };
            match code {
                sdk::OK => { file.got += block; file.busy = 0; }
                sdk::ERR_DEVICE_BUSY | sdk::ERR_OBJECT_NOTREADY if file.busy < BUSY_TRIES => {
                    file.busy += 1;
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => return Err(format!("Canon movie: {}", sdk::error_text(code))),
            }
            if file.got < file.size { return Ok(None); }
        }
        // SAFETY: everything was fetched; releasing the stream closes the file.
        unsafe {
            (api.EdsDownloadComplete)(file.item);
            (api.EdsRelease)(file.stream);
        }
        file.stream = ptr::null_mut();
        let length = fs::metadata(&file.part).map_or(0, |m| m.len());
        if length != file.size { return Err(format!("Canon movie incomplete: {length} of {} bytes", file.size)); }
        fs::rename(&file.part, &file.target).map_err(|error| format!("Canon movie not saved: {error}"))?;
        let target = file.target.clone();
        crate::log::info(format!("Canon: movie saved, {} MB, {:.0} s after the end", length / 1_000_000, movie.stopped.elapsed().as_secs_f32()));
        if let Some(file) = movie.file.take() { self.delete_from_card(&file); self.drop_transfer(file, false); }
        Ok(Some(Some(target)))
    }

    /// The movie the camera has just closed, ready to be fetched.
    fn announced_movie(&self, message: &Path) -> Result<Option<Transfer>, String> {
        let api = super::api_of(self);
        loop {
            let next = self.session.as_ref().and_then(|s| s.events.created.lock().ok()?.pop_front());
            let Some(item) = next.map(|item| item as Ref) else { return Ok(None) };
            // SAFETY: the item was handed to our handler: valid until we release it.
            let info = unsafe {
                let mut info: sdk::DirectoryItemInfo = std::mem::zeroed();
                ((api.EdsGetDirectoryItemInfo)(item, &mut info) == sdk::OK).then_some(info)
            };
            let extension = info.as_ref().filter(|i| i.is_folder == 0 && i.size > 0).and_then(|info| {
                let name: Vec<u8> = info.file_name.iter().map(|&c| c as u8).take_while(|&c| c != 0).collect();
                let extension = Path::new(&String::from_utf8_lossy(&name).into_owned()).extension()?.to_str()?.to_ascii_lowercase();
                ["mov", "mp4"].contains(&extension.as_str()).then_some(extension)
            });
            let (Some(info), Some(extension)) = (info, extension) else {
                // A new folder, a thumbnail: not ours to touch.
                // SAFETY: see above.
                unsafe { (api.EdsRelease)(item); }
                continue;
            };
            let target = message.with_extension(extension);
            // Hidden: neither exported nor copied to the USB key before it is whole.
            let part = target.with_file_name(format!(".{}.part", target.file_name().unwrap_or_default().to_string_lossy()));
            let stream = match api.movies.as_ref().expect("checked when filming").create_file(&part) {
                Ok(stream) => stream,
                Err(code) => {
                    // SAFETY: see above.
                    unsafe { (api.EdsRelease)(item); }
                    return Err(format!("Canon movie: {}: {}", part.display(), sdk::error_text(code)));
                }
            };
            return Ok(Some(Transfer { item, stream, part, target, size: info.size, got: 0, busy: 0 }));
        }
    }

    fn delete_from_card(&self, file: &Transfer) {
        // SAFETY: open item, announced after our own recording.
        let code = unsafe { (super::api_of(self).movies.as_ref().expect("checked when filming").delete)(file.item) };
        if code != sdk::OK { crate::log::info(format!("Canon: movie left on the card ({})", sdk::error_text(code))); }
    }

    fn drop_transfer(&self, file: Transfer, cancel: bool) {
        let api = super::api_of(self);
        // SAFETY: handles owned by `file`, released once.
        unsafe {
            if cancel && file.got < file.size { (api.EdsDownloadCancel)(file.item); }
            if !file.stream.is_null() { (api.EdsRelease)(file.stream); }
            (api.EdsRelease)(file.item);
        }
        let _ = fs::remove_file(&file.part);
    }

    pub(super) fn release_created(&self) {
        let (Some(api), Some(session)) = (self.api.as_ref(), self.session.as_ref()) else { return };
        let queued: Vec<usize> = session.events.created.lock().map(|mut queue| queue.drain(..).collect()).unwrap_or_default();
        // SAFETY: objects handed to the object handler are ours to release.
        for item in queued { unsafe { (api.EdsRelease)(item as Ref); } }
    }

    /// Before the session closes: what is not fetched stays on the card.
    pub(super) fn close_movies(&mut self) {
        self.stop_movie();
        while let Some(mut movie) = self.movies.waiting.pop_front() {
            if let Some(file) = movie.file.take() { self.drop_transfer(file, true); }
            (movie.done)(Err("camera disconnected before the movie was fetched (it stays on the card)".into()));
        }
        self.release_created();
    }
}

type CreateFile = unsafe extern "system" fn(*const c_void, u32, u32, *mut Ref) -> u32;

/// The kit's functions needed for movies only: a kit without them still takes photos.
pub(super) struct MovieApi {
    create: CreateFile,
    delete: unsafe extern "system" fn(Ref) -> u32,
}

impl MovieApi {
    pub(super) unsafe fn load(library: &libloading::Library) -> Option<Self> {
        // Windows: the wide-character version, for accents in the path.
        let create: &CStr = if cfg!(windows) { c"EdsCreateFileStreamEx" } else { c"EdsCreateFileStream" };
        // SAFETY: signatures of the kit's own header.
        unsafe {
            Some(Self {
                create: *library.get::<CreateFile>(create.to_bytes_with_nul()).ok()?,
                delete: *library.get::<unsafe extern "system" fn(Ref) -> u32>(b"EdsDeleteDirectoryItem\0").ok()?,
            })
        }
    }

    fn create_file(&self, path: &Path) -> Result<Ref, u32> {
        /// `kEdsFileCreateDisposition_CreateAlways`, `kEdsAccess_Write`.
        const CREATE_ALWAYS: u32 = 1;
        const ACCESS_WRITE: u32 = 1;
        #[cfg(windows)]
        let name: Vec<u16> = { use std::os::windows::ffi::OsStrExt; path.as_os_str().encode_wide().chain([0]).collect() };
        #[cfg(not(windows))]
        let name: Vec<u8> = path.as_os_str().as_encoded_bytes().iter().copied().chain([0]).collect();
        let mut stream: Ref = ptr::null_mut();
        // SAFETY: NUL-terminated name in the function's own character type, alive during the call.
        let code = unsafe { (self.create)(name.as_ptr().cast(), CREATE_ALWAYS, ACCESS_WRITE, &mut stream) };
        if code == sdk::OK && !stream.is_null() { Ok(stream) } else { Err(code) }
    }
}
