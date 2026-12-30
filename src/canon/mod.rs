// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Canon EOS cameras (tested with the EOS 2000D), through the Canon EOS Digital SDK
//! (EDSDK) **loaded at run time** (`docs/CANON.md`). The kit's libraries are Canon's
//! and are never shipped with BoothSoft: without them this provider finds no camera
//! and the booth works with webcams.
//!
//! The kit wants every call from one thread, events included: that thread is
//! `bs-canon`, owned by this crate. The camera thread of BoothSoft (`bs-camera`)
//! and the device search talk to it through short jobs; JPEG decoding stays on
//! `bs-camera`, exactly as for a webcam.
//!
//! Settings (environment, read when the camera is opened):
//! * `BOOTHSOFT_EDSDK`        path of the kit's library (default: next to the executable)
//! * `BOOTHSOFT_CANON_SIZE`   `S1` (default, 2976x1984), `M`, `L`, or `keep` (camera's own setting)
//! * `BOOTHSOFT_CANON_AF`     `1` = autofocus at each photo (default: no autofocus, focus set once)

mod movie;
mod sdk;

use crate::camera::{CameraDevice, CameraProvider, Captured, Control, ControlState, Controls, FrameSource, MovieDone, Power, SourceStatus, Tuning};
use sdk::{Api, Ref};
use std::{
    collections::{BTreeSet, VecDeque},
    ffi::{c_void, CStr},
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

pub const PROVIDER_ID: &str = "canon-eos";

/// The provider to hand to `crate::app::run`.
pub fn provider() -> Box<dyn CameraProvider> { Box::new(Canon) }

struct Canon;

impl CameraProvider for Canon {
    fn id(&self) -> &'static str { PROVIDER_ID }

    fn detect(&self) -> Vec<CameraDevice> {
        let cameras = call(|engine| engine.list()).and_then(|listed| listed).unwrap_or_else(|error| {
            log_once(&format!("Canon: {error}"));
            Vec::new()
        });
        cameras.into_iter().enumerate()
            .map(|(index, name)| CameraDevice { index: index as u32, name, provider: PROVIDER_ID.into() })
            .collect()
    }

    fn open(&self, device: &CameraDevice) -> Result<Box<dyn FrameSource>, String> {
        let index = device.index;
        let status = call(move |engine| engine.open(index))??;
        crate::log::info(format!("Canon: {} connected ({:?}, photo {:?})", status.model, status.power, status.photo_size));
        Ok(Box::new(Source { jpeg: Vec::new(), status, opened: Instant::now() }))
    }
}

/// What `bs-camera` holds: a handle on the session kept by `bs-canon`.
struct Source {
    /// Last live-view image as sent by the camera (also the guest-book frame).
    jpeg: Vec<u8>,
    status: SourceStatus,
    opened: Instant,
}

/// Live view not ready (just switched on, or the mirror is busy with a photo): wait this long.
const NOT_READY_PATIENCE: Duration = Duration::from_millis(2_500);

impl FrameSource for Source {
    fn read(&mut self, buffer: &mut Vec<u8>, rgba: bool) -> Result<(u32, u32), String> {
        let started = Instant::now();
        loop {
            let mut jpeg = std::mem::take(&mut self.jpeg);
            let (result, jpeg) = call(move |engine| { let result = engine.live_frame(&mut jpeg); (result, jpeg) })?;
            self.jpeg = jpeg;
            match result {
                Ok(()) => {
                    let quality = if rgba { crate::mjpeg::Quality::Preview } else { crate::mjpeg::Quality::Photo };
                    return crate::mjpeg::decode(&self.jpeg, buffer, rgba, quality);
                }
                Err(code) if matches!(code, sdk::ERR_OBJECT_NOTREADY | sdk::ERR_DEVICE_BUSY) && started.elapsed() < NOT_READY_PATIENCE => {
                    // Between two images: look again soon. Mirror busy: no hurry.
                    std::thread::sleep(Duration::from_millis(if started.elapsed() < Duration::from_millis(40) { 5 } else { 25 }));
                }
                Err(code) => return Err(format!("Canon live view: {}", sdk::error_text(code))),
            }
        }
    }

    // The camera's own JPEG is always at hand: nothing to switch on.
    fn last_jpeg(&self) -> Option<&[u8]> { Some(&self.jpeg).filter(|jpeg| !jpeg.is_empty()).map(Vec::as_slice) }

    fn capture(&mut self) -> Result<Captured, String> {
        let started = Instant::now();
        let jpeg = call(|engine| engine.capture())??;
        crate::log::info(format!("Canon: photo received, {} kB in {} ms", jpeg.len() / 1000, started.elapsed().as_millis()));
        Ok(Captured::Jpeg(jpeg))
    }

    /// Idle = live view off: the mirror comes down and the sensor rests (no heat,
    /// no wear) while the booth sleeps. It then wakes by touch only.
    fn set_idle(&mut self, idle: bool) -> bool {
        match call(move |engine| engine.set_live_view(!idle)) {
            Ok(Ok(())) => {
                crate::log::info(if idle { "Canon: live view off (resting)" } else { "Canon: live view on" });
                idle
            }
            Ok(Err(code)) => {
                crate::log::info(format!("Canon: live view switch failed: {}", sdk::error_text(code)));
                false
            }
            Err(_) => false,
        }
    }

    // The 2000D's shortest auto power-off is 30 s: postpone it well before.
    fn keep_alive_interval(&self) -> Option<Duration> { Some(Duration::from_secs(20)) }

    fn set_brightness(&mut self, thirds: i8) -> Result<(), String> {
        call(move |engine| engine.set_brightness(thirds))?
    }

    fn focus(&mut self) {
        let _ = call(|engine| engine.focus());
    }

    fn start_movie(&mut self, message: &std::path::Path, done: MovieDone) -> Result<(), String> {
        let message = message.to_owned();
        call(move |engine| engine.start_movie(message, done))?
    }

    fn stop_movie(&mut self) { let _ = call(|engine| engine.stop_movie()); }

    fn controls(&mut self) -> Controls { call(|engine| engine.controls()).unwrap_or_default() }

    fn set_tuning(&mut self, tuning: &Tuning) -> Result<(), String> {
        let tuning = tuning.clone();
        call(move |engine| engine.set_tuning(tuning))?
    }

    fn set_zoom(&mut self, on: bool) { let _ = call(move |engine| engine.set_zoom(on)); }

    fn drive_lens(&mut self, step: i8) -> Result<(), String> { call(move |engine| engine.drive_lens(step))? }

    fn keep_alive(&mut self) {
        if let Ok(Some(status)) = call(|engine| engine.keep_alive()) {
            if status.power != self.status.power {
                crate::log::info(format!("Canon: power {:?} (connected for {} min)", status.power, self.opened.elapsed().as_secs() / 60));
            }
            self.status = status;
        }
    }

    fn status(&self) -> SourceStatus { self.status.clone() }
}

impl Drop for Source {
    fn drop(&mut self) { let _ = call(|engine| engine.close()); }
}

// ───────────────────────────── the kit's thread ─────────────────────────────

type Job = Box<dyn FnOnce(&mut Engine) + Send>;

fn worker() -> &'static Mutex<Sender<Job>> {
    static WORKER: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new().name("bs-canon".into()).spawn(move || kit_thread(rx)).expect("spawn Canon thread");
        Mutex::new(tx)
    })
}

