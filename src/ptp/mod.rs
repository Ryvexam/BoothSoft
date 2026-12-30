// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Nikon and Sony Alpha cameras over USB (`docs/NIKON_SONY.md`), without any maker's kit.
//!
//! Both speak PTP (ISO 15740), the standard photo protocol, plus their own operations. On
//! Windows the system's own driver carries them (`wpd.rs`): nothing to install, nothing
//! under a maker's licence in this repository. The operation and property numbers are
//! those published by the libgphoto2 project; the code is ours.
//!
//! * `mod.rs`: the protocol, the provider, and everything the two brands share
//! * `nikon.rs`, `sony.rs`: what differs (live view, shutter, focus, property codes)
//! * `sim.rs`: simulated cameras, for the tests and `BOOTHSOFT_SIMULATED_PTP=nikon,sony`
//!
//! `BOOTHSOFT_PTP_SIZE=keep` leaves the photo size chosen on the camera.

mod nikon;
mod sim;
mod sony;
#[cfg(windows)]
mod wpd;

use crate::{
    camera::{CameraDevice, CameraProvider, Captured, Control, ControlState, Controls, FrameSource, Power, SourceStatus, Tuning},
    tr,
};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

pub const PROVIDER_ID: &str = "nikon-sony";

/// The provider to hand to `crate::app::run`.
pub fn provider() -> Box<dyn CameraProvider> { Box::new(Provider) }

struct Provider;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Maker { Nikon, Sony }

impl Maker {
    fn name(self) -> &'static str { match self { Self::Nikon => "Nikon", Self::Sony => "Sony" } }
}

impl CameraProvider for Provider {
    fn id(&self) -> &'static str { PROVIDER_ID }

    fn detect(&self) -> Vec<CameraDevice> {
        plugged().into_iter().enumerate()
            .map(|(index, found)| CameraDevice { index: index as u32, name: found.label(), provider: PROVIDER_ID.into() })
            .collect()
    }

    fn open(&self, device: &CameraDevice) -> Result<Box<dyn FrameSource>, String> {
        let found = plugged().into_iter().nth(device.index as usize).ok_or("Nikon / Sony camera not connected")?;
        let source = Source::open(found.maker, connect(&found)?)?;
        crate::log::info(format!("{}: {} connected ({:?}, photo {:?})", found.maker.name(), source.status.model, source.status.power, source.status.photo_size));
        Ok(Box::new(source))
    }
}

/// A camera seen on the USB bus, not opened yet.
struct Found { maker: Maker, name: String, path: String }

impl Found {
    fn label(&self) -> String {
        let brand = self.maker.name();
        if self.name.to_lowercase().starts_with(&brand.to_lowercase()) { self.name.clone() } else { format!("{brand} {}", self.name).trim().to_owned() }
    }
}

fn plugged() -> Vec<Found> {
    if let Some(simulated) = sim::requested() { return simulated; }
    #[cfg(windows)]
    { wpd::list().unwrap_or_else(|error| { crate::log::info(format!("Nikon / Sony search: {error}")); Vec::new() }) }
    #[cfg(not(windows))]
    Vec::new()
}

fn connect(found: &Found) -> Result<Box<dyn Link>, String> {
    if sim::requested().is_some() { return Ok(sim::connect(found.maker)); }
    #[cfg(windows)]
    { wpd::Wpd::open(&found.path).map(|link| Box::new(link) as Box<dyn Link>) }
    #[cfg(not(windows))]
    Err(format!("{}: only on Windows", found.path))
}

// ───────────────────────────── protocol ─────────────────────────────

const OK: u16 = 0x2001;
const ACCESS_DENIED: u16 = 0x200F;
const INVALID_HANDLE: u16 = 0x2009;
const DEVICE_BUSY: u16 = 0x2019;

const GET_DEVICE_INFO: u16 = 0x1001;
const GET_OBJECT_INFO: u16 = 0x1008;
const GET_OBJECT: u16 = 0x1009;
const DELETE_OBJECT: u16 = 0x100B;

