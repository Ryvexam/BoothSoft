// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Native camera worker with a single-slot, latest-frame preview buffer.
//!
//! Camera I/O and decoding never run on the UI thread. A preview that the UI has
//! not consumed is overwritten, rather than queued. Captured full-resolution
//! frames use a separate reliable channel and are never dropped intentionally.
use image::{RgbImage, RgbaImage};
use std::{
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc::{self, Receiver, Sender, SyncSender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

/// 30 FPS target for a fluid mirror; drivers may deliver less in low light.
pub const PREVIEW_INTERVAL: Duration = Duration::from_millis(33);
/// Guest book: up to 60 FPS, on screen and in the file. The camera sets the real pace
/// (a Canon EOS 2000D's live view gives about 30).
pub const VIDEO_INTERVAL: Duration = Duration::from_micros(16_667);
/// Longest edge of the preview when it is drawn through egui textures (CPU fallback).
pub const PREVIEW_WIDTH: u32 = 854;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraDevice {
    pub index: u32,
    pub name: String,
    /// [`CameraProvider::id`] of the provider that reported it; empty for a webcam.
    pub provider: String,
}

/// A still photo as its source delivers it.
pub enum Captured {
    /// Decoded pixels (a webcam frame).
    Rgb(RgbImage),
    /// The camera's own JPEG file: kept untouched as the original, decoded only
    /// at the size the print needs.
    Jpeg(Vec<u8>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Power {
    #[default]
    Unknown,
    Mains,
    /// Battery level, 0..=100.
    Battery(u8),
}

/// What a source knows about its device (shown in maintenance).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourceStatus {
    pub model: String,
    pub power: Power,
    /// Size of the photos [`FrameSource::capture`] returns, when it differs from the live view.
    pub photo_size: Option<(u32, u32)>,
}

/// A setting of the camera itself, adjustable from the maintenance (« Appareil photo »).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Control { Iso, Shutter, Aperture, WhiteBalance, PictureStyle, Metering }

impl Control {
    pub const ALL: [Self; 6] = [Self::Iso, Self::Shutter, Self::Aperture, Self::WhiteBalance, Self::PictureStyle, Self::Metering];

    /// Key in [`Tuning`] and in the saved settings.
    pub fn id(self) -> &'static str {
        match self {
            Self::Iso => "iso",
            Self::Shutter => "shutter",
            Self::Aperture => "aperture",
            Self::WhiteBalance => "white_balance",
            Self::PictureStyle => "picture_style",
            Self::Metering => "metering",
        }
    }
}

/// Values chosen by the operator, by [`Control::id`], in the source's own codes.
/// An absent control is left to the camera (or to the source's own automatic rule).
pub type Tuning = std::collections::BTreeMap<String, u32>;

/// One control as the connected camera offers it right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlState {
    pub control: Control,
    /// Value on the camera now, if it says so.
    pub value: Option<u32>,
    /// Values it accepts now, with their label; empty when its mode does not allow a choice.
    pub options: Vec<(u32, String)>,
}

/// What can be adjusted from the maintenance. Empty for a webcam.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Controls {
    /// Exposure mode chosen on the camera (its dial), ready to display.
    pub mode: String,
    pub items: Vec<ControlState>,
    /// [`FrameSource::drive_lens`] works.
    pub lens: bool,
    /// The lens only moves with the camera set to manual focus (the others: to autofocus).
    pub lens_wants_manual: bool,
    /// [`FrameSource::set_zoom`] magnifies the sensor's own picture.
    pub zoom: bool,
}

/// An extra kind of camera, added by an operator's own build (`docs/EXTENSIONS.md`):
/// the public application only knows this contract.
pub trait CameraProvider: Send + Sync {
    /// Stable identifier saved in the settings (lowercase ASCII, for example "tethered").
    fn id(&self) -> &'static str;
    /// Devices plugged in right now; `index` is the provider's own numbering.
    /// Called from the device-search thread.
    fn detect(&self) -> Vec<CameraDevice>;
    /// Opens a device. Called from the camera thread, which then makes every call
    /// on the returned source.
    fn open(&self, device: &CameraDevice) -> Result<Box<dyn FrameSource>, String>;
}

/// Providers of the running application (empty in the public executable).
pub type Providers = Arc<Vec<Box<dyn CameraProvider>>>;

/// Every camera: the providers' devices first, then the OS webcams.
pub fn list_cameras(providers: &[Box<dyn CameraProvider>]) -> Result<Vec<CameraDevice>, String> {
    let mut devices: Vec<CameraDevice> = providers.iter().flat_map(|provider| {
        let id = provider.id();
        provider.detect().into_iter().take(8).map(move |mut device| { device.provider = id.to_owned(); device })
    }).collect();
    match list_webcams() {
        Ok(webcams) => devices.extend(webcams),
        // A provider's camera is enough to run the booth: the webcam error is then moot.
        Err(error) if devices.is_empty() => return Err(error),
        Err(_) => {}
    }
    Ok(devices)
}