/// Run `job` on the kit's thread and wait for its answer.
fn call<T: Send + 'static>(job: impl FnOnce(&mut Engine) -> T + Send + 'static) -> Result<T, String> {
    let (tx, rx) = mpsc::sync_channel(1);
    let sender = worker().lock().map_err(|_| "Canon thread unavailable".to_owned())?.clone();
    sender.send(Box::new(move |engine| { let _ = tx.send(job(engine)); })).map_err(|_| "Canon thread stopped".to_owned())?;
    rx.recv().map_err(|_| "Canon thread stopped".to_owned())
}

fn log_once(message: &str) {
    static LAST: Mutex<String> = Mutex::new(String::new());
    if let Ok(mut last) = LAST.lock() {
        if *last != message { crate::log::info(message); message.clone_into(&mut last); }
    }
}

/// With a session open, camera events (photo ready, shutdown warning) are fetched this often.
const EVENT_PERIOD: Duration = Duration::from_millis(250);

fn kit_thread(jobs: Receiver<Job>) {
    #[cfg(windows)]
    // SAFETY: the kit requires a single-threaded COM apartment on the thread that calls it.
    unsafe { windows_sys::Win32::System::Com::CoInitializeEx(ptr::null(), windows_sys::Win32::System::Com::COINIT_APARTMENTTHREADED as u32); }
    let mut engine = Engine { api: None, session: None, movies: movie::Movies::default() };
    loop {
        // No camera open: sleep until someone asks (no wake-up at all).
        let period = if engine.movies.fetching() { Duration::ZERO } else { EVENT_PERIOD };
        let job = if engine.session.is_some() { jobs.recv_timeout(period) } else { jobs.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        let quiet = job.is_err();
        match job {
            Ok(job) => job(&mut engine),
            Err(RecvTimeoutError::Timeout) => engine.idle_tick(),
            Err(RecvTimeoutError::Disconnected) => break,
        }
        engine.movie_tick(quiet);
    }
    engine.close();
    // SAFETY: last call into the kit, on its own thread, with no session left.
    if let Some(api) = engine.api.as_ref() { unsafe { (api.EdsTerminateSDK)(); } }
}

/// Events raised by the kit's callbacks (they run on `bs-canon`, inside `pump`).
#[derive(Default)]
struct Events {
    /// Files the camera asks us to fetch (`EdsDirectoryItemRef`, as integers).
    transfers: Mutex<VecDeque<usize>>,
    /// Files that appeared on the card since the first movie (`films`), see `movie.rs`.
    created: Mutex<VecDeque<usize>>,
    films: AtomicBool,
    shutdown: AtomicBool,
    will_shutdown: AtomicBool,
    capture_error: AtomicU32,
}

unsafe extern "system" fn on_object(event: u32, object: Ref, context: *mut c_void) -> u32 {
    // SAFETY: `context` is the `Events` of the open session, alive until the handlers are removed.
    let events = unsafe { &*(context as *const Events) };
    if object.is_null() { return sdk::OK; }
    if event == sdk::OBJECT_EVENT_DIR_ITEM_CREATED && events.films.load(Ordering::Relaxed) {
        if let Ok(mut created) = events.created.lock() { created.push_back(object as usize); }
        return sdk::OK;
    }
    // Every object passed to this handler must be released by us: queue them all,
    // the engine fetches the transfer requests and releases the rest.
    if let Ok(mut queue) = events.transfers.lock() {
        queue.push_back(if event == sdk::OBJECT_EVENT_DIR_ITEM_REQUEST_TRANSFER { object as usize } else { (object as usize) | 1 });
    }
    sdk::OK
}

unsafe extern "system" fn on_state(event: u32, data: u32, context: *mut c_void) -> u32 {
    // SAFETY: see `on_object`.
    let events = unsafe { &*(context as *const Events) };
    match event {
        sdk::STATE_EVENT_SHUTDOWN => events.shutdown.store(true, Ordering::Relaxed),
        sdk::STATE_EVENT_WILL_SOON_SHUTDOWN => events.will_shutdown.store(true, Ordering::Relaxed),
        sdk::STATE_EVENT_CAPTURE_ERROR | sdk::STATE_EVENT_INTERNAL_ERROR => events.capture_error.store(data.max(1), Ordering::Relaxed),
        _ => {}
    }
    sdk::OK
}

struct Session {
    camera: Ref,
    events: Box<Events>,
    live_view: bool,
    model: String,
    autofocus: bool,
    photo_size: Option<(u32, u32)>,
    /// Live-view autofocus running until then (started during the countdown).
    af_until: Option<Instant>,
    /// Face-detection focusing was asked of the camera (first autofocus of the session).
    af_face_set: bool,
    /// Settings chosen in maintenance, and those written since the session opened
    /// (they go back to their default when the operator gives them up).
    tuning: Tuning,
    written: BTreeSet<Control>,
    zoomed: bool,
    /// Focusing method to put back after the magnified live view.
    af_mode_before_zoom: Option<u32>,
}

/// Property behind each control, and the value that means "back to normal".
fn property(control: Control) -> (u32, Option<u32>) {
    match control {
        Control::Iso => (sdk::PROP_ISO, Some(sdk::ISO_AUTO)),
        // Manual mode: `set_brightness` chooses them again.
        Control::Shutter => (sdk::PROP_TV, None),
        Control::Aperture => (sdk::PROP_AV, None),
        Control::WhiteBalance => (sdk::PROP_WHITE_BALANCE, Some(0)),
        Control::PictureStyle => (sdk::PROP_PICTURE_STYLE, Some(0x87)),
        Control::Metering => (sdk::PROP_METERING_MODE, Some(3)),
    }
}

/// The dial position allows this control.
fn adjustable(control: Control, mode: u32) -> bool {
    match control {
        Control::Shutter => matches!(mode, sdk::AE_MANUAL | sdk::AE_TV),
        Control::Aperture => matches!(mode, sdk::AE_MANUAL | sdk::AE_AV),
        _ => matches!(mode, sdk::AE_PROGRAM | sdk::AE_TV | sdk::AE_AV | sdk::AE_MANUAL),
    }
}

/// Label of a value, `None` for one BoothSoft does not offer (bulb, custom slots).
fn value_label(control: Control, code: u32) -> Option<String> {
    use crate::tr;
    let word = match (control, code) {
        (Control::Iso, sdk::ISO_AUTO) => "Auto",
        (Control::Iso, _) => return sdk::iso_label(code),
        (Control::Shutter, _) => return sdk::tv_label(code),
        (Control::Aperture, _) => return sdk::av_label(code),
        (Control::WhiteBalance, 0) => "Auto",
        (Control::WhiteBalance, 1) => tr!(fr: "Lumière du jour", en: "Daylight"),
        (Control::WhiteBalance, 8) => tr!(fr: "Ombre", en: "Shade"),
        (Control::WhiteBalance, 2) => tr!(fr: "Nuageux", en: "Cloudy"),
        (Control::WhiteBalance, 3) => tr!(fr: "Ampoules (tungstène)", en: "Bulbs (tungsten)"),
        (Control::WhiteBalance, 4) => tr!(fr: "Néons (fluorescent)", en: "Fluorescent"),
        (Control::WhiteBalance, 5) => "Flash",
        (Control::PictureStyle, 0x87) => "Auto",
        (Control::PictureStyle, 0x81) => "Standard",
        (Control::PictureStyle, 0x82) => "Portrait",
        (Control::PictureStyle, 0x83) => tr!(fr: "Paysage", en: "Landscape"),
        (Control::PictureStyle, 0x84) => tr!(fr: "Neutre", en: "Neutral"),
        (Control::PictureStyle, 0x85) => tr!(fr: "Fidèle", en: "Faithful"),
        (Control::PictureStyle, 0x86) => tr!(fr: "Noir et blanc", en: "Monochrome"),
        (Control::PictureStyle, 0x88) => tr!(fr: "Détails fins", en: "Fine detail"),
        (Control::Metering, 3) => tr!(fr: "Toute l'image", en: "Whole picture"),
        (Control::Metering, 4) => tr!(fr: "Partielle (centre)", en: "Partial (centre)"),
        (Control::Metering, 5) => tr!(fr: "Moyenne au centre", en: "Centre-weighted"),
        (Control::Metering, 1) => tr!(fr: "Point central", en: "Spot"),
        _ => return None,
    };
    Some(word.into())
}

fn control_name(control: Control) -> &'static str {
    use crate::tr;
    match control {
        Control::Iso => "ISO",
        Control::Shutter => tr!(fr: "vitesse", en: "shutter speed"),
        Control::Aperture => tr!(fr: "ouverture", en: "aperture"),
        Control::WhiteBalance => tr!(fr: "balance des blancs", en: "white balance"),
        Control::PictureStyle => tr!(fr: "style d'image", en: "picture style"),
        Control::Metering => tr!(fr: "mesure de la lumière", en: "metering"),
    }
}