/// Data phase of an operation.
enum Data<'a> { None, Send(&'a [u8]), Receive(&'a mut Vec<u8>) }

/// Carries one operation to the camera and brings back its response code.
/// `Err`: the camera could not be reached (as opposed to "it answered no").
trait Link {
    fn run(&mut self, operation: u16, params: &[u32], data: Data<'_>) -> Result<u16, String>;
}

struct Ptp {
    link: Box<dyn Link>,
    model: String,
    operations: BTreeSet<u16>,
}

impl Ptp {
    fn new(link: Box<dyn Link>) -> Result<Self, String> {
        let mut ptp = Self { link, model: String::new(), operations: BTreeSet::new() };
        let mut data = Vec::new();
        ptp.expect(GET_DEVICE_INFO, &[], Data::Receive(&mut data))?;
        let (operations, model) = device_info(&data).ok_or("unreadable device information")?;
        (ptp.operations, ptp.model) = (operations, model);
        Ok(ptp)
    }

    fn has(&self, operation: u16) -> bool { self.operations.contains(&operation) }
    fn run(&mut self, operation: u16, params: &[u32]) -> Result<u16, String> { self.link.run(operation, params, Data::None) }
    fn read(&mut self, operation: u16, params: &[u32], out: &mut Vec<u8>) -> Result<u16, String> {
        out.clear();
        self.link.run(operation, params, Data::Receive(out))
    }

    /// For operations that must succeed.
    fn expect(&mut self, operation: u16, params: &[u32], data: Data<'_>) -> Result<(), String> {
        match self.link.run(operation, params, data)? {
            OK => Ok(()),
            code => Err(format!("operation 0x{operation:04X}: {}", response_text(code))),
        }
    }
}

/// Short English name of a refusal, for the log and the status line.
fn response_text(code: u16) -> String {
    let name = match code {
        0x2002 => "general error",
        0x2005 => "not supported",
        INVALID_HANDLE => "no such file",
        0x200A => "unknown setting",
        0x200C => "memory card full",
        0x200E => "memory card locked",
        ACCESS_DENIED => "refused by the camera",
        0x2013 => "no memory card",
        DEVICE_BUSY => "camera busy",
        0x201B | 0x201C => "value not accepted",
        0xA002 => "focus failed",
        0xA004 => "not possible in this mode",
        0xA00B => "live view off",
        _ => "error",
    };
    format!("{name} (0x{code:04X})")
}

/// Reads little-endian PTP values; every method answers `None` past the end.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn number(&mut self, bytes: usize) -> Option<u64> {
        let (head, tail) = self.0.split_at_checked(bytes)?;
        self.0 = tail;
        Some(head.iter().rev().fold(0, |value, &byte| value << 8 | u64::from(byte)))
    }
    fn u8(&mut self) -> Option<u8> { self.number(1).map(|v| v as u8) }
    fn u16(&mut self) -> Option<u16> { self.number(2).map(|v| v as u16) }
    fn u32(&mut self) -> Option<u32> { self.number(4).map(|v| v as u32) }
    fn text(&mut self) -> Option<String> {
        let count = self.u8()?;
        let units = (0..count).map(|_| self.u16()).collect::<Option<Vec<_>>>()?;
        Some(String::from_utf16_lossy(&units).trim_end_matches('\0').trim().to_owned())
    }
    fn codes(&mut self) -> Option<Vec<u16>> {
        let count = self.u32()?;
        (0..count).map(|_| self.u16()).collect()
    }
    /// A property's value of PTP type `kind`; lists and 128-bit numbers are skipped over.
    fn value(&mut self, kind: u16) -> Option<Value> {
        let signed = kind & 1 == 1;
        Some(Value::Number(match kind {
            0xFFFF => return self.text().map(Value::Text),
            1 | 2 => { let v = self.number(1)?; if signed { i64::from(v as u8 as i8) } else { v as i64 } }
            3 | 4 => { let v = self.number(2)?; if signed { i64::from(v as u16 as i16) } else { v as i64 } }
            5 | 6 => { let v = self.number(4)?; if signed { i64::from(v as u32 as i32) } else { v as i64 } }
            7 | 8 => self.number(8)? as i64,
            9 | 10 => { self.number(8)?; self.number(8)?; 0 }
            0x4001..=0x400A => { let count = self.u32()?; for _ in 0..count { self.value(kind & 0xF)?; } 0 }
            _ => return None,
        }))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Value { Number(i64), Text(String) }

impl Value {
    fn number(&self) -> i64 { if let Self::Number(v) = self { *v } else { 0 } }
    fn pack(&self, kind: u16) -> Vec<u8> {
        match self {
            Self::Number(value) => {
                let bytes = match kind { 1 | 2 => 1, 3 | 4 => 2, 5 | 6 => 4, _ => 8 };
                value.to_le_bytes()[..bytes].to_vec()
            }
            Self::Text(text) => {
                let units: Vec<u16> = text.encode_utf16().take(254).chain([0]).collect();
                std::iter::once(units.len() as u8).chain(units.iter().flat_map(|unit| unit.to_le_bytes())).collect()
            }
        }
    }
}

/// Operations the camera supports, and its model.
fn device_info(data: &[u8]) -> Option<(BTreeSet<u16>, String)> {
    let mut r = Reader(data);
    r.number(8)?; // versions, maker's extension
    r.text()?;
    r.u16()?;
    let operations = r.codes()?.into_iter().collect();
    for _ in 0..4 { r.codes()?; } // events, properties, capture and image formats
    r.text()?; // maker
    Some((operations, r.text()?))
}

/// A setting of the camera: its value now, and those it accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Prop { kind: u16, value: Value, choices: Vec<Value>, range: Option<(i64, i64, i64)> }

impl Prop {
    /// The part that follows the header (standard and Sony descriptions only differ there).
    fn parse(r: &mut Reader<'_>, kind: u16) -> Option<Self> {
        r.value(kind)?; // factory default
        let mut prop = Self { kind, value: r.value(kind)?, choices: Vec::new(), range: None };
        match r.u8()? {
            1 => prop.range = Some((r.value(kind)?.number(), r.value(kind)?.number(), r.value(kind)?.number())),
            2 => prop.choices = Self::list(r, kind)?,
            _ => {}
        }
        Some(prop)
    }
    fn list(r: &mut Reader<'_>, kind: u16) -> Option<Vec<Value>> {
        let count = r.u16()?;
        (0..count).map(|_| r.value(kind)).collect()
    }
    fn number(&self) -> i64 { self.value.number() }
    fn numbers(&self) -> impl Iterator<Item = i64> + '_ { self.choices.iter().map(Value::number) }
}

/// The JPEG inside a live-view answer: both makers put their own header before it.
fn jpeg_start(data: &[u8]) -> Option<usize> {
    // Sony begins with the picture's offset; its header may itself contain FF D8.
    let offset = data.get(..4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let starts = |at: usize| data.get(at..at.saturating_add(3)) == Some(&[0xFF, 0xD8, 0xFF]);
    offset.filter(|&at| starts(at)).or_else(|| (0..data.len()).find(|&at| starts(at)))
}

/// Size written in a JPEG's frame header.
fn jpeg_size(jpeg: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        let segment = jpeg.get(at..at + 9)?;
        if segment[0] != 0xFF { return None; }
        let word = |i: usize| u32::from(segment[i]) << 8 | u32::from(segment[i + 1]);
        if matches!(segment[1], 0xC0..=0xCF) && !matches!(segment[1], 0xC4 | 0xC8 | 0xCC) { return Some((word(7), word(5))); }
        at += 2 + word(2) as usize;
    }
}

/// `(numerator, denominator)` packed in 32 bits: the shutter speed of both makers.
/// Bulb and the like have no duration.
fn seconds(code: u32) -> Option<f64> {
    let (n, d) = (code >> 16, code & 0xFFFF);
    (n != 0 && d != 0 && n != 0xFFFF).then(|| f64::from(n) / f64::from(d))
}

fn shutter_label(code: u32) -> Option<String> {
    let s = seconds(code)?;
    Some(if s < 0.29 { format!("1/{:.0} s", 1.0 / s) } else { format!("{} s", (s * 10.0).round() / 10.0) })
}

/// Choice of `options` closest to a shutter speed of `wanted` seconds, in stops.
fn nearest_shutter(options: &[u32], wanted: f64) -> Option<u32> {
    let gap = |code: u32| seconds(code).map(|s| (s / wanted).log2().abs());
    options.iter().copied().filter(|&c| gap(c).is_some())
        .min_by(|&a, &b| gap(a).unwrap_or(99.0).total_cmp(&gap(b).unwrap_or(99.0)))
}

// ───────────────────────────── the camera ─────────────────────────────

/// What a live-view request gave.
enum Live {
    /// The answer holds a picture that starts there.
    Frame(usize),
    /// Nothing yet (just switched on, busy): ask again soon.
    Wait,
}

/// ISO code BoothSoft uses for "automatic", whatever the maker's.
const ISO_AUTO: u32 = 0;

/// What differs between the makers. `ptp` is the open camera.
trait Body {
    /// Reads the settings again (a maker that gives them one by one has nothing to do).
    fn refresh(&mut self, _ptp: &mut Ptp) -> Result<(), String> { Ok(()) }
    fn prop(&mut self, ptp: &mut Ptp, code: u16) -> Option<Prop>;
    fn set(&mut self, ptp: &mut Ptp, code: u16, value: Value) -> Result<(), String>;
    /// Property behind each control (`None`: not offered).
    fn property(&self, control: Control) -> Option<u16>;
    /// Label of a value of `control`; `None` for one BoothSoft does not offer.
    fn label(&self, control: Control, code: u32) -> Option<String>;
    /// Value that means "back to normal".
    fn normal(&self, control: Control) -> Option<u32>;
    /// ISO now, and the values it accepts, automatic included.
    fn iso(&mut self, ptp: &mut Ptp) -> Option<(u32, Vec<u32>)>;
    fn set_iso(&mut self, ptp: &mut Ptp, iso: u32) -> Result<(), String>;

    fn live(&mut self, ptp: &mut Ptp, out: &mut Vec<u8>) -> Result<Live, String>;
    /// Switches the live view off or on; `false`: this maker's always runs.
    fn rest(&mut self, _ptp: &mut Ptp, _idle: bool) -> bool { false }
    fn capture(&mut self, ptp: &mut Ptp) -> Result<Vec<u8>, String>;
    fn focus(&mut self, ptp: &mut Ptp) -> Result<(), String>;
    /// Called between two live frames: lets go of the focus when it had its time.
    fn tick(&mut self, _ptp: &mut Ptp) {}
    fn drive_lens(&mut self, ptp: &mut Ptp, step: i8) -> Result<(), String>;
    fn zoom(&mut self, _ptp: &mut Ptp, _on: bool) {}
    fn can_zoom(&mut self, _ptp: &mut Ptp) -> bool { false }
    fn power(&mut self, ptp: &mut Ptp) -> Power;
    /// Gives the camera back to its owner.
    fn close(&mut self, ptp: &mut Ptp);
}

/// Exposure mode (`ExposureProgramMode`), the same first values for both makers.
const EXPOSURE_MODE: u16 = 0x500E;
const MODE_M: u32 = 1;
const MODE_P: u32 = 2;
const MODE_A: u32 = 3;
const MODE_S: u32 = 4;
const EXPOSURE_BIAS: u16 = 0x5010;
const WHITE_BALANCE_AUTO: u32 = 2;

fn white_balance_label(code: u32) -> Option<String> {
    Some(match code {
        WHITE_BALANCE_AUTO => "Auto",
        4 => tr!(fr: "Lumière du jour", en: "Daylight"),
        5 => tr!(fr: "Néons (fluorescent)", en: "Fluorescent"),
        6 => tr!(fr: "Ampoules (tungstène)", en: "Bulbs (tungsten)"),
        7 => "Flash",
        0x8010 => tr!(fr: "Nuageux", en: "Cloudy"),
        0x8011 => tr!(fr: "Ombre", en: "Shade"),
        _ => return None,
    }.into())
}

/// The dial position allows this control.
fn adjustable(control: Control, mode: u32) -> bool {
    match control {
        Control::Shutter => matches!(mode, MODE_M | MODE_S),
        Control::Aperture => matches!(mode, MODE_M | MODE_A),
        _ => matches!(mode, MODE_M | MODE_P | MODE_A | MODE_S),
    }
}

/// Live view not ready (just switched on, or busy with a photo): wait this long.
const NOT_READY_PATIENCE: Duration = Duration::from_millis(2_500);
/// Longest wait for a photo: shorter than the kiosk's own (8 s).
const PHOTO_DEADLINE: Duration = Duration::from_secs(7);

struct Source {
    ptp: Ptp,
    body: Box<dyn Body>,
    maker: Maker,
    status: SourceStatus,
    /// Last live-view answer, and where its picture starts.
    live: Vec<u8>,
    picture: Option<usize>,
    tuning: Tuning,
    written: BTreeSet<Control>,
}

impl Source {
    fn open(maker: Maker, link: Box<dyn Link>) -> Result<Self, String> {
        let named = |error: String| format!("{}: {error}", maker.name());
        let mut ptp = Ptp::new(link).map_err(named)?;
        let body: Box<dyn Body> = match maker {
            Maker::Nikon => Box::new(nikon::Nikon::open(&mut ptp).map_err(named)?),
            Maker::Sony => Box::new(sony::Sony::open(&mut ptp).map_err(named)?),
        };
        let model = if ptp.model.to_lowercase().contains(&maker.name().to_lowercase()) { ptp.model.clone() } else { format!("{} {}", maker.name(), ptp.model) };
        let mut source = Self {
            ptp, body, maker, status: SourceStatus { model, ..Default::default() },
            live: Vec::new(), picture: None, tuning: Tuning::new(), written: BTreeSet::new(),
        };
        source.status.power = source.body.power(&mut source.ptp);
        Ok(source)
    }

    fn mode(&mut self) -> u32 { self.body.prop(&mut self.ptp, EXPOSURE_MODE).map_or(0, |p| p.number() as u32 & 0xFFFF) }

    /// Value now and accepted values, in the order to display.
    fn values(&mut self, control: Control) -> Option<(u32, Vec<u32>)> {
        if control == Control::Iso { return self.body.iso(&mut self.ptp); }
        let prop = self.body.prop(&mut self.ptp, self.body.property(control)?)?;
        Some((prop.number() as u32, prop.numbers().map(|v| v as u32).collect()))
    }

    fn state(&mut self, control: Control, mode: u32) -> Option<ControlState> {
        let (value, mut codes) = self.values(control)?;
        match control {
            // Slowest to fastest, like a Canon's.
            Control::Shutter => codes.sort_by(|&a, &b| seconds(b).unwrap_or(0.0).total_cmp(&seconds(a).unwrap_or(0.0))),
            Control::Iso | Control::Aperture => codes.sort_unstable(),
            _ => {}
        }
        let options = if adjustable(control, mode) { codes.into_iter().filter_map(|code| self.body.label(control, code).map(|label| (code, label))).collect() } else { Vec::new() };
        Some(ControlState { control, value: Some(value), options })
    }

    fn write(&mut self, control: Control, value: u32) -> Result<(), String> {
        if self.values(control).is_some_and(|(now, _)| now == value) { return Ok(()); }
        match (control, self.body.property(control)) {
            (Control::Iso, _) => self.body.set_iso(&mut self.ptp, value),
            (_, Some(code)) => self.body.set(&mut self.ptp, code, Value::Number(value.into())),
            _ => Err("not adjustable".into()),
        }?;
        crate::log::info(format!("{}: {} set to {}", self.maker.name(), control.id(), self.body.label(control, value).unwrap_or_default()));
        Ok(())
    }

    fn try_brightness(&mut self, thirds: i8) -> Result<(), String> {
        self.body.refresh(&mut self.ptp)?;
        match self.mode() {
            MODE_P | MODE_A | MODE_S => {
                let bias = self.body.prop(&mut self.ptp, EXPOSURE_BIAS).ok_or("no exposure compensation")?;
                let wanted = i64::from(thirds) * 1000 / 3;
                let value = if let Some((min, max, step)) = bias.range {
                    let step = step.max(1);
                    (min + (wanted.clamp(min, max) - min + step / 2) / step * step).min(max)
                } else { bias.numbers().min_by_key(|v| (v - wanted).abs()).unwrap_or(wanted) };
                if value == bias.number() { return Ok(()); }
                self.body.set(&mut self.ptp, EXPOSURE_BIAS, Value::Number(value))
            }
            MODE_M => {
                // Manual: BoothSoft sets the exposure itself, as on a Canon. Widest aperture,
                // 1/60 s moved by the brightness, ISO auto (`set_tuning`).
                if !self.tuning.contains_key(Control::Aperture.id()) {
                    let widest = self.values(Control::Aperture).and_then(|(_, values)| values.into_iter().filter(|&v| self.body.label(Control::Aperture, v).is_some()).min());
                    if let Some(Err(error)) = widest.map(|widest| self.write(Control::Aperture, widest)) {
                        crate::log::info(format!("{}: aperture refused ({error})", self.maker.name()));
                    }
                }
                if self.tuning.contains_key(Control::Shutter.id()) {
                    return if thirds == 0 { Ok(()) } else {
                        Err(tr!(fr: "vitesse choisie à la main : remettez-la par défaut, ou changez la vitesse ou l'ISO", en: "shutter speed set by hand: put it back to default, or change the speed or the ISO").into())
                    };
                }
                let speeds = self.values(Control::Shutter).map(|(_, values)| values).unwrap_or_default();
                match nearest_shutter(&speeds, 2f64.powf(f64::from(thirds) / 3.0) / 60.0) {
                    Some(speed) => self.write(Control::Shutter, speed),
                    None if thirds == 0 => Ok(()),
                    None => Err(tr!(fr: "en mode M, ce modèle se règle sur l'appareil : passez la molette sur P ou A", en: "in M mode this model is set on the camera itself: turn the dial to P or A").into()),
                }
            }
            _ if thirds == 0 => Ok(()),
            _ => Err(tr!(fr: "mode automatique de l'appareil : mettez la molette sur P ou A", en: "camera in an automatic mode: set the dial to P or A").into()),
        }
    }
}

impl FrameSource for Source {
    fn read(&mut self, buffer: &mut Vec<u8>, rgba: bool) -> Result<(u32, u32), String> {
        let started = Instant::now();
        self.body.tick(&mut self.ptp);
        loop {
            self.picture = None;
            match self.body.live(&mut self.ptp, &mut self.live).map_err(|error| format!("{} live view: {error}", self.maker.name()))? {
                Live::Frame(at) => {
                    self.picture = Some(at);
                    let quality = if rgba { crate::mjpeg::Quality::Preview } else { crate::mjpeg::Quality::Photo };
                    return crate::mjpeg::decode(&self.live[at..], buffer, rgba, quality);
                }
                Live::Wait if started.elapsed() < NOT_READY_PATIENCE => {
                    std::thread::sleep(Duration::from_millis(if started.elapsed() < Duration::from_millis(40) { 5 } else { 25 }));
                }
                Live::Wait => return Err(format!("{} live view: no picture", self.maker.name())),
            }
        }
    }

    fn last_jpeg(&self) -> Option<&[u8]> { self.picture.map(|at| &self.live[at..]) }

    fn capture(&mut self) -> Result<Captured, String> {
        let started = Instant::now();
        self.body.zoom(&mut self.ptp, false);
        let jpeg = self.body.capture(&mut self.ptp).map_err(|error| format!("{} photo: {error}", self.maker.name()))?;
        self.status.photo_size = jpeg_size(&jpeg);
        crate::log::info(format!("{}: photo received, {} kB in {} ms", self.maker.name(), jpeg.len() / 1000, started.elapsed().as_millis()));
        Ok(Captured::Jpeg(jpeg))
    }

    fn set_idle(&mut self, idle: bool) -> bool { self.body.rest(&mut self.ptp, idle) }

    fn keep_alive_interval(&self) -> Option<Duration> { Some(Duration::from_secs(20)) }

    /// Any exchange postpones the camera's power saving.
    fn keep_alive(&mut self) {
        let _ = self.body.refresh(&mut self.ptp);
        self.status.power = self.body.power(&mut self.ptp);
    }

    fn status(&self) -> SourceStatus { self.status.clone() }

    fn set_brightness(&mut self, thirds: i8) -> Result<(), String> { self.try_brightness(thirds) }

    fn controls(&mut self) -> Controls {
        if self.body.refresh(&mut self.ptp).is_err() { return Controls::default(); }
        let mode = self.mode();
        Controls {
            mode: match mode {
                MODE_M => "M".into(),
                MODE_P => "P".into(),
                MODE_A => "A".into(),
                MODE_S => "S".into(),
                _ => tr!(fr: "automatique", en: "automatic").into(),
            },
            items: Control::ALL.into_iter().filter_map(|control| self.state(control, mode)).collect(),
            lens: true,
            lens_wants_manual: self.maker == Maker::Sony,
            zoom: self.body.can_zoom(&mut self.ptp),
        }
    }

    fn set_tuning(&mut self, tuning: &Tuning) -> Result<(), String> {
        self.body.refresh(&mut self.ptp)?;
        let mode = self.mode();
        let mut refused = Vec::new();
        for control in Control::ALL {
            let chosen = tuning.get(control.id()).copied();
            let value = match chosen {
                Some(value) => {
                    if !self.state(control, mode).is_some_and(|s| s.options.iter().any(|(code, _)| *code == value)) {
                        refused.push(control_name(control).to_owned());
                        continue;
                    }
                    self.written.insert(control);
                    value
                }
                None => {
                    // M without a chosen ISO: automatic, so the camera follows the room's light.
                    let given_up = self.written.remove(&control) || (control == Control::Iso && mode == MODE_M);
                    match self.body.normal(control).filter(|_| given_up && adjustable(control, mode)) { Some(normal) => normal, None => continue }
                }
            };
            if let Err(error) = self.write(control, value) { refused.push(format!("{} ({error})", control_name(control))); }
        }
        self.tuning = tuning.clone();
        if refused.is_empty() { Ok(()) } else { Err(refused.join(", ")) }
    }

    fn set_zoom(&mut self, on: bool) { self.body.zoom(&mut self.ptp, on); }

    fn drive_lens(&mut self, step: i8) -> Result<(), String> {
        if step == 0 { Ok(()) } else { self.body.drive_lens(&mut self.ptp, step.clamp(-3, 3)) }
    }

    fn focus(&mut self) {
        if let Err(error) = self.body.focus(&mut self.ptp) { crate::log::info(format!("{}: autofocus refused ({error})", self.maker.name())); }
    }
}

impl Drop for Source {
    fn drop(&mut self) { self.body.close(&mut self.ptp); }
}

fn control_name(control: Control) -> &'static str {
    match control {
        Control::Iso => "ISO",
        Control::Shutter => tr!(fr: "vitesse", en: "shutter speed"),
        Control::Aperture => tr!(fr: "ouverture", en: "aperture"),
        Control::WhiteBalance => tr!(fr: "balance des blancs", en: "white balance"),
        Control::PictureStyle => tr!(fr: "style d'image", en: "picture style"),
        Control::Metering => tr!(fr: "mesure de la lumière", en: "metering"),
    }
}

fn aperture_label(code: u32) -> Option<String> { (90..=9000).contains(&code).then(|| format!("f/{}", f64::from(code) / 100.0)) }

fn keep_size() -> bool { std::env::var("BOOTHSOFT_PTP_SIZE").is_ok_and(|v| v.eq_ignore_ascii_case("keep")) }

#[cfg(test)]
mod tests;