/// Enumerates OS webcam inputs.
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
fn list_webcams() -> Result<Vec<CameraDevice>, String> {
    use nokhwa::{query, utils::ApiBackend};
    #[cfg(target_os = "macos")]
    nokhwa::nokhwa_initialize(|_| {});
    let mut devices = Vec::new();
    for info in query(ApiBackend::Auto).map_err(|error| error.to_string())? {
        if let Ok(index) = info.index().as_index() {
            if devices.len() < 32 {
                devices.push(CameraDevice {
                    index,
                    name: info.human_name().chars().take(100).collect(),
                    provider: String::new(),
                });
            }
        }
    }
    devices.sort_by_key(|device| device.index);
    Ok(devices)
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
fn list_webcams() -> Result<Vec<CameraDevice>, String> {
    Ok(Vec::new())
}

pub type WakeUi = Arc<dyn Fn() + Send + Sync>;
/// Preview frames are RGBA: GPU drivers (and llvmpipe) take 32-bit texels as a
/// straight copy, whereas 24-bit RGB is repacked on the CPU at every upload.
type PreviewSlot = Arc<Mutex<Option<RgbaImage>>>;

pub enum CameraCommand {
    /// `provider` is empty for a webcam (see [`CameraDevice::provider`]).
    Start { provider: String, index: u32 },
    Capture,
    /// The photo is coming (countdown): focus now, so the shot is sharp and immediate.
    Focus,
    /// Stop decoding/uploading preview frames while keeping the camera open.
    SetPreviewEnabled(bool),
    /// Live-view frames per second (clamped to 10..=30).
    SetFrameRate(u8),
    /// Photo brightness in thirds of a stop; applied now and at every (re)connection.
    SetBrightness(i8),
    /// Camera settings chosen in maintenance; applied now and at every (re)connection.
    SetTuning(Tuning),
    /// Maintenance's camera page is open: every live frame is displayed and measured
    /// ([`CameraWorker::sharpness`]), and the camera's settings are read again every 2 s.
    FocusAid(bool),
    /// Magnified live view, to judge the focus.
    Zoom(bool),
    /// One small focus step (see [`FrameSource::drive_lens`]).
    DriveLens(i8),
    /// Focus slider held: keep moving the lens, -4..=4 (negative: closer), 0 stops. Must be
    /// repeated while held: the lens stops by itself after [`LENS_HOLD`] without news.
    LensSpeed(i8),
    /// Guest book chosen: the best moving picture the camera has, up to 60 FPS
    /// ([`FrameSource::set_video`]). `false`: back to the photo settings.
    SetVideo(bool),
    /// Sleep (attract screen): decode 4 frames/s, display nothing, and report
    /// `CameraEvent::Motion` when someone walks up to the booth.
    SetSleep(bool),
    /// Guest book: copy every live frame's JPEG bytes to this channel (no
    /// re-encoding for MJPEG sources); `None` stops. See `guestbook.rs`.
    Record(Option<SyncSender<RecordFrame>>),
    /// Guest book: the camera also films by itself, in its own quality, for the message at
    /// this path (`message-….avi`); `None` stops. [`CameraEvent::Movie`] follows later.
    Film(Option<std::path::PathBuf>),
    Stop,
    Shutdown,
}

/// One live frame for the guest-book recorder: the camera's own JPEG bytes.
pub struct RecordFrame {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub at: Instant,
}

/// Called once with the movie's file, or why there is none ([`FrameSource::start_movie`]).
/// Not called for a message discarded meanwhile.
pub type MovieDone = Box<dyn FnOnce(Result<std::path::PathBuf, String>) + Send>;

pub enum CameraEvent {
    /// A guest-book movie filmed by the camera itself is on the computer, or why not.
    Movie(Result<std::path::PathBuf, String>),
    Captured(Captured),
    /// Model, power and photo size of the connected device (after a connection, and when they change).
    Info(SourceStatus),
    /// Result of the last brightness request (`Err`: why the camera cannot apply it).
    Brightness(Result<(), String>),
    /// Settings the camera offers, with their current values.
    Controls(Controls),
    /// Result of the last `SetTuning` (`Err`: the settings it could not apply).
    Tuned(Result<(), String>),
    /// Result of the last lens movement.
    Lens(Result<(), String>),
    /// Someone is in front of the camera: wakes the booth from sleep, and keeps
    /// it awake while guests move around without touching the screen.
    Motion,
    Status(String),
    Error(String),
    /// The camera answers again (after a start or an automatic reconnection).
    Connected,
    /// The camera stopped answering (cable, battery, power): the camera thread
    /// reconnects by itself, every 2 s then every 5 s, without waking the UI.
    Lost(String),
}

/// Test hook: `BOOTHSOFT_SYNTHETIC_UNPLUG=5-12` makes the synthetic camera vanish
/// between 5 s and 12 s after start-up (reads and opening both fail).
fn synthetic_unplugged() -> bool {
    static WINDOW: std::sync::OnceLock<Option<(Instant, Duration, Duration)>> = std::sync::OnceLock::new();
    let window = WINDOW.get_or_init(|| {
        let spec = std::env::var("BOOTHSOFT_SYNTHETIC_UNPLUG").ok()?;
        let (a, b) = spec.split_once('-')?;
        Some((Instant::now(), Duration::from_secs_f32(a.trim().parse().ok()?), Duration::from_secs_f32(b.trim().parse().ok()?)))
    });
    window.is_some_and(|(start, from, to)| { let t = start.elapsed(); t >= from && t < to })
}

/// Delay before the next reconnection attempt: every 2 s for the first 30 s, then every 5 s.
fn reconnect_delay(lost_for: Duration) -> Duration {
    if lost_for < Duration::from_secs(30) { Duration::from_secs(2) } else { Duration::from_secs(5) }
}

/// Consecutive failed reads before the camera is considered gone (≈ 0.5 s of live view).
const LOST_AFTER_FAILURES: u32 = 15;

pub struct CameraWorker {
    tx: Sender<CameraCommand>,
    pub rx: Receiver<CameraEvent>,
    latest: PreviewSlot,
    recycle: SyncSender<RgbaImage>,
    sharpness: Arc<AtomicU32>,
}

/// The lens stops when the slider has not been heard of for this long (frozen screen, lost touch).
const LENS_HOLD: Duration = Duration::from_millis(400);
/// The camera page reads the camera's settings again this often (its dial may have turned).
const CONTROLS_PERIOD: Duration = Duration::from_secs(2);

/// Lens step and pause between two steps for a slider speed of 1..=4.
fn lens_pace(speed: i8) -> (i8, Duration) {
    let (step, pause) = match speed.unsigned_abs() { 0 | 1 => (1, 250), 2 => (1, 90), 3 => (2, 120), _ => (3, 160) };
    (step * speed.signum(), Duration::from_millis(pause))
}

/// Sharpness of the middle of a live frame: mean contrast between close pixels, relative
/// to the brightness. Only comparable between frames of the same scene.
fn frame_sharpness(frame: &RgbaImage) -> f32 {
    let (width, height) = (frame.width() as usize, frame.height() as usize);
    let (x0, x1, y0, y1) = (width / 4, width * 3 / 4, height / 4, height * 3 / 4);
    let raw = frame.as_raw();
    let (mut contrast, mut light, mut count) = (0u64, 0u64, 0u64);
    for y in (y0..y1).step_by(2) {
        let line = &raw[y * width * 4..(y + 1) * width * 4];
        for x in (x0..x1.saturating_sub(2)).step_by(2) {
            let (a, b) = (line[x * 4 + 1], line[(x + 2) * 4 + 1]);
            contrast += u64::from(a.abs_diff(b)).pow(2);
            light += u64::from(a);
            count += 1;
        }
    }
    if count == 0 { return 0.0; }
    (contrast as f32 / count as f32).sqrt() / (light as f32 / count as f32 + 8.0)
}

impl CameraWorker {
    /// `wake_ui` may be called from the camera thread; it must be thread-safe.
    pub fn new(wake_ui: WakeUi, providers: Providers) -> Self {
        let (tx, commands) = mpsc::channel();
        let (events, rx) = mpsc::sync_channel(16);
        let latest = Arc::new(Mutex::new(None));
        let preview = Arc::clone(&latest);
        let sharpness = Arc::new(AtomicU32::new(0));
        let measured = Arc::clone(&sharpness);
        // Bounded: at most a few spare buffers wait; extra ones are simply freed.
        let (recycle, recycled) = mpsc::sync_channel(3);
        thread::Builder::new().name("bs-camera".into())
            .spawn(move || camera_loop(commands, events, preview, recycled, wake_ui, providers, measured))
            .expect("spawn camera thread");
        Self { tx, rx, latest, recycle, sharpness }
    }

    /// Hand a displayed preview buffer back to the camera thread. Steady-state
    /// preview then decodes into the same two or three buffers forever:
    /// no per-frame allocation, no allocator growth.
    pub fn recycler(&self) -> SyncSender<RgbaImage> {
        self.recycle.clone()
    }

    /// Sharpness of the last live frame (0 = nothing to see), measured while `FocusAid` is on.
    pub fn sharpness(&self) -> f32 { f32::from_bits(self.sharpness.load(Ordering::Relaxed)) }

    pub fn send(&self, command: CameraCommand) {
        let _ = self.tx.send(command);
    }

    /// Take ownership of the newest frame; the producer never blocks on the UI.
    pub fn take_preview(&self) -> Option<RgbaImage> {
        self.latest.lock().ok()?.take()
    }
}

impl Drop for CameraWorker {
    fn drop(&mut self) {
        self.send(CameraCommand::Shutdown);
    }
}

/// Returns the frame it replaced (never displayed) so its buffer can be reused.
fn publish_preview(slot: &PreviewSlot, frame: RgbaImage, wake: &WakeUi) -> Option<RgbaImage> {
    let mut latest = slot.lock().ok()?;
    let replaced = latest.replace(frame);
    drop(latest);
    wake();
    replaced
}

fn publish_status(events: &SyncSender<CameraEvent>, event: CameraEvent, wake: &WakeUi) {
    if events.try_send(event).is_ok() {
        wake();
    }
}

/// Where frames come from: a webcam, a provider's device ([`CameraProvider`]), or the
/// synthetic MJPEG stream used to measure the pipeline without hardware. Every
/// method is called from the camera thread.
pub trait FrameSource {
    /// Decode the next live-view frame into `buffer` (RGB, or RGBA when `rgba`), reusing its allocation.
    fn read(&mut self, buffer: &mut Vec<u8>, rgba: bool) -> Result<(u32, u32), String>;
    /// A small grey image (one byte per pixel, any size from 16x9 up) for presence
    /// detection while the booth sleeps; `None` when the source has no cheaper way
    /// than a full [`read`](Self::read).
    fn read_luma(&mut self, _buffer: &mut Vec<u8>) -> Option<Result<(u32, u32), String>> { None }
    /// Keep a copy of the compressed bytes of each frame read (guest-book recording).
    fn keep_jpeg(&mut self, _keep: bool) {}
    /// JPEG bytes of the last frame read, when the source delivers JPEG and
    /// [`keep_jpeg`](Self::keep_jpeg) is on.
    fn last_jpeg(&self) -> Option<&[u8]> { None }
    /// Guest-book video (`true`) or photos (`false`): a device with several stream formats
    /// switches to the smoothest one. On failure the source goes back to its photo format.
    /// Default: nothing (a single live stream, read as fast as it comes).
    fn set_video(&mut self, _video: bool) -> Result<(), String> { Ok(()) }
    /// Films with the device's own recorder (`message`: the video file of the same message,
    /// the movie takes its name). Fetched in the background after [`stop_movie`](Self::stop_movie).
    fn start_movie(&mut self, _message: &std::path::Path, _done: MovieDone) -> Result<(), String> {
        Err("this camera cannot film by itself".into())
    }
    fn stop_movie(&mut self) {}
    /// Takes the photo. Default: one accurately decoded frame of the live stream.
    fn capture(&mut self) -> Result<Captured, String> {
        let mut buffer = Vec::new();
        let (width, height) = self.read(&mut buffer, false)?;
        RgbImage::from_raw(width, height, buffer).map(Captured::Rgb).ok_or_else(|| "Frame buffer size mismatch".to_owned())
    }
    /// Nobody needs images for a while (sleep, maintenance): a device that wears or
    /// heats while viewing may stop its live view. Returns true when it did: no
    /// frame is then read until `set_idle(false)`, so the booth wakes by touch only.
    fn set_idle(&mut self, _idle: bool) -> bool { false }
    /// How often [`keep_alive`](Self::keep_alive) must be called; `None`: never.
    fn keep_alive_interval(&self) -> Option<Duration> { None }
    /// Postpone the device's own power saving, refresh [`status`](Self::status).
    fn keep_alive(&mut self) {}
    fn status(&self) -> SourceStatus { SourceStatus::default() }
    /// Brightness of the photos, in thirds of a stop from the camera's own metering
    /// (-9..=9). `Err` says why it cannot be applied (shown in maintenance).
    fn set_brightness(&mut self, thirds: i8) -> Result<(), String> {
        if thirds == 0 { Ok(()) } else { Err("not adjustable on this camera".into()) }
    }

    /// Settings of the camera the operator can change, as they are now.
    fn controls(&mut self) -> Controls { Controls::default() }
    /// Applies the operator's settings; a control absent from `tuning` goes back to its
    /// default. [`set_brightness`](Self::set_brightness) is always called after it.
    /// `Err` names what could not be applied.
    fn set_tuning(&mut self, _tuning: &Tuning) -> Result<(), String> { Ok(()) }
    /// Magnifies the live view (focus check); the photos are not affected.
    fn set_zoom(&mut self, _on: bool) {}
    /// Moves the focus by one step: 1 small, 2 medium, 3 large; negative towards the camera.
    fn drive_lens(&mut self, _step: i8) -> Result<(), String> { Err("not adjustable on this camera".into()) }

    /// The photo is about to be taken (sent ~2 s before it, during the countdown):
    /// focus on the guests now. Must not block (the live view goes on). Default: nothing
    /// (webcams focus continuously).
    fn focus(&mut self) {}
}

/// JPEG for the recorder: the source's own bytes, or the decoded RGBA frame
/// re-encoded (quality 80) when the camera does not stream MJPEG.
fn record_jpeg(source: &dyn FrameSource, frame: &RgbaImage) -> Option<Vec<u8>> {
    if let Some(jpeg) = source.last_jpeg() { return Some(jpeg.to_vec()); }
    let result = std::panic::catch_unwind(|| -> std::io::Result<Vec<u8>> {
        let mut compress = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_EXT_RGBA);
        compress.set_size(frame.width() as usize, frame.height() as usize);
        compress.set_quality(80.0);
        compress.set_fastest_defaults();
        let mut started = compress.start_compress(Vec::with_capacity(200_000))?;
        started.write_scanlines(frame.as_raw())?;
        started.finish()
    });
    result.ok().and_then(Result::ok)
}