struct Engine {
    api: Option<Api>,
    session: Option<Session>,
    movies: movie::Movies,
}

impl Engine {
    fn api(&mut self) -> Result<&Api, String> {
        if self.api.is_none() {
            let candidates = sdk::library_candidates();
            let mut last_error = String::new();
            let loaded = candidates.iter().filter(|path| path.is_file()).find_map(|path| match Api::load(path) {
                Ok(api) => Some((api, path.clone())),
                Err(error) => { last_error = error; None }
            });
            let Some((api, path)) = loaded else {
                return Err(if last_error.is_empty() {
                    format!("kit not found (expected {})", candidates.first().map(|p| p.display().to_string()).unwrap_or_default())
                } else { format!("kit not loaded: {last_error}") });
            };
            // SAFETY: first call into the kit, on its own thread.
            let code = unsafe { (api.EdsInitializeSDK)() };
            if code != sdk::OK { return Err(format!("kit initialisation: {}", sdk::error_text(code))); }
            crate::log::info(format!("Canon: kit loaded from {}", path.display()));
            self.api = Some(api);
        }
        Ok(self.api.as_ref().expect("loaded above"))
    }

    /// Lets the kit deliver its events (camera plugged, photo ready, shutdown).
    fn pump(&self) {
        let Some(api) = self.api.as_ref() else { return };
        #[cfg(windows)]
        // SAFETY: plain message pump for the hidden window the kit creates on this thread.
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};
            let mut message: MSG = std::mem::zeroed();
            let mut budget = 64;
            while budget > 0 && PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
                budget -= 1;
            }
        }
        // SAFETY: on the kit's thread.
        if let Some(get_event) = api.EdsGetEvent { unsafe { get_event(); } }
    }

    /// Names of the cameras plugged in, in the kit's order.
    fn list(&mut self) -> Result<Vec<String>, String> {
        self.api()?;
        self.pump();
        let api = self.api.as_ref().expect("checked");
        let mut names = Vec::new();
        // SAFETY: handles come from the kit and are released below.
        unsafe {
            let mut list: Ref = ptr::null_mut();
            let code = (api.EdsGetCameraList)(&mut list);
            if code != sdk::OK { return Err(format!("camera list: {}", sdk::error_text(code))); }
            let mut count = 0u32;
            (api.EdsGetChildCount)(list, &mut count);
            for index in 0..count.min(8) {
                let mut camera: Ref = ptr::null_mut();
                if (api.EdsGetChildAtIndex)(list, index as i32, &mut camera) != sdk::OK || camera.is_null() { continue; }
                let mut info: sdk::DeviceInfo = std::mem::zeroed();
                let name = if (api.EdsGetDeviceInfo)(camera, &mut info) == sdk::OK {
                    info.description[255] = 0;
                    CStr::from_ptr(info.description.as_ptr()).to_string_lossy().trim().chars().take(100).collect()
                } else { String::new() };
                names.push(if name.is_empty() { format!("Canon EOS #{}", index + 1) } else { name });
                (api.EdsRelease)(camera);
            }
            (api.EdsRelease)(list);
        }
        Ok(names)
    }

    fn open(&mut self, index: u32) -> Result<SourceStatus, String> {
        self.close();
        self.api()?;
        self.pump();
        let api = self.api.as_ref().expect("checked");
        // SAFETY: handles come from the kit; the camera handle is kept until `close`.
        let camera = unsafe {
            let mut list: Ref = ptr::null_mut();
            let code = (api.EdsGetCameraList)(&mut list);
            if code != sdk::OK { return Err(format!("Canon camera list: {}", sdk::error_text(code))); }
            let mut camera: Ref = ptr::null_mut();
            let code = (api.EdsGetChildAtIndex)(list, index as i32, &mut camera);
            (api.EdsRelease)(list);
            if code != sdk::OK || camera.is_null() { return Err("Canon camera not connected".into()); }
            let code = (api.EdsOpenSession)(camera);
            if code != sdk::OK && code != sdk::ERR_SESSION_ALREADY_OPEN {
                (api.EdsRelease)(camera);
                return Err(format!("Canon session: {}", sdk::error_text(code)));
            }
            camera
        };
        // Auto power-off off where the camera offers it (newer models): the property
        // must be enabled before the session; older bodies refuse, keep-alive covers them.
        // SAFETY: valid camera handle; 4-byte property write.
        unsafe {
            let id = sdk::PROP_AUTO_POWER_OFF;
            let _ = (api.EdsSetPropertyData)(camera, sdk::PROP_ENABLE_EXTENDED, sdk::ENABLE_EXTENDED_KEY, 4, (&id as *const u32).cast());
        }
        let events = Box::<Events>::default();
        let context = &*events as *const Events as *mut c_void;
        // SAFETY: `events` lives in the session, which removes the handlers before it is dropped.
        unsafe {
            (api.EdsSetObjectEventHandler)(camera, sdk::OBJECT_EVENT_ALL, Some(on_object), context);
            (api.EdsSetCameraStateEventHandler)(camera, sdk::STATE_EVENT_ALL, Some(on_state), context);
        }
        self.session = Some(Session {
            camera, events, live_view: false, model: String::new(),
            autofocus: std::env::var_os("BOOTHSOFT_CANON_AF").is_some_and(|v| v == "1"),
            photo_size: None,
            af_until: None,
            af_face_set: false,
            tuning: Tuning::new(),
            written: BTreeSet::new(),
            zoomed: false,
            af_mode_before_zoom: None,
        });
        // Photos go to the computer, not to a card (none is needed in the camera).
        self.set_u32_patiently(sdk::PROP_SAVE_TO, sdk::SAVE_TO_HOST).map_err(|code| { self.close(); format!("Canon save-to-computer: {}", sdk::error_text(code)) })?;
        self.announce_capacity();
        let wanted = std::env::var("BOOTHSOFT_CANON_SIZE").unwrap_or_else(|_| "S1".into()).to_ascii_uppercase();
        let quality = match wanted.as_str() {
            "L" => Some((sdk::QUALITY_LARGE_FINE, (6000, 4000))),
            "M" => Some((sdk::QUALITY_MIDDLE_FINE, (3984, 2656))),
            "KEEP" => None,
            _ => Some((sdk::QUALITY_SMALL1_FINE, (2976, 1984))),
        };
        if let Some((value, size)) = quality {
            match self.set_u32_patiently(sdk::PROP_IMAGE_QUALITY, value) {
                Ok(()) => if let Some(session) = self.session.as_mut() { session.photo_size = Some(size); },
                Err(code) => crate::log::info(format!("Canon: photo size {wanted} refused ({}), camera setting kept", sdk::error_text(code))),
            }
        }
        match self.set_u32_patiently(sdk::PROP_AUTO_POWER_OFF, 0) {
            Ok(()) => crate::log::info("Canon: auto power-off disabled"),
            Err(code) => crate::log::info(format!("Canon: auto power-off setting not available ({}), keep-alive every 20 s", sdk::error_text(code))),
        }
        // Manual mode: ISO auto, so the camera adapts to the room's light (the shutter
        // speed and aperture stay as set on the camera). BOOTHSOFT_CANON_ISO=keep leaves it.
        if self.get_u32(sdk::PROP_AE_MODE) == Ok(sdk::AE_MANUAL) && std::env::var("BOOTHSOFT_CANON_ISO").map_or(true, |v| v != "keep") {
            match self.set_u32_patiently(sdk::PROP_ISO, sdk::ISO_AUTO) {
                Ok(()) => crate::log::info("Canon: manual mode, ISO set to auto"),
                Err(code) => crate::log::info(format!("Canon: ISO auto refused ({})", sdk::error_text(code))),
            }
        }
        let model = self.get_string(sdk::PROP_PRODUCT_NAME).unwrap_or_else(|| "Canon EOS".into());
        if let Some(session) = self.session.as_mut() { session.model = model; }
        if let Err(code) = self.set_live_view(true) {
            self.close();
            return Err(format!("Canon live view: {}", sdk::error_text(code)));
        }
        // A magnified live view left by a crash must not reach the guests.
        if self.get_u32(sdk::PROP_EVF_ZOOM).is_ok_and(|zoom| zoom > 1) { let _ = self.set_u32_patiently(sdk::PROP_EVF_ZOOM, 1); }
        Ok(self.status())
    }

    fn close(&mut self) {
        self.close_movies();
        let Some(session) = self.session.take() else { return };
        let Some(api) = self.api.as_ref() else { return };
        // SAFETY: the session's handles are valid until released here; errors on a
        // camera that is already gone are expected and ignored.
        unsafe {
            if session.live_view && !session.events.shutdown.load(Ordering::Relaxed) {
                let mut device = 0u32;
                if (api.EdsGetPropertyData)(session.camera, sdk::PROP_EVF_OUTPUT_DEVICE, 0, 4, (&mut device as *mut u32).cast()) == sdk::OK {
                    device &= !sdk::EVF_OUTPUT_PC;
                    (api.EdsSetPropertyData)(session.camera, sdk::PROP_EVF_OUTPUT_DEVICE, 0, 4, (&device as *const u32).cast());
                }
            }
            (api.EdsSetObjectEventHandler)(session.camera, sdk::OBJECT_EVENT_ALL, None, ptr::null_mut());
            (api.EdsSetCameraStateEventHandler)(session.camera, sdk::STATE_EVENT_ALL, None, ptr::null_mut());
            Self::release_queued(api, &session.events);
            (api.EdsCloseSession)(session.camera);
            (api.EdsRelease)(session.camera);
        }
    }

    /// Files announced but not fetched (a second file, a stale request): cancel and release.
    unsafe fn release_queued(api: &Api, events: &Events) {
        let queued: Vec<usize> = events.transfers.lock().map(|mut queue| queue.drain(..).collect()).unwrap_or_default();
        for entry in queued {
            let object = (entry & !1) as Ref;
            // SAFETY: objects handed to the object handler are ours to release.
            unsafe {
                if entry & 1 == 0 { (api.EdsDownloadCancel)(object); }
                (api.EdsRelease)(object);
            }
        }
    }

    /// Called every `EVENT_PERIOD` while a camera is open and nothing else is asked.
    /// Starts the live-view autofocus (on the faces): sent during the countdown so the
    /// photo itself is taken without refocusing. Stopped by `af_tick` 1.5 s later.
    fn focus(&mut self) {
        // Face mode is set at the first autofocus only: with autofocus off (the default),
        // the camera's own focusing method is left as the operator set it.
        if self.session.as_ref().is_some_and(|s| s.live_view && !s.zoomed && !s.af_face_set) {
            match self.set_u32_patiently(sdk::PROP_EVF_AF_MODE, sdk::EVF_AF_FACE) {
                Ok(()) => crate::log::info("Canon: live view focus on faces"),
                Err(code) => crate::log::info(format!("Canon: face focus not available ({})", sdk::error_text(code))),
            }
            if let Some(session) = self.session.as_mut() { session.af_face_set = true; }
        }
        let (Some(api), Some(session)) = (self.api.as_ref(), self.session.as_mut()) else { return };
        if !session.live_view { return; }
        // SAFETY: valid session handle, on the kit's thread.
        let code = unsafe { (api.EdsSendCommand)(session.camera, sdk::COMMAND_DO_EVF_AF, 1) };
        if code == sdk::OK { session.af_until = Some(Instant::now() + Duration::from_millis(1500)); }
        else { crate::log::info(format!("Canon: autofocus refused ({})", sdk::error_text(code))); }
    }

    /// Lets go of the live-view autofocus once it had time to focus (or right now).
    fn af_tick(&mut self, now: bool) {
        let (Some(api), Some(session)) = (self.api.as_ref(), self.session.as_mut()) else { return };
        if session.af_until.is_some_and(|until| now || Instant::now() >= until) {
            session.af_until = None;
            // SAFETY: valid session handle, on the kit's thread.
            unsafe { (api.EdsSendCommand)(session.camera, sdk::COMMAND_DO_EVF_AF, 0); }
        }
    }

    fn idle_tick(&mut self) {
        self.af_tick(false);
        self.pump();
        let Some(session) = self.session.as_ref() else { return };
        if session.events.shutdown.load(Ordering::Relaxed) {
            crate::log::info("Canon: the camera switched off");
            self.close();
            return;
        }
        if session.events.will_shutdown.swap(false, Ordering::Relaxed) { self.extend_timer(); }
    }

    fn extend_timer(&self) {
        if let (Some(api), Some(session)) = (self.api.as_ref(), self.session.as_ref()) {
            // SAFETY: valid session handle, on the kit's thread.
            unsafe { (api.EdsSendCommand)(session.camera, sdk::COMMAND_EXTEND_SHUTDOWN_TIMER, 0); }
        }
    }

    /// Drops the session when `code` says the camera is gone; passes `code` through.
    fn check(&mut self, code: u32) -> u32 {
        if sdk::is_disconnection(code) && self.session.is_some() {
            crate::log::info(format!("Canon: connection lost: {}", sdk::error_text(code)));
            if let Some(session) = self.session.as_ref() { session.events.shutdown.store(true, Ordering::Relaxed); }
            self.close();
        }
        code
    }

    fn get_u32(&self, property: u32) -> Result<u32, u32> {
        let (Some(api), Some(session)) = (self.api.as_ref(), self.session.as_ref()) else { return Err(sdk::ERR_SESSION_NOT_OPEN) };
        let mut value = 0u32;
        // SAFETY: 4-byte property read into a u32.
        let code = unsafe { (api.EdsGetPropertyData)(session.camera, property, 0, 4, (&mut value as *mut u32).cast()) };
        if code == sdk::OK { Ok(value) } else { Err(code) }
    }

    fn set_u32(&self, property: u32, value: u32) -> Result<(), u32> {
        let (Some(api), Some(session)) = (self.api.as_ref(), self.session.as_ref()) else { return Err(sdk::ERR_SESSION_NOT_OPEN) };
        // SAFETY: 4-byte property write from a u32.
        let code = unsafe { (api.EdsSetPropertyData)(session.camera, property, 0, 4, (&value as *const u32).cast()) };
        if code == sdk::OK { Ok(()) } else { Err(code) }
    }

    /// The camera answers "busy" for a moment after a session opens or a photo.
    fn set_u32_patiently(&self, property: u32, value: u32) -> Result<(), u32> {
        let mut result = self.set_u32(property, value);
        for _ in 0..10 {
            if result != Err(sdk::ERR_DEVICE_BUSY) { break; }
            std::thread::sleep(Duration::from_millis(100));
            self.pump();
            result = self.set_u32(property, value);
        }
        result
    }

    /// Values the camera accepts for `property` right now (empty if unknown).
    fn allowed(&self, property: u32) -> Vec<u32> {
        let (Some(api), Some(session)) = (self.api.as_ref(), self.session.as_ref()) else { return Vec::new() };
        let mut desc = sdk::PropertyDesc { form: 0, access: 0, num_elements: 0, prop_desc: [0; 128] };
        // SAFETY: the kit fills a caller-owned EdsPropertyDesc.
        let code = unsafe { (api.EdsGetPropertyDesc)(session.camera, property, &mut desc) };
        if code != sdk::OK { return Vec::new(); }
        desc.prop_desc[..(desc.num_elements.clamp(0, 128) as usize)].iter().map(|&v| v as u32).collect()
    }

    fn get_string(&self, property: u32) -> Option<String> {
        let (api, session) = (self.api.as_ref()?, self.session.as_ref()?);
        let mut buffer = [0u8; 256];
        let (mut kind, mut size) = (0u32, 0u32);
        // SAFETY: the kit announces the size, then writes at most that many bytes.
        let code = unsafe {
            let code = (api.EdsGetPropertySize)(session.camera, property, 0, &mut kind, &mut size);
            if code != sdk::OK || size == 0 || size as usize > buffer.len() { return None; }
            (api.EdsGetPropertyData)(session.camera, property, 0, size, buffer.as_mut_ptr().cast())
        };
        if code != sdk::OK { return None; }
        buffer[255] = 0;
        let text = CStr::from_bytes_until_nul(&buffer).ok()?.to_string_lossy().trim().to_owned();
        (!text.is_empty()).then_some(text)
    }

    /// Tells the camera the computer has room: without it, it refuses to shoot without a card.
    fn announce_capacity(&self) {
        if let (Some(api), Some(session)) = (self.api.as_ref(), self.session.as_ref()) {
            let capacity = sdk::Capacity { free_clusters: 0x7FFF_FFFF, bytes_per_sector: 0x1000, reset: 1 };
            // SAFETY: valid session handle; the structure is passed by value as the header declares.
            unsafe { (api.EdsSetCapacity)(session.camera, capacity); }
        }
    }

    fn set_live_view(&mut self, on: bool) -> Result<(), u32> {
        if self.session.as_ref().is_some_and(|s| s.live_view == on) { return Ok(()); }
        if on { let _ = self.set_u32_patiently(sdk::PROP_EVF_MODE, 1); } else { self.set_zoom(false); }
        let device = self.get_u32(sdk::PROP_EVF_OUTPUT_DEVICE).map_err(|code| self.check(code))?;
        let wanted = if on { device | sdk::EVF_OUTPUT_PC } else { device & !sdk::EVF_OUTPUT_PC };
        self.set_u32_patiently(sdk::PROP_EVF_OUTPUT_DEVICE, wanted).map_err(|code| self.check(code))?;
        if let Some(session) = self.session.as_mut() { session.live_view = on; }
        Ok(())
    }

    /// One live-view image, as the camera's JPEG, into `out` (its allocation is reused).
    fn live_frame(&mut self, out: &mut Vec<u8>) -> Result<(), u32> {
        self.af_tick(false);
        let (Some(api), Some(session)) = (self.api.as_ref(), self.session.as_ref()) else { return Err(sdk::ERR_SESSION_NOT_OPEN) };
        if session.events.shutdown.load(Ordering::Relaxed) { return Err(self.check(sdk::ERR_COMM_DISCONNECTED)); }
        if !session.live_view { return Err(sdk::ERR_OBJECT_NOTREADY); }
        // SAFETY: stream and image handles are created and released here (the pattern
        // of the kit's own sample); the stream's memory is copied before release.
        let code = unsafe {
            let (mut stream, mut image): (Ref, Ref) = (ptr::null_mut(), ptr::null_mut());
            let mut code = (api.EdsCreateMemoryStream)(0, &mut stream);
            if code == sdk::OK { code = (api.EdsCreateEvfImageRef)(stream, &mut image); }
            if code == sdk::OK { code = (api.EdsDownloadEvfImage)(session.camera, image); }
            if code == sdk::OK { code = copy_stream(api, stream, out); }
            if !image.is_null() { (api.EdsRelease)(image); }
            if !stream.is_null() { (api.EdsRelease)(stream); }
            code
        };
        if code == sdk::OK { Ok(()) } else { Err(self.check(code)) }
    }

    // ── settings from the maintenance ──

    /// Codes the camera accepts for `control` now, in ascending order, labels included.
    fn options(&self, control: Control, mode: u32) -> Vec<(u32, String)> {
        if !adjustable(control, mode) { return Vec::new(); }
        let mut codes = self.allowed(property(control).0);
        if codes.is_empty() {
            // Some models do not list these two, but accept the usual values.
            codes = match control {
                Control::WhiteBalance => vec![0, 1, 8, 2, 3, 4, 5],
                Control::PictureStyle => vec![0x87, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86],
                _ => Vec::new(),
            };
        }
        if matches!(control, Control::Iso | Control::Shutter | Control::Aperture) { codes.sort_unstable(); }
        codes.into_iter().filter_map(|code| value_label(control, code).map(|label| (code, label))).collect()
    }

    fn controls(&mut self) -> Controls {
        self.pump();
        let Ok(mode) = self.get_u32(sdk::PROP_AE_MODE) else { return Controls::default() };
        Controls {
            mode: match mode {
                sdk::AE_PROGRAM => "P".into(),
                sdk::AE_TV => "Tv".into(),
                sdk::AE_AV => "Av".into(),
                sdk::AE_MANUAL => "M".into(),
                _ => crate::tr!(fr: "automatique", en: "automatic").into(),
            },
            items: Control::ALL.into_iter().map(|control| ControlState {
                control, value: self.get_u32(property(control).0).ok(), options: self.options(control, mode),
            }).collect(),
            lens: true,
            lens_wants_manual: false,
            zoom: true,
        }
    }

    /// Writes the chosen values that differ from the camera's; a value given up goes back to
    /// normal. Shutter and aperture left out are chosen by `set_brightness`, called next.
    fn set_tuning(&mut self, tuning: Tuning) -> Result<(), String> {
        let mode = self.get_u32(sdk::PROP_AE_MODE).map_err(|code| sdk::error_text(self.check(code)))?;
        let mut refused = Vec::new();
        for control in Control::ALL {
            let (prop, normal) = property(control);
            let value = match tuning.get(control.id()) {
                Some(&value) => {
                    if !self.options(control, mode).iter().any(|(code, _)| *code == value) {
                        refused.push(control_name(control).to_owned());
                        continue;
                    }
                    value
                }
                None => match (self.session.as_mut().is_some_and(|s| s.written.remove(&control)), normal) {
                    (true, Some(normal)) => normal,
                    _ => continue,
                },
            };
            if tuning.contains_key(control.id()) { if let Some(session) = self.session.as_mut() { session.written.insert(control); } }
            if self.get_u32(prop) == Ok(value) { continue; }
            match self.set_u32_patiently(prop, value) {
                Ok(()) => crate::log::info(format!("Canon: {} set to {}", control.id(), value_label(control, value).unwrap_or_default())),
                Err(code) if sdk::is_disconnection(code) => return Err(sdk::error_text(self.check(code))),
                Err(code) => refused.push(format!("{} ({})", control_name(control), sdk::error_text(code))),
            }
        }
        if let Some(session) = self.session.as_mut() { session.tuning = tuning; }
        if refused.is_empty() { Ok(()) } else { Err(refused.join(", ")) }
    }

    fn chosen(&self, control: Control) -> bool { self.session.as_ref().is_some_and(|s| s.tuning.contains_key(control.id())) }

    /// Live view magnified x5 around the centre, to judge the focus.
    fn set_zoom(&mut self, on: bool) {
        let Some(session) = self.session.as_ref() else { return };
        if session.zoomed == on || !session.live_view { return; }
        self.af_tick(true);
        if on {
            // Face detection and magnification exclude each other.
            if let Ok(mode) = self.get_u32(sdk::PROP_EVF_AF_MODE) {
                if mode == sdk::EVF_AF_FACE && self.set_u32_patiently(sdk::PROP_EVF_AF_MODE, sdk::EVF_AF_LIVE).is_ok() {
                    if let Some(session) = self.session.as_mut() { session.af_mode_before_zoom = Some(mode); }
                }
            }
        }
        let result = self.set_u32_patiently(sdk::PROP_EVF_ZOOM, if on { 5 } else { 1 });
        if let Err(code) = result { crate::log::info(format!("Canon: live view zoom refused ({})", sdk::error_text(code))); }
        if let Some(session) = self.session.as_mut() { session.zoomed = on && result.is_ok(); }
        if !on || result.is_err() {
            if let Some(mode) = self.session.as_mut().and_then(|s| s.af_mode_before_zoom.take()) {
                let _ = self.set_u32_patiently(sdk::PROP_EVF_AF_MODE, mode);
            }
        }
    }

    /// One step of the lens's focus motor: 1..3 farther, -1..-3 closer.
    fn drive_lens(&mut self, step: i8) -> Result<(), String> {
        self.af_tick(true);
        let (Some(api), Some(session)) = (self.api.as_ref(), self.session.as_ref()) else { return Err(sdk::error_text(sdk::ERR_SESSION_NOT_OPEN)) };
        if step == 0 || !session.live_view { return Ok(()); }
        let parameter = i32::from(step.unsigned_abs().min(3)) | if step > 0 { 0x8000 } else { 0 };
        let mut code = sdk::OK;
        for attempt in 0..5 {
            if attempt > 0 { std::thread::sleep(Duration::from_millis(40)); }
            // SAFETY: valid session handle, on the kit's thread.
            code = unsafe { (api.EdsSendCommand)(session.camera, sdk::COMMAND_DRIVE_LENS, parameter) };
            if code != sdk::ERR_DEVICE_BUSY { break; }
        }
        // Still busy with the previous step: the next one will do.
        if code == sdk::OK || code == sdk::ERR_DEVICE_BUSY { return Ok(()); }
        Err(sdk::error_text(self.check(code)))
    }

    /// Releases the shutter and returns the camera's JPEG file.
    fn capture(&mut self) -> Result<Vec<u8>, String> {
        // The focus found during the countdown is kept: the shutter does not refocus.
        self.af_tick(true);
        self.set_zoom(false);
        let (Some(api), Some(session)) = (self.api.as_ref(), self.session.as_ref()) else { return Err("Canon camera not connected".into()) };
        let camera = session.camera;
        let shutter = if session.autofocus { sdk::SHUTTER_COMPLETELY } else { sdk::SHUTTER_COMPLETELY_NON_AF };
        // SAFETY: stale requests are ours to release.
        unsafe { Self::release_queued(api, &session.events); }
        session.events.capture_error.store(0, Ordering::Relaxed);
        self.announce_capacity();
        let send = |command: u32, parameter: i32| -> u32 {
            let mut code = sdk::ERR_DEVICE_BUSY;
            for attempt in 0..15 {
                // SAFETY: valid session handle, on the kit's thread.
                code = unsafe { (api.EdsSendCommand)(camera, command, parameter) };
                if code != sdk::ERR_DEVICE_BUSY { break; }
                if attempt < 14 { std::thread::sleep(Duration::from_millis(100)); }
            }
            code
        };
        let mut code = send(sdk::COMMAND_PRESS_SHUTTER, shutter);
        // Always let go of the button, even after an error (the camera would stay "pressed").
        let released = send(sdk::COMMAND_PRESS_SHUTTER, sdk::SHUTTER_OFF);
        if matches!(code, sdk::ERR_NOT_SUPPORTED) || (code != sdk::OK && released == sdk::ERR_NOT_SUPPORTED) {
            code = send(sdk::COMMAND_TAKE_PICTURE, 0);
        }
        if code != sdk::OK { return Err(format!("Canon shutter: {}", sdk::error_text(self.check(code)))); }
        // The file is announced by an event a moment later.
        // Shorter than the kiosk's own wait for a photo (8 s).
        let deadline = Instant::now() + Duration::from_secs(7);
        let item = loop {
            self.pump();
            let session = self.session.as_ref().ok_or("Canon camera disconnected during the photo")?;
            if session.events.shutdown.load(Ordering::Relaxed) { self.close(); return Err("Canon camera switched off during the photo".into()); }
            let next = session.events.transfers.lock().ok().and_then(|mut queue| {
                // Objects that are not transfer requests are released on the spot.
                while let Some(entry) = queue.pop_front() {
                    if entry & 1 == 0 { return Some(entry as Ref); }
                    // SAFETY: handed to our handler, ours to release.
                    unsafe { (api_of(self).EdsRelease)((entry & !1) as Ref); }
                }
                None
            });
            if let Some(item) = next { break item; }
            let error = session.events.capture_error.swap(0, Ordering::Relaxed);
            if error != 0 { return Err(format!("Canon photo: {}", sdk::error_text(error))); }
            if Instant::now() >= deadline { return Err("Canon photo: no file received (is the camera on M, with \"release shutter without card\" enabled?)".into()); }
            std::thread::sleep(Duration::from_millis(5));
        };
        self.download(item)
    }

    fn download(&mut self, item: Ref) -> Result<Vec<u8>, String> {
        let api = api_of(self);
        let mut jpeg = Vec::new();
        // SAFETY: `item` is a directory item handed to our handler; stream created and released here.
        let code = unsafe {
            let mut info: sdk::DirectoryItemInfo = std::mem::zeroed();
            let mut stream: Ref = ptr::null_mut();
            let mut code = (api.EdsGetDirectoryItemInfo)(item, &mut info);
            if code == sdk::OK && (info.size == 0 || info.size > 80 << 20) { code = sdk::ERR_OBJECT_NOTREADY; }
            if code == sdk::OK { code = (api.EdsCreateMemoryStream)(info.size, &mut stream); }
            if code == sdk::OK { code = (api.EdsDownload)(item, info.size, stream); }
            if code == sdk::OK { code = (api.EdsDownloadComplete)(item); } else { (api.EdsDownloadCancel)(item); }
            if code == sdk::OK { code = copy_stream(api, stream, &mut jpeg); }
            if !stream.is_null() { (api.EdsRelease)(stream); }
            (api.EdsRelease)(item);
            code
        };
        if code != sdk::OK { return Err(format!("Canon download: {}", sdk::error_text(self.check(code)))); }
        if !jpeg.starts_with(&[0xFF, 0xD8]) {
            return Err("Canon photo is not a JPEG: set the image quality to JPEG (not RAW) on the camera".into());
        }
        Ok(jpeg)
    }

    /// Photo brightness: exposure compensation in P, Tv and Av. In M the camera
    /// ignores compensation (kit reference 5.2.28): BoothSoft sets the shutter speed.
    fn set_brightness(&mut self, thirds: i8) -> Result<(), String> {
        let mode = self.get_u32(sdk::PROP_AE_MODE).map_err(|code| sdk::error_text(self.check(code)))?;
        match mode {
            sdk::AE_PROGRAM | sdk::AE_TV | sdk::AE_AV => {
                self.set_u32_patiently(sdk::PROP_EXPOSURE_COMPENSATION, sdk::compensation_code(thirds))
                    .map_err(|code| sdk::error_text(self.check(code)))?;
                crate::log::info(format!("Canon: exposure compensation {thirds}/3"));
                Ok(())
            }
            sdk::AE_MANUAL => {
                // Manual: BoothSoft sets the exposure itself. Widest aperture of the
                // lens, 1/60 s moved by the brightness, ISO auto (set at connection).
                // A speed or an aperture chosen in maintenance is left alone.
                if let Some(&widest) = self.allowed(sdk::PROP_AV).iter().min().filter(|&&widest| !self.chosen(Control::Aperture) && self.get_u32(sdk::PROP_AV) != Ok(widest)) {
                    if let Err(code) = self.set_u32_patiently(sdk::PROP_AV, widest) {
                        crate::log::info(format!("Canon: aperture refused ({})", sdk::error_text(code)));
                    }
                }
                if self.chosen(Control::Shutter) {
                    return if thirds == 0 { Ok(()) } else {
                        Err(crate::tr!(fr: "vitesse choisie à la main : remettez-la par défaut, ou changez la vitesse ou l'ISO", en: "shutter speed set by hand: put it back to default, or change the speed or the ISO").into())
                    };
                }
                let wanted = sdk::tv_code(thirds);
                let tv = self.allowed(sdk::PROP_TV).into_iter().filter(|&c| c != 0x0C && c != 0).min_by_key(|&c| c.abs_diff(wanted)).unwrap_or(wanted);
                if self.get_u32(sdk::PROP_TV) == Ok(tv) { return Ok(()); }
                self.set_u32_patiently(sdk::PROP_TV, tv).map_err(|code| sdk::error_text(self.check(code)))?;
                crate::log::info(format!("Canon: manual mode, shutter code 0x{tv:02X} (brightness {thirds}/3), widest aperture"));
                Ok(())
            }
            _ if thirds == 0 => Ok(()),
            _ => Err(crate::tr!(fr: "mode automatique de l'appareil : mettez la molette sur P ou Av", en: "camera in an automatic mode: set the dial to P or Av").into()),
        }
    }

    /// Every 20 s: postpone the camera's auto power off, refresh the battery level.
    fn keep_alive(&mut self) -> Option<SourceStatus> {
        self.session.as_ref()?;
        self.extend_timer();
        self.pump();
        Some(self.status())
    }

    fn status(&self) -> SourceStatus {
        let power = match self.get_u32(sdk::PROP_BATTERY_LEVEL) {
            Ok(sdk::BATTERY_AC) => Power::Mains,
            Ok(level) if level <= 100 => Power::Battery(level as u8),
            _ => Power::Unknown,
        };
        let session = self.session.as_ref();
        SourceStatus {
            model: session.map(|s| s.model.clone()).unwrap_or_default(),
            power,
            photo_size: session.and_then(|s| s.photo_size),
        }
    }
}

fn api_of(engine: &Engine) -> &Api { engine.api.as_ref().expect("a session implies a loaded kit") }

/// Copies a memory stream's bytes into `out`.
unsafe fn copy_stream(api: &Api, stream: Ref, out: &mut Vec<u8>) -> u32 {
    let mut pointer: *mut c_void = ptr::null_mut();
    let mut length = 0u64;
    // SAFETY: `stream` is a live memory stream; pointer and length describe its buffer.
    unsafe {
        let mut code = (api.EdsGetPointer)(stream, &mut pointer);
        if code == sdk::OK { code = (api.EdsGetLength)(stream, &mut length); }
        if code != sdk::OK { return code; }
        if pointer.is_null() || length == 0 || length > 80 << 20 { return sdk::ERR_OBJECT_NOTREADY; }
        out.clear();
        out.extend_from_slice(std::slice::from_raw_parts(pointer as *const u8, length as usize));
    }
    sdk::OK
}