/// Live-view frame decoded straight to RGBA into a recycled buffer.
fn read_preview(source: &mut dyn FrameSource, mut buffer: Vec<u8>) -> Result<RgbaImage, String> {
    let (width, height) = source.read(&mut buffer, true)?;
    RgbaImage::from_raw(width, height, buffer).ok_or_else(|| "Frame buffer size mismatch".to_owned())
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
/// The webcam, the last JPEG kept for the recorder, and the photo format to go back to
/// while the guest book has switched it ([`FrameSource::set_video`]).
struct DeviceSource(nokhwa::Camera, Option<Vec<u8>>, Option<nokhwa::utils::CameraFormat>);

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
impl FrameSource for DeviceSource {
    fn read(&mut self, buffer: &mut Vec<u8>, rgba: bool) -> Result<(u32, u32), String> {
        let frame = self.0.frame().map_err(|error| error.to_string())?;
        let resolution = frame.resolution();
        let (width, height) = (resolution.width_x, resolution.height_y);
        if frame.source_frame_format() == nokhwa::utils::FrameFormat::MJPEG {
            if let Some(kept) = self.1.as_mut() { kept.clear(); kept.extend_from_slice(frame.buffer()); }
            // Our own libjpeg-turbo path: fast settings for the live view, and a
            // corrupt frame is an error instead of an unwinding crash.
            let quality = if rgba { crate::mjpeg::Quality::Preview } else { crate::mjpeg::Quality::Photo };
            return crate::mjpeg::decode(frame.buffer(), buffer, rgba, quality);
        }
        buffer.resize(width as usize * height as usize * if rgba { 4 } else { 3 }, 0);
        if rgba {
            frame.decode_image_to_buffer::<nokhwa::pixel_format::RgbAFormat>(buffer)
        } else {
            frame.decode_image_to_buffer::<nokhwa::pixel_format::RgbFormat>(buffer)
        }.map_err(|error| error.to_string())?;
        Ok((width, height))
    }

    fn read_luma(&mut self, buffer: &mut Vec<u8>) -> Option<Result<(u32, u32), String>> {
        // Only MJPEG streams have a cheap small decode; other formats use `read`.
        if self.0.camera_format().format() != nokhwa::utils::FrameFormat::MJPEG { return None; }
        Some(self.0.frame().map_err(|error| error.to_string()).and_then(|frame| crate::mjpeg::decode_luma_eighth(frame.buffer(), buffer)))
    }

    fn keep_jpeg(&mut self, keep: bool) { self.1 = keep.then(Vec::new); }

    fn last_jpeg(&self) -> Option<&[u8]> { self.1.as_deref().filter(|b| !b.is_empty()) }

    fn set_video(&mut self, video: bool) -> Result<(), String> {
        use nokhwa::utils::{CameraFormat, FrameFormat};
        let current = self.0.camera_format();
        let wanted = if video {
            let formats = self.0.compatible_camera_formats().map_err(|error| error.to_string())?;
            // MJPEG only: recorded as it comes, whatever the size.
            let sizes: Vec<_> = formats.iter().filter(|f| f.format() == FrameFormat::MJPEG)
                .map(|f| (f.width(), f.height(), f.frame_rate())).collect();
            let Some((width, height, fps)) = best_video_format(&sizes) else { return Ok(()) };
            self.2.get_or_insert(current);
            CameraFormat::new_from(width, height, FrameFormat::MJPEG, fps)
        } else {
            let Some(photo) = self.2.take() else { return Ok(()) };
            photo
        };
        if wanted == current { return Ok(()); }
        let result = self.switch_format(wanted);
        if result.is_err() && video {
            self.2 = None;
            self.switch_format(current)?;
        }
        result
    }
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
impl DeviceSource {
    fn switch_format(&mut self, format: nokhwa::utils::CameraFormat) -> Result<(), String> {
        use nokhwa::utils::{RequestedFormat, RequestedFormatType};
        self.0.stop_stream().map_err(|error| error.to_string())?;
        self.0.set_camera_requset(RequestedFormat::new::<nokhwa::pixel_format::RgbFormat>(RequestedFormatType::Exact(format)))
            .map_err(|error| error.to_string())?;
        self.0.open_stream().map_err(|error| error.to_string())?;
        crate::log::info(format!("Camera format: {format}"));
        Ok(())
    }
}

/// Stream for the guest book among a webcam's (width, height, FPS): 16:9 like the frame's
/// window, 720p to 1080p. 50 FPS or more comes first, then the size, then the rate.
fn best_video_format(formats: &[(u32, u32, u32)]) -> Option<(u32, u32, u32)> {
    formats.iter().copied()
        .filter(|&(w, h, fps)| w * 9 == h * 16 && (720..=1080).contains(&h) && (24..=60).contains(&fps))
        .max_by_key(|&(_, h, fps)| (fps >= 50, h, fps))
}

/// Pre-encoded 1280x720 MJPEG loop (moving shapes), decoded per frame exactly
/// like a webcam stream. Enabled with `BOOTHSOFT_SYNTHETIC_CAMERA=1`.
/// Skips redundant redraws when nothing moves in front of the camera.
///
/// Rendering, not decoding, dominates live-view cost (especially without a
/// GPU). Each decoded frame is summarised as the mean luma of a 16x9 grid
/// (~3.6 k sampled pixels, a few microseconds). It is displayed only if a cell
/// changed noticeably since the last *displayed* frame, or as a keep-alive.
/// A frozen pose (countdown) or an empty booth then costs a third of the
/// rendering while looking identical; any movement is shown at full rate.
pub struct MotionGate {
    last: Option<[u16; MotionGate::CELLS]>,
    last_shown: Instant,
}

impl MotionGate {
    const COLUMNS: usize = 16;
    const ROWS: usize = 9;
    const CELLS: usize = Self::COLUMNS * Self::ROWS;
    /// Mean-luma change of one cell (0..255 scale) that counts as motion.
    /// Sensor noise averaged over a cell stays well below this.
    const THRESHOLD: u16 = 3;
    /// Static scenes are still refreshed at 10 FPS (exposure drift, safety).
    pub const KEEP_ALIVE: Duration = Duration::from_millis(100);

    pub fn new() -> Self { Self { last: None, last_shown: Instant::now() } }

    pub fn reset(&mut self) { self.last = None; }

    fn signature(frame: &RgbaImage) -> [u16; Self::CELLS] {
        let (width, height) = (frame.width() as usize, frame.height() as usize);
        let raw = frame.as_raw();
        let mut sums = [0u32; Self::CELLS];
        let mut counts = [0u32; Self::CELLS];
        // Every 8th pixel on every 8th row is plenty for a 144-cell average.
        for y in (0..height).step_by(8) {
            let row = y * Self::ROWS / height.max(1);
            for x in (0..width).step_by(8) {
                let i = (y * width + x) * 4;
                let luma = (77 * u32::from(raw[i]) + 150 * u32::from(raw[i + 1]) + 29 * u32::from(raw[i + 2])) >> 8;
                let cell = row * Self::COLUMNS + x * Self::COLUMNS / width.max(1);
                sums[cell] += luma;
                counts[cell] += 1;
            }
        }
        std::array::from_fn(|i| (sums[i] / counts[i].max(1)) as u16)
    }

    /// Same grid from a small grey image ([`FrameSource::read_luma`]): every pixel counts.
    fn signature_luma(width: usize, height: usize, luma: &[u8]) -> [u16; Self::CELLS] {
        let mut sums = [0u32; Self::CELLS];
        let mut counts = [0u32; Self::CELLS];
        for (y, line) in luma.chunks_exact(width.max(1)).take(height).enumerate() {
            let row = y * Self::ROWS / height.max(1);
            for (x, value) in line.iter().enumerate() {
                let cell = row * Self::COLUMNS + x * Self::COLUMNS / width.max(1);
                sums[cell] += u32::from(*value);
                counts[cell] += 1;
            }
        }
        std::array::from_fn(|i| (sums[i] / counts[i].max(1)) as u16)
    }

    /// Decide whether `frame` must be displayed now.
    pub fn should_show(&mut self, frame: &RgbaImage, now: Instant) -> bool {
        let signature = Self::signature(frame);
        let moved = self.last.is_none_or(|last| last.iter().zip(&signature).any(|(a, b)| a.abs_diff(*b) > Self::THRESHOLD));
        if moved || now.duration_since(self.last_shown) >= Self::KEEP_ALIVE {
            self.last = Some(signature);
            self.last_shown = now;
            true
        } else {
            false
        }
    }
}

impl Default for MotionGate {
    fn default() -> Self { Self::new() }
}

/// Presence detector used while the booth sleeps. Unlike `MotionGate` (which
/// catches any visible change), it needs a *large* change — several grid cells,
/// on two consecutive samples — so sensor noise, flicker or a far-away guest
/// passing by does not wake the booth. The reference adapts to slow lighting changes.
pub struct PresenceDetector {
    reference: Option<[u16; MotionGate::CELLS]>,
    reference_at: Instant,
    hits: u8,
}

impl PresenceDetector {
    /// Mean-luma change of a cell that counts (0..255 scale).
    const CELL_DELTA: u16 = 12;
    /// Cells (out of 144) that must change: roughly a person-sized area.
    const MIN_CELLS: usize = 6;
    const REFRESH: Duration = Duration::from_secs(20);

    pub fn new() -> Self { Self { reference: None, reference_at: Instant::now(), hits: 0 } }

    pub fn reset(&mut self) { self.reference = None; self.hits = 0; }

    /// Returns true once when presence is confirmed.
    pub fn observe(&mut self, frame: &RgbaImage, now: Instant) -> bool {
        self.observe_signature(MotionGate::signature(frame), now)
    }

    /// Same as [`observe`](Self::observe), from a small grey image.
    pub fn observe_luma(&mut self, width: u32, height: u32, luma: &[u8], now: Instant) -> bool {
        if luma.len() < width as usize * height as usize || width < 16 || height < 9 { return false; }
        self.observe_signature(MotionGate::signature_luma(width as usize, height as usize, luma), now)
    }

    fn observe_signature(&mut self, signature: [u16; MotionGate::CELLS], now: Instant) -> bool {
        let Some(reference) = self.reference else {
            self.reference = Some(signature);
            self.reference_at = now;
            return false;
        };
        let changed = reference.iter().zip(&signature).filter(|(a, b)| a.abs_diff(**b) > Self::CELL_DELTA).count();
        if changed >= Self::MIN_CELLS {
            self.hits += 1;
        } else {
            self.hits = 0;
            if now.duration_since(self.reference_at) >= Self::REFRESH {
                self.reference = Some(signature);
                self.reference_at = now;
            }
        }
        if self.hits >= 2 {
            self.reset();
            return true;
        }
        false
    }
}

impl Default for PresenceDetector {
    fn default() -> Self { Self::new() }
}

/// One pixel of the demo scene: a warm party room and two guests swaying.
fn guests_pixel(x: f32, y: f32, t: f32) -> [u8; 3] {
    let people = [
        (455.0 + 14.0 * t.sin(), 330.0 + 10.0 * (2.0 * t).cos(), [244, 200, 168], [92, 58, 44], [240, 71, 125], [61, 214, 196]),
        (835.0 + 12.0 * (t + 1.3).sin(), 350.0 + 12.0 * (2.0 * t + 0.8).cos(), [226, 172, 134], [40, 36, 48], [255, 200, 87], [240, 71, 125]),
    ];
    for (cx, cy, skin, hair, shirt, hat) in people {
        let (dx, dy) = (x - cx, y - cy);
        let d = (dx * dx + dy * dy).sqrt();
        // Party hat with stripes and a pompom.
        let (apex, base) = (cy - 205.0, cy - 88.0);
        if ((x - cx).powi(2) + (y - apex).powi(2)).sqrt() < 14.0 { return [255, 250, 240]; }
        if y > apex && y < base && dx.abs() < (y - apex) / (base - apex) * 62.0 {
            return if ((y - apex) / 16.0) as i32 % 2 == 0 { hat } else { hat.map(|c: u8| c.saturating_add(45)) };
        }
        if d < 104.0 {
            // Eyes, smile, cheeks, hair, then skin.
            if ((dx.abs() - 36.0).powi(2) + (dy + 16.0).powi(2)).sqrt() < 11.0 { return [38, 30, 34]; }
            let smile = (dx * dx + (dy - 8.0).powi(2)).sqrt();
            if dy > 30.0 && smile > 50.0 && smile < 59.0 { return [150, 50, 60]; }
            if ((dx.abs() - 60.0).powi(2) + (dy - 30.0).powi(2)).sqrt() < 17.0 { return [240, 150, 140]; }
            if d > 99.0 { return hair; }
            if dy < -52.0 - 18.0 * (dx / 30.0).cos() { return hair; }
            return skin;
        }
        // Shoulders.
        let body = (dx / 200.0).powi(2) + ((y - (cy + 300.0)) / 210.0).powi(2);
        if body < 1.0 && y > cy + 60.0 { return shirt; }
    }
    // Room: plum to warm gradient with a few soft lights.
    let mut rgb = [58.0 + 60.0 * y / 720.0, 38.0 + 34.0 * y / 720.0, 88.0 - 10.0 * y / 720.0];
    for (lx, ly, r, c) in [(150.0, 120.0, 70.0, [255.0, 200.0, 87.0]), (1090.0, 90.0, 90.0, [240.0, 71.0, 125.0]),
                           (640.0, 60.0, 60.0, [61.0, 214.0, 196.0]), (1180.0, 420.0, 55.0, [255.0, 138.0, 76.0]), (90.0, 470.0, 50.0, [177.0, 140.0, 255.0])] {
        let glow = (1.0 - ((x - lx).powi(2) + (y - ly).powi(2)).sqrt() / r).clamp(0.0, 1.0);
        for k in 0..3 { rgb[k] += (c[k] - rgb[k]) * glow * glow * 0.75; }
    }
    rgb.map(|c| c.clamp(0.0, 255.0) as u8)
}

pub struct SyntheticSource {
    frames: Vec<Vec<u8>>,
    next: usize,
    last: usize,
}

impl SyntheticSource {
    pub fn new() -> Self {
        use image::codecs::jpeg::JpegEncoder;
        let (width, height) = (1280u32, 720u32);
        // `BOOTHSOFT_SYNTHETIC_CAMERA=static`: a still scene with sensor-like noise.
        let still = std::env::var_os("BOOTHSOFT_SYNTHETIC_CAMERA").is_some_and(|v| v == "static");
        // `BOOTHSOFT_SYNTHETIC_CAMERA=guests`: two cartoon guests, for screenshots and demos.
        let guests = std::env::var_os("BOOTHSOFT_SYNTHETIC_CAMERA").is_some_and(|v| v == "guests");
        let frames = (0..24).map(|i| {
            let t = if still { 0.0 } else { i as f32 / 24.0 * std::f32::consts::TAU };
            if guests {
                let image = RgbImage::from_fn(width, height, |x, y| image::Rgb(guests_pixel(x as f32, y as f32, t)));
                let mut jpeg = Vec::new();
                JpegEncoder::new_with_quality(&mut jpeg, 88)
                    .encode(image.as_raw(), width, height, image::ExtendedColorType::Rgb8).expect("encode synthetic frame");
                return jpeg;
            }
            let (cx, cy) = (640.0 + 260.0 * t.cos(), 360.0 + 120.0 * (2.0 * t).sin());
            let image = RgbImage::from_fn(width, height, |x, y| {
                let (fx, fy) = (x as f32, y as f32);
                let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
                let noise = if still { ((x.wrapping_mul(7919) ^ y.wrapping_mul(104_729) ^ (i * 31)) % 5) as u8 } else { 0 };
                let base = if d < 150.0 { [236, 190, 160] }
                    else if d < 158.0 { [90, 60, 50] }
                    else { [(120.0 + 80.0 * fy / 720.0) as u8, (150.0 + 40.0 * fx / 1280.0) as u8, 170] };
                image::Rgb(base.map(|c: u8| c.saturating_add(noise)))
            });
            let mut jpeg = Vec::new();
            JpegEncoder::new_with_quality(&mut jpeg, 80)
                .encode(image.as_raw(), width, height, image::ExtendedColorType::Rgb8).expect("encode synthetic frame");
            jpeg
        }).collect();
        Self { frames, next: 0, last: 0 }
    }

    pub fn enabled() -> bool {
        std::env::var_os("BOOTHSOFT_SYNTHETIC_CAMERA").is_some_and(|value| value == "1" || value == "static" || value == "guests")
    }
}

impl Default for SyntheticSource {
    fn default() -> Self { Self::new() }
}

impl FrameSource for SyntheticSource {
    fn read(&mut self, buffer: &mut Vec<u8>, rgba: bool) -> Result<(u32, u32), String> {
        if synthetic_unplugged() { return Err("Synthetic camera unplugged".into()); }
        let jpeg = &self.frames[self.next];
        self.last = self.next;
        self.next = (self.next + 1) % self.frames.len();
        // Same decoder and settings as a real MJPEG webcam.
        let quality = if rgba { crate::mjpeg::Quality::Preview } else { crate::mjpeg::Quality::Photo };
        crate::mjpeg::decode(jpeg, buffer, rgba, quality)
    }

    fn read_luma(&mut self, buffer: &mut Vec<u8>) -> Option<Result<(u32, u32), String>> {
        if synthetic_unplugged() { return Some(Err("Synthetic camera unplugged".into())); }
        let jpeg = &self.frames[self.next];
        self.last = self.next;
        self.next = (self.next + 1) % self.frames.len();
        Some(crate::mjpeg::decode_luma_eighth(jpeg, buffer))
    }

    fn last_jpeg(&self) -> Option<&[u8]> { Some(&self.frames[self.last]) }
}

/// With the preview stopped for this long (maintenance, a sleep screen without
/// presence detection), the source may rest. A review screen is shorter than this.
const IDLE_AFTER: Duration = Duration::from_secs(60);
/// The very same live image for this long: the camera's live view is stuck, reconnect.
const FROZEN_AFTER: Duration = Duration::from_secs(10);

/// Cheap fingerprint of a live frame (one byte in ~1000) and whether it has any detail:
/// a uniform image (black, lens cap) is legitimately identical from frame to frame.
fn frame_fingerprint(raw: &[u8]) -> (u64, bool) {
    let (mut hash, mut low, mut high) = (0xcbf2_9ce4_8422_2325_u64, u8::MAX, 0u8);
    for &byte in raw.iter().step_by(1009) {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        low = low.min(byte);
        high = high.max(byte);
    }
    (hash, high.saturating_sub(low) > 8)
}

/// Prefer a native 720p/30 FPS MJPEG stream: smooth live view, cheap to decode.
/// Fall back when the camera driver does not expose MJPEG.
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
fn open_webcam(index: u32) -> Result<Box<dyn FrameSource>, String> {
    use nokhwa::{
        pixel_format::RgbFormat,
        utils::{CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType},
        Camera,
    };
    let make_camera = |fourcc| Camera::new(
        CameraIndex::Index(index),
        RequestedFormat::new::<RgbFormat>(RequestedFormatType::Closest(
            CameraFormat::new_from(1280, 720, fourcc, 30),
        )),
    );
    make_camera(FrameFormat::MJPEG)
        .or_else(|_| make_camera(FrameFormat::YUYV))
        .or_else(|_| Camera::new(CameraIndex::Index(index),
            RequestedFormat::new::<RgbFormat>(RequestedFormatType::AbsoluteHighestResolution)))
        .map_err(|error| format!("Camera {index}: {error}"))
        .and_then(|mut opened| match opened.open_stream() {
            Ok(()) => Ok(Box::new(DeviceSource(opened, None, None)) as Box<dyn FrameSource>),
            Err(error) => Err(format!("Camera stream: {error}")),
        })
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
fn open_webcam(_index: u32) -> Result<Box<dyn FrameSource>, String> {
    Err("No native camera backend on this platform".into())
}

/// Opens the camera asked for: a provider's device, the synthetic stream, or a webcam.
fn open_source(providers: &[Box<dyn CameraProvider>], provider: &str, index: u32) -> Result<(Box<dyn FrameSource>, String), String> {
    if !provider.is_empty() {
        let found = providers.iter().find(|candidate| candidate.id() == provider)
            .ok_or_else(|| format!("Camera provider '{provider}' is not part of this build"))?;
        let source = found.open(&CameraDevice { index, name: String::new(), provider: provider.to_owned() })?;
        let model = source.status().model;
        let status = if model.is_empty() { format!("Camera {provider} {index} connected") } else { format!("{model} connected") };
        return Ok((source, status));
    }
    if SyntheticSource::enabled() {
        if synthetic_unplugged() { return Err("Synthetic camera unplugged".into()); }
        return Ok((Box::new(SyntheticSource::new()), "Synthetic camera connected".into()));
    }
    open_webcam(index).map(|source| (source, format!("Camera {index} connected")))
}

fn camera_loop(commands: Receiver<CameraCommand>, events: SyncSender<CameraEvent>, preview: PreviewSlot,
               recycled: Receiver<RgbaImage>, wake: WakeUi, providers: Providers, sharpness: Arc<AtomicU32>) {
    #[cfg(target_os = "macos")]
    nokhwa::nokhwa_initialize(|_| {});

    let mut camera: Option<Box<dyn FrameSource>> = None;
    let mut spare: Option<RgbaImage> = None;
    let mut interval = PREVIEW_INTERVAL;
    let mut gate = MotionGate::new();
    let mut sleeping = false;
    let mut presence = PresenceDetector::new();
    const SLEEP_INTERVAL: Duration = Duration::from_millis(250);
    // While live, presence is reported at most every 2 s (it only feeds the idle timer).
    let mut last_presence = Instant::now() - Duration::from_secs(10);
    let mut preview_enabled = true;
    let mut next_preview = Instant::now();
    let mut recorder: Option<SyncSender<RecordFrame>> = None;
    let mut record_dropped = 0u32;
    let mut recorded: Option<(Vec<u8>, Instant)> = None;
    // Guest book: faster live view; a device lost in its video format is not switched again.
    let mut video = false;
    let mut video_refused = false;
    // Self-repair (ROADMAP Z2/B1): the camera asked for, when it was lost, next attempt.
    let mut wanted: Option<(String, u32)> = None;
    let mut lost_since: Option<Instant> = None;
    let mut next_retry = Instant::now();
    let mut read_failures = 0u32;
    let mut last_read_error = String::new();
    // Frozen live view watchdog (off for the simulated cameras, which may be still).
    let frozen_watch = std::env::var_os("BOOTHSOFT_SYNTHETIC_CAMERA").is_none();
    let mut frozen: Option<(u64, Instant)> = None;
    // Rest of the source (`FrameSource::set_idle`) and its keep-alive.
    let mut resting = false;
    let mut idle_at: Option<Instant> = None;
    let mut keep_alive_at: Option<Instant> = None;
    let mut info = SourceStatus::default();
    let mut brightness = 0i8;
    // Maintenance's camera page: settings, measured live view, focus slider.
    let mut tuning = Tuning::new();
    let mut aid = false;
    let mut controls_at: Option<Instant> = None;
    let mut controls = Controls::default();
    let mut lens: Option<(i8, Instant)> = None;
    let mut next_step = Instant::now();
    // Small grey image for presence detection while asleep (reused).
    let mut luma = Vec::new();
    loop {
        // Block when stopped/paused/resting. When previewing, sleep until the next
        // frame is due instead of periodically polling the application state.
        // Camera lost: wake only for the next reconnection attempt.
        let mut deadline = if camera.is_some() && !resting && (preview_enabled || sleeping) { Some(next_preview) }
            else if camera.is_none() && wanted.is_some() && lost_since.is_some() { Some(next_retry) }
            else { None };
        if camera.is_some() {
            for at in [idle_at, keep_alive_at, controls_at, lens.map(|_| next_step)].into_iter().flatten() { deadline = Some(deadline.map_or(at, |d| d.min(at))); }
        }
        let command = match deadline {
            // At 60 FPS the channel's wait is too coarse on Windows (≈ 15 ms steps).
            Some(at) if video && at.saturating_duration_since(Instant::now()) <= VIDEO_INTERVAL => {
                thread::sleep(at.saturating_duration_since(Instant::now()));
                commands.try_recv().map_err(|error| match error {
                    mpsc::TryRecvError::Empty => mpsc::RecvTimeoutError::Timeout,
                    mpsc::TryRecvError::Disconnected => mpsc::RecvTimeoutError::Disconnected,
                })
            }
            Some(at) => commands.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => commands.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
        };
        let mut reopen = None;
        match &command {
            Ok(CameraCommand::Start { provider, index }) => {
                let same = camera.is_some() && wanted.as_ref() == Some(&(provider.clone(), *index));
                wanted = Some((provider.clone(), *index));
                lost_since = None;
                if same {
                    // Already open (kept through maintenance): wake it rather than reconnect.
                    preview_enabled = true;
                    idle_at = None;
                    next_preview = Instant::now();
                    if resting {
                        if let Some(device) = camera.as_mut() { device.set_idle(false); }
                        resting = false;
                    }
                } else {
                    reopen = wanted.clone();
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) if camera.is_none() && lost_since.is_some() && Instant::now() >= next_retry => {
                reopen = wanted.clone();
            }
            _ => {}
        }
        if let Some((provider, index)) = reopen {
            camera = None;
            read_failures = 0;
            (resting, idle_at, keep_alive_at) = (false, None, None);
            if let Ok(mut slot) = preview.lock() { *slot = None; }
            let first_try = lost_since.is_none();
            match open_source(&providers, &provider, index) {
                Ok((mut device, status)) => {
                    if recorder.is_some() { device.keep_jpeg(true); }
                    keep_alive_at = device.keep_alive_interval().map(|every| Instant::now() + every);
                    info = device.status();
                    camera = Some(device);
                    preview_enabled = true;
                    next_preview = Instant::now();
                    if let Some(since) = lost_since.take() {
                        crate::log::info(format!("Camera back after {:.0} s", since.elapsed().as_secs_f32()));
                    }
                    publish_status(&events, CameraEvent::Status(status), &wake);
                    publish_status(&events, CameraEvent::Connected, &wake);
                    publish_status(&events, CameraEvent::Info(info.clone()), &wake);
                    if let Some(device) = camera.as_mut() {
                        publish_status(&events, CameraEvent::Tuned(device.set_tuning(&tuning)), &wake);
                        publish_status(&events, CameraEvent::Brightness(device.set_brightness(brightness)), &wake);
                        controls = device.controls();
                        publish_status(&events, CameraEvent::Controls(controls.clone()), &wake);
                    }
                    lens = None;
                    controls_at = aid.then(|| Instant::now() + CONTROLS_PERIOD);
                }
                Err(error) => {
                    // Only the first failure is reported; later attempts stay silent (no UI wake-up).
                    if first_try {
                        // Same as a camera lost mid-event: pause screen, silent retries.
                        publish_status(&events, CameraEvent::Lost(error.clone()), &wake);
                        crate::log::info(format!("Camera unavailable, retrying: {error}"));
                    }
                    let since = *lost_since.get_or_insert_with(Instant::now);
                    next_retry = Instant::now() + reconnect_delay(since.elapsed());
                }
            }
        }
        match command {
            Ok(CameraCommand::Start { .. }) => {}
            Ok(CameraCommand::Capture) => {
                if let Some(device) = camera.as_mut() {
                    if resting { device.set_idle(false); resting = false; }
                    // Captures get a fresh buffer: they leave for the photo worker.
                    // A missed shot is taken again once, then the live image is used:
                    // a slightly softer photo beats an error screen.
                    let mut result = device.capture();
                    if let Err(error) = &result {
                        crate::log::info(format!("Capture failed ({error}), shooting again"));
                        result = device.capture();
                    }
                    if let Err(error) = &result {
                        crate::log::info(format!("Second capture failed ({error}): the live image becomes the photo"));
                        let mut buffer = Vec::new();
                        if let Ok((width, height)) = device.read(&mut buffer, false) {
                            if let Some(image) = RgbImage::from_raw(width, height, buffer) { result = Ok(Captured::Rgb(image)); }
                        }
                    }
                    match result {
                        Ok(image) => {
                            // Do not decode a second frame in the same iteration.
                            next_preview = Instant::now() + interval;
                            // Capture is never discarded due to preview congestion.
                            if events.send(CameraEvent::Captured(image)).is_err() { break; }
                            wake();
                        }
                        Err(error) => publish_status(&events, CameraEvent::Error(error), &wake),
                    }
                } else {
                    publish_status(&events, CameraEvent::Error("No camera connected".into()), &wake);
                }
            }
            Ok(CameraCommand::SetSleep(enabled)) => {
                sleeping = enabled;
                presence.reset();
                next_preview = Instant::now();
                if let Some(device) = camera.as_mut().filter(|_| !preview_enabled) {
                    // Asleep: a source that can rest does it now (the booth then wakes by touch).
                    if enabled { if !resting { resting = device.set_idle(true); } idle_at = None; }
                    else if !resting { idle_at = Some(Instant::now() + IDLE_AFTER); }
                }
            }
            Ok(CameraCommand::Focus) => {
                if let Some(device) = camera.as_mut() { device.focus(); }
            }
            Ok(CameraCommand::SetBrightness(thirds)) => {
                brightness = thirds.clamp(-9, 9);
                if let Some(device) = camera.as_mut() {
                    publish_status(&events, CameraEvent::Brightness(device.set_brightness(brightness)), &wake);
                }
            }
            Ok(CameraCommand::SetTuning(chosen)) => {
                tuning = chosen;
                if let Some(device) = camera.as_mut() {
                    publish_status(&events, CameraEvent::Tuned(device.set_tuning(&tuning)), &wake);
                    publish_status(&events, CameraEvent::Brightness(device.set_brightness(brightness)), &wake);
                    controls = device.controls();
                    publish_status(&events, CameraEvent::Controls(controls.clone()), &wake);
                }
            }
            Ok(CameraCommand::FocusAid(on)) => {
                aid = on;
                lens = None;
                sharpness.store(0, Ordering::Relaxed);
                // The page starts from nothing: send it the settings even if unchanged.
                controls = Controls::default();
                controls_at = on.then(Instant::now);
            }
            Ok(CameraCommand::Zoom(on)) => {
                if let Some(device) = camera.as_mut().filter(|_| !resting) { device.set_zoom(on); }
            }
            Ok(CameraCommand::DriveLens(step)) => {
                if let Some(device) = camera.as_mut() {
                    publish_status(&events, CameraEvent::Lens(device.drive_lens(step.clamp(-3, 3))), &wake);
                }
            }
            Ok(CameraCommand::LensSpeed(speed)) => {
                if lens.is_none() { next_step = Instant::now(); }
                lens = (speed != 0).then(|| (speed.clamp(-4, 4), Instant::now() + LENS_HOLD));
            }
            Ok(CameraCommand::SetFrameRate(fps)) => {
                interval = Duration::from_millis(1_000 / u64::from(fps.clamp(10, 30)));
            }
            Ok(CameraCommand::SetVideo(enabled)) => {
                video = enabled;
                next_preview = Instant::now();
                if let Some(device) = camera.as_mut().filter(|_| !video_refused) {
                    if let Err(error) = device.set_video(enabled) {
                        crate::log::info(format!("Camera: video format refused ({error})"));
                        video_refused = true;
                    }
                }
            }
            Ok(CameraCommand::SetPreviewEnabled(enabled)) => {
                preview_enabled = enabled;
                gate.reset();
                if enabled {
                    next_preview = Instant::now();
                    idle_at = None;
                    if resting {
                        if let Some(device) = camera.as_mut() { device.set_idle(false); }
                        resting = false;
                    }
                } else {
                    if let Ok(mut slot) = preview.lock() { *slot = None; }
                    if camera.is_some() && !resting && !sleeping { idle_at = Some(Instant::now() + IDLE_AFTER); }
                }
            }
            Ok(CameraCommand::Record(sink)) => {
                if recorder.is_some() && sink.is_none() && record_dropped > 0 {
                    crate::log::info(format!("Guest book: {record_dropped} frame(s) skipped (recorder busy)"));
                }
                record_dropped = 0;
                recorded = None;
                recorder = sink;
                if let Some(device) = camera.as_mut() { device.keep_jpeg(recorder.is_some()); }
            }
            Ok(CameraCommand::Film(message)) => {
                if let Some(device) = camera.as_mut() {
                    match message {
                        Some(message) => {
                            let (reply, wake_ui) = (events.clone(), Arc::clone(&wake));
                            let done: MovieDone = Box::new(move |result| publish_status(&reply, CameraEvent::Movie(result), &wake_ui));
                            if let Err(error) = device.start_movie(&message, done) {
                                publish_status(&events, CameraEvent::Movie(Err(error)), &wake);
                            }
                        }
                        None => device.stop_movie(),
                    }
                }
            }
            Ok(CameraCommand::Stop) => {
                camera = None;
                recorder = None;
                wanted = None;
                lost_since = None;
                (resting, idle_at, keep_alive_at) = (false, None, None);
                if let Ok(mut slot) = preview.lock() { *slot = None; }
                publish_status(&events, CameraEvent::Status("Camera stopped".into()), &wake);
            }
            Ok(CameraCommand::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if let Some(device) = camera.as_mut() {
            let now = Instant::now();
            if idle_at.is_some_and(|at| now >= at) {
                idle_at = None;
                resting = device.set_idle(true);
            }
            if lens.is_some_and(|(_, until)| now >= until) { lens = None; }
            if let Some((speed, _)) = lens.filter(|_| now >= next_step) {
                let (step, pause) = lens_pace(speed);
                let moved = device.drive_lens(step);
                // Refused (end of the lens, switch on MF): said once, until the slider moves again.
                if moved.is_err() { lens = None; }
                publish_status(&events, CameraEvent::Lens(moved), &wake);
                next_step = Instant::now() + pause;
            }
            if controls_at.is_some_and(|at| now >= at) {
                let seen = device.controls();
                if seen != controls {
                    controls = seen;
                    publish_status(&events, CameraEvent::Controls(controls.clone()), &wake);
                }
                controls_at = aid.then(|| Instant::now() + CONTROLS_PERIOD);
            }
            if keep_alive_at.is_some_and(|at| now >= at) {
                device.keep_alive();
                keep_alive_at = device.keep_alive_interval().map(|every| now + every);
                let status = device.status();
                if status != info {
                    info = status;
                    publish_status(&events, CameraEvent::Info(info.clone()), &wake);
                }
            }
        }
        if let Some(device) = camera.as_mut().filter(|_| sleeping && !preview_enabled && !resting && Instant::now() >= next_preview) {
            // Asleep: 4 looks per second, nothing displayed. A JPEG source is read as a
            // tiny grey image (a tenth of a decode); others decode into a reused buffer.
            let result = match device.read_luma(&mut luma) {
                Some(result) => result.map(|(width, height)| presence.observe_luma(width, height, &luma, Instant::now())),
                None => {
                    let buffer = spare.take().map(RgbaImage::into_raw).unwrap_or_default();
                    read_preview(device.as_mut(), buffer).map(|frame| {
                        let seen = presence.observe(&frame, Instant::now());
                        spare = Some(frame);
                        seen
                    })
                }
            };
            match result {
                Ok(seen) => {
                    read_failures = 0;
                    if seen { publish_status(&events, CameraEvent::Motion, &wake); }
                }
                Err(error) => { read_failures += 1; last_read_error = error; }
            }
            next_preview = (next_preview + SLEEP_INTERVAL).max(Instant::now());
        }
        if let Some(device) = camera.as_mut().filter(|_| preview_enabled && !resting && Instant::now() >= next_preview) {
            // Reuse a buffer the UI has finished displaying, if one came back.
            let buffer = spare.take().or_else(|| recycled.try_iter().last())
                .map(RgbaImage::into_raw).unwrap_or_default();
            let result = read_preview(device.as_mut(), buffer);
            match &result { Ok(_) => read_failures = 0, Err(error) => { read_failures += 1; last_read_error.clone_from(error); } }
            if let Ok(frame) = result {
                let now = Instant::now();
                // Frozen live view: the same detailed picture for 10 s (sensor noise
                // always changes a real one) → treated as a lost camera, reconnected.
                if frozen_watch {
                    let (print, detailed) = frame_fingerprint(frame.as_raw());
                    match frozen {
                        Some((same, since)) if same == print && detailed => {
                            if now.duration_since(since) >= FROZEN_AFTER {
                                read_failures = LOST_AFTER_FAILURES;
                                last_read_error = "live view frozen".into();
                                frozen = None;
                            }
                        }
                        _ => frozen = Some((print, now)),
                    }
                }
                if let Some(sink) = recorder.as_ref() {
                    // Every frame is recorded, moving or not (no motion gate).
                    // Read faster than the camera delivers, the same image comes twice: kept
                    // once, unless the camera stalls (the message then keeps its length).
                    let repeated = recorded.as_ref().is_some_and(|(last, at)| now.duration_since(*at) < Duration::from_millis(100)
                        && device.last_jpeg() == Some(last.as_slice()));
                    if let Some(jpeg) = (!repeated).then(|| record_jpeg(device.as_ref(), &frame)).flatten() {
                        let (kept, at) = recorded.get_or_insert_with(|| (Vec::new(), now));
                        kept.clear();
                        kept.extend_from_slice(&jpeg);
                        *at = now;
                        let item = RecordFrame { jpeg, width: frame.width(), height: frame.height(), at: now };
                        match sink.try_send(item) {
                            Ok(()) => {}
                            Err(mpsc::TrySendError::Full(_)) => record_dropped += 1,
                            Err(mpsc::TrySendError::Disconnected(_)) => recorder = None,
                        }
                    }
                }
                if presence.observe(&frame, now) && now.duration_since(last_presence) >= Duration::from_secs(2) {
                    last_presence = now;
                    publish_status(&events, CameraEvent::Motion, &wake);
                }
                if aid { sharpness.store(frame_sharpness(&frame).to_bits(), Ordering::Relaxed); }
                // A change of focus hardly moves the gate's averages: with the aid on, show everything.
                if aid || gate.should_show(&frame, now) {
                    // Full sensor resolution goes to the GPU, which scales for free.
                    spare = publish_preview(&preview, frame, &wake);
                } else {
                    // Nothing moved: no redraw; the buffer is reused for the next decode.
                    spare = Some(frame);
                }
            }
            // Schedule from the previous deadline, not from "now": decode time
            // must not stretch the period (30 fps stays 30 fps, not 27).
            next_preview = (next_preview + if video { VIDEO_INTERVAL } else { interval }).max(Instant::now());
        }
        if camera.is_some() && read_failures >= LOST_AFTER_FAILURES {
            // The camera stopped answering: drop it and reconnect in the background.
            crate::log::info(format!("Camera lost ({last_read_error}); reconnecting"));
            camera = None;
            video_refused |= video;
            video = false;
            read_failures = 0;
            (resting, idle_at, keep_alive_at) = (false, None, None);
            if let Ok(mut slot) = preview.lock() { *slot = None; }
            let now = Instant::now();
            lost_since = Some(now);
            next_retry = now + reconnect_delay(Duration::ZERO);
            publish_status(&events, CameraEvent::Lost(last_read_error.clone()), &wake);
        }
    }
}

pub fn demo_frame() -> RgbImage {
    let (width, height) = (1280, 960);
    RgbImage::from_fn(width, height, |x, y| {
        let wave = (x as f32 / 120.0).sin() * 22.0;
        if y < 650 { image::Rgb([232, 238, 221]) }
        else if (y as f32) < 740.0 + wave { image::Rgb([157, 184, 145]) }
        else { image::Rgb([54, 91, 66]) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_preview_replaces_older_frame() {
        let slot = Arc::new(Mutex::new(None));
        let wake: WakeUi = Arc::new(|| {});
        assert!(publish_preview(&slot, RgbaImage::from_pixel(1, 1, image::Rgba([1, 0, 0, 255])), &wake).is_none());
        let replaced = publish_preview(&slot, RgbaImage::from_pixel(1, 1, image::Rgba([2, 0, 0, 255])), &wake);
        assert_eq!(replaced.expect("older frame is handed back for reuse").get_pixel(0, 0)[0], 1);
        let frame = slot.lock().unwrap().take().unwrap();
        assert_eq!(frame.get_pixel(0, 0)[0], 2);
        assert!(slot.lock().unwrap().is_none());
    }

    #[test]
    fn preview_budget_is_bounded() {
        assert!(PREVIEW_INTERVAL >= Duration::from_millis(33));
        const { assert!(PREVIEW_WIDTH <= 1280) };
    }

    #[test]
    fn the_guest_book_prefers_60_fps_then_the_size() {
        let both = [(1920, 1080, 30), (1280, 720, 60), (1280, 720, 30), (640, 480, 60), (1280, 960, 60)];
        assert_eq!(best_video_format(&both), Some((1280, 720, 60)));
        assert_eq!(best_video_format(&[(1280, 720, 60), (1920, 1080, 60), (3840, 2160, 60)]), Some((1920, 1080, 60)));
        assert_eq!(best_video_format(&[(1280, 720, 30), (1920, 1080, 30)]), Some((1920, 1080, 30)));
        assert_eq!(best_video_format(&[(640, 480, 30), (1920, 1080, 5)]), None);
    }

    /// Frames recorded in one second, and how many of them differ from the one before.
    fn record_a_second(per_image: usize) -> usize {
        struct Repeating(SyntheticSource, usize, usize);
        impl FrameSource for Repeating {
            fn read(&mut self, buffer: &mut Vec<u8>, rgba: bool) -> Result<(u32, u32), String> {
                self.1 += 1;
                if !self.1.is_multiple_of(self.2) { self.0.next = self.0.last; }
                self.0.read(buffer, rgba)
            }
            fn last_jpeg(&self) -> Option<&[u8]> { self.0.last_jpeg() }
        }
        struct Provider(usize);
        impl CameraProvider for Provider {
            fn id(&self) -> &'static str { "test-video" }
            fn detect(&self) -> Vec<CameraDevice> { Vec::new() }
            fn open(&self, _device: &CameraDevice) -> Result<Box<dyn FrameSource>, String> { Ok(Box::new(Repeating(SyntheticSource::new(), 0, self.0))) }
        }
        let worker = CameraWorker::new(Arc::new(|| {}), Arc::new(vec![Box::new(Provider(per_image))]));
        worker.send(CameraCommand::Start { provider: "test-video".into(), index: 0 });
        worker.send(CameraCommand::SetVideo(true));
        while !matches!(worker.rx.recv_timeout(Duration::from_secs(20)).expect("camera opened"), CameraEvent::Connected) {}
        let (sink, frames) = mpsc::sync_channel(200);
        worker.send(CameraCommand::Record(Some(sink)));
        let first = frames.recv_timeout(Duration::from_secs(5)).expect("a frame");
        let (mut count, mut last) = (1, first.jpeg);
        while let Ok(frame) = frames.recv_timeout(Duration::from_secs(1)) {
            if frame.at.duration_since(first.at) >= Duration::from_secs(1) { break; }
            assert!(frame.jpeg != last, "the same image is not recorded twice");
            last = frame.jpeg;
            count += 1;
        }
        count
    }

    #[test]
    fn guest_book_records_above_30_fps_without_repeats() {
        // Loose bounds: test machines are slow and shared. 60 and 30 are expected.
        let full = record_a_second(1);
        assert!((36..=62).contains(&full), "{full} images in a second");
        let half = record_a_second(2);
        assert!((18..=32).contains(&half), "a 30 FPS camera read at 60: {half} images in a second");
    }

    #[test]
    fn motion_gate_skips_still_frames_and_shows_motion_at_once() {
        let mut gate = MotionGate::new();
        let t0 = Instant::now();
        let still = RgbaImage::from_fn(320, 180, |x, y| image::Rgba([(x % 200) as u8, (y % 150) as u8, 90, 255]));
        assert!(gate.should_show(&still, t0), "first frame is always shown");
        // Sensor-like noise of +-2 levels is not motion.
        let noisy = RgbaImage::from_fn(320, 180, |x, y| {
            let p = still.get_pixel(x, y).0;
            image::Rgba([p[0].saturating_add(((x + y) % 3) as u8), p[1], p[2], 255])
        });
        assert!(!gate.should_show(&noisy, t0 + Duration::from_millis(33)));
        // A hand entering one corner (one cell) is motion.
        let mut moved = still.clone();
        for y in 0..20 { for x in 0..20 { moved.put_pixel(x, y, image::Rgba([255, 255, 255, 255])); } }
        assert!(gate.should_show(&moved, t0 + Duration::from_millis(66)));
        // Keep-alive refresh even when still.
        assert!(!gate.should_show(&moved, t0 + Duration::from_millis(99)));
        assert!(gate.should_show(&moved, t0 + Duration::from_millis(66) + MotionGate::KEEP_ALIVE));
    }

    #[test]
    fn presence_needs_a_large_change_on_two_samples() {
        let mut detector = PresenceDetector::new();
        let t0 = Instant::now();
        let empty = RgbaImage::from_pixel(320, 180, image::Rgba([90, 90, 90, 255]));
        assert!(!detector.observe(&empty, t0));
        // Small change (one cell): nobody there.
        let mut small = empty.clone();
        for y in 0..20 { for x in 0..20 { small.put_pixel(x, y, image::Rgba([255, 255, 255, 255])); } }
        assert!(!detector.observe(&small, t0 + Duration::from_millis(250)));
        assert!(!detector.observe(&small, t0 + Duration::from_millis(500)));
        // A person-sized change must persist for two samples.
        let mut person = empty.clone();
        for y in 40..180 { for x in 100..200 { person.put_pixel(x, y, image::Rgba([200, 160, 140, 255])); } }
        assert!(!detector.observe(&person, t0 + Duration::from_millis(750)));
        assert!(detector.observe(&person, t0 + Duration::from_millis(1000)));
    }

    /// The contract an operator's private camera relies on (`docs/EXTENSIONS.md`):
    /// a provider is listed first, opened by its identifier, and its source drives
    /// live view, photo (the device's own JPEG), rest and keep-alive.
    #[test]
    fn a_provider_camera_goes_through_the_whole_camera_thread() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static IDLE_CALLS: AtomicU32 = AtomicU32::new(0);
        static KEPT_ALIVE: AtomicU32 = AtomicU32::new(0);
        struct Tethered(SyntheticSource);
        impl FrameSource for Tethered {
            fn read(&mut self, buffer: &mut Vec<u8>, rgba: bool) -> Result<(u32, u32), String> { self.0.read(buffer, rgba) }
            fn capture(&mut self) -> Result<Captured, String> { Ok(Captured::Jpeg(self.0.frames[0].clone())) }
            fn set_idle(&mut self, idle: bool) -> bool { IDLE_CALLS.fetch_add(1, Ordering::Relaxed); idle }
            fn keep_alive_interval(&self) -> Option<Duration> { Some(Duration::from_millis(150)) }
            fn keep_alive(&mut self) { KEPT_ALIVE.fetch_add(1, Ordering::Relaxed); }
            fn status(&self) -> SourceStatus {
                SourceStatus { model: "Test reflex".into(), power: if KEPT_ALIVE.load(Ordering::Relaxed) == 0 { Power::Mains } else { Power::Battery(40) }, photo_size: Some((1280, 720)) }
            }
        }
        struct Provider;
        impl CameraProvider for Provider {
            fn id(&self) -> &'static str { "test-tethered" }
            fn detect(&self) -> Vec<CameraDevice> { vec![CameraDevice { index: 0, name: "Test reflex".into(), provider: String::new() }] }
            fn open(&self, device: &CameraDevice) -> Result<Box<dyn FrameSource>, String> {
                if device.index == 0 { Ok(Box::new(Tethered(SyntheticSource::new()))) } else { Err("not plugged".into()) }
            }
        }
        let providers: Providers = Arc::new(vec![Box::new(Provider)]);
        // Listed first, tagged with its provider, whatever the webcams (or their error).
        let listed = list_cameras(&providers).expect("a provider camera is enough");
        assert_eq!(listed[0], CameraDevice { index: 0, name: "Test reflex".into(), provider: "test-tethered".into() });

        let worker = CameraWorker::new(Arc::new(|| {}), Arc::clone(&providers));
        let wait = |want: &dyn Fn(&CameraEvent) -> bool| -> CameraEvent {
            let until = Instant::now() + Duration::from_secs(20);
            loop {
                let event = worker.rx.recv_timeout(until.saturating_duration_since(Instant::now())).expect("camera event in time");
                if want(&event) { return event; }
            }
        };
        worker.send(CameraCommand::Start { provider: "test-tethered".into(), index: 0 });
        let CameraEvent::Info(info) = wait(&|e| matches!(e, CameraEvent::Info(_))) else { unreachable!() };
        assert_eq!((info.model.as_str(), info.power, info.photo_size), ("Test reflex", Power::Mains, Some((1280, 720))));
        // Live view frames arrive.
        let until = Instant::now() + Duration::from_secs(5);
        while worker.take_preview().is_none() { assert!(Instant::now() < until, "no live frame"); thread::sleep(Duration::from_millis(10)); }
        // The photo is the device's own file.
        worker.send(CameraCommand::Capture);
        let CameraEvent::Captured(Captured::Jpeg(file)) = wait(&|e| matches!(e, CameraEvent::Captured(_))) else { panic!("expected the device's JPEG") };
        assert!(file.starts_with(&[0xFF, 0xD8]));
        // Keep-alive runs and a changed status is reported.
        let CameraEvent::Info(info) = wait(&|e| matches!(e, CameraEvent::Info(_))) else { unreachable!() };
        assert_eq!(info.power, Power::Battery(40));
        // Asleep with presence detection: the source is asked to rest at once, and
        // since it does, no frame is read; waking it ends the rest.
        worker.send(CameraCommand::SetPreviewEnabled(false));
        worker.send(CameraCommand::SetSleep(true));
        thread::sleep(Duration::from_millis(300));
        assert_eq!(IDLE_CALLS.load(Ordering::Relaxed), 1, "asked to rest once");
        assert!(worker.take_preview().is_none());
        worker.send(CameraCommand::SetSleep(false));
        worker.send(CameraCommand::SetPreviewEnabled(true));
        let until = Instant::now() + Duration::from_secs(5);
        while worker.take_preview().is_none() { assert!(Instant::now() < until, "no live frame after waking"); thread::sleep(Duration::from_millis(10)); }
        assert_eq!(IDLE_CALLS.load(Ordering::Relaxed), 2, "woken once");
        // An unknown provider is a clear, retried error (never a crash).
        worker.send(CameraCommand::Start { provider: "absent".into(), index: 0 });
        let CameraEvent::Lost(error) = wait(&|e| matches!(e, CameraEvent::Lost(_))) else { unreachable!() };
        assert!(error.contains("absent"), "{error}");
    }

    #[test]
    fn a_frozen_frame_is_recognised_but_not_a_black_one() {
        let detailed: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let (a, detail_a) = frame_fingerprint(&detailed);
        assert!(detail_a);
        assert_eq!(frame_fingerprint(&detailed).0, a, "same image, same fingerprint");
        let mut noisy = detailed.clone();
        noisy[1009 * 5] ^= 1;
        assert_ne!(frame_fingerprint(&noisy).0, a, "sensor noise changes it");
        assert!(!frame_fingerprint(&vec![0u8; 200_000]).1, "a black image is not 'frozen'");
    }

    #[test]
    fn asleep_presence_works_on_the_small_grey_image() {
        let mut detector = PresenceDetector::new();
        let t0 = Instant::now();
        let (w, h) = (160u32, 90u32);
        let empty = vec![90u8; (w * h) as usize];
        assert!(!detector.observe_luma(w, h, &empty, t0));
        let mut person = empty.clone();
        for y in 20..90 { for x in 50..100 { person[(y * w + x) as usize] = 190; } }
        assert!(!detector.observe_luma(w, h, &person, t0 + Duration::from_millis(250)));
        assert!(detector.observe_luma(w, h, &person, t0 + Duration::from_millis(500)));
        // Too small or truncated images are ignored.
        assert!(!detector.observe_luma(8, 4, &[0; 32], t0));
        assert!(!detector.observe_luma(w, h, &empty[..100], t0));
        // The synthetic stream offers the cheap path.
        let mut source = SyntheticSource::new();
        let mut luma = Vec::new();
        assert_eq!(source.read_luma(&mut luma).unwrap().unwrap(), (160, 90));
        assert_eq!(luma.len(), 160 * 90);
    }

    #[test]
    fn synthetic_source_decodes_into_reused_buffer() {
        let mut source = SyntheticSource::new();
        let mut buffer = Vec::new();
        let (w, h) = source.read(&mut buffer, true).expect("first frame");
        assert_eq!((w, h), (1280, 720));
        assert_eq!(buffer.len(), 1280 * 720 * 4);
        let capacity = buffer.capacity();
        let pointer = buffer.as_ptr();
        source.read(&mut buffer, true).expect("second frame");
        assert_eq!((buffer.capacity(), buffer.as_ptr()), (capacity, pointer), "no reallocation in steady state");
    }
}
