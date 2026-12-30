// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Nikon: Z series and the reflexes with a live view over USB.
use super::{
    aperture_label, jpeg_start, keep_size, response_text, shutter_label, white_balance_label, Body, Data, Live, Prop, Ptp, Reader, Value, ACCESS_DENIED, DELETE_OBJECT, DEVICE_BUSY,
    GET_OBJECT, ISO_AUTO, OK, PHOTO_DEADLINE, WHITE_BALANCE_AUTO,
};
use crate::{camera::{Control, Power}, tr};
use std::{collections::VecDeque, time::{Duration, Instant}};

const GET_PROP_DESC: u16 = 0x1014;
const GET_PROP_VALUE: u16 = 0x1015;
const SET_PROP_VALUE: u16 = 0x1016;
const CAPTURE_TO_SDRAM: u16 = 0x90C0;
const AF_DRIVE: u16 = 0x90C1;
const CHANGE_CAMERA_MODE: u16 = 0x90C2;
const DELETE_SDRAM_IMAGE: u16 = 0x90C3;
const GET_EVENT: u16 = 0x90C7;
const DEVICE_READY: u16 = 0x90C8;
const START_LIVE_VIEW: u16 = 0x9201;
const END_LIVE_VIEW: u16 = 0x9202;
const GET_LIVE_VIEW_IMAGE: u16 = 0x9203;
const MF_DRIVE: u16 = 0x9204;
const AF_DRIVE_CANCEL: u16 = 0x9206;
/// Parameters: no autofocus (0xFFFFFFFF), destination (1: the camera's memory, 0: card).
const CAPTURE: u16 = 0x9207;
const GET_EVENT_EX: u16 = 0x941C;

const NOT_LIVE_VIEW: u16 = 0xA00B;
const INVALID_STATUS: u16 = 0xA004;
/// End of the lens's travel, and a movement too small to be made: neither is a failure.
const LENS_AT_END: u16 = 0xA00C;
const LENS_STEP_TOO_SMALL: u16 = 0xA00E;

const EVENT_OBJECT_ADDED: u16 = 0x4002;
const EVENT_OBJECT_IN_SDRAM: u16 = 0xC101;
/// Handle of the last photo when the event does not name it.
const SDRAM_OBJECT: u32 = 0xFFFF_0001;

const BATTERY: u16 = 0x5001;
const IMAGE_SIZE: u16 = 0x5003;
const COMPRESSION: u16 = 0x5004;
const ISO: u16 = 0x500F;
/// Automatic ISO: on or off, under one number or the other depending on the model.
const ISO_AUTO_SWITCH: [u16; 2] = [0xD16A, 0xD054];
const AC_POWER: u16 = 0xD101;
const RECORDING_MEDIA: u16 = 0xD10B;
const LIVE_VIEW_ZOOM: u16 = 0xD1A3;
const LIVE_VIEW_PROHIBITED: u16 = 0xD1A4;
const LIVE_VIEW_SIZE: u16 = 0xD1AC;

/// Print width is 1800 pixels: the smallest photo with some margin travels fastest.
const PHOTO_WIDTH: u32 = 2_400;

pub(super) struct Nikon {
    iso_switch: Option<u16>,
    live: bool,
    /// Asked to rest (`rest`): the live view must not restart by itself.
    idle: bool,
    focusing: Option<Instant>,
    zoomed: bool,
    /// Photos announced and not fetched yet (RAW + JPEG come together).
    announced: VecDeque<u32>,
}

impl Nikon {
    pub(super) fn open(ptp: &mut Ptp) -> Result<Self, String> {
        if !ptp.has(START_LIVE_VIEW) || !(ptp.has(CAPTURE) || ptp.has(CAPTURE_TO_SDRAM)) {
            return Err(tr!(fr: "cet appareil ne se pilote pas en USB (mode USB sur MTP/PTP ?)", en: "this camera cannot be controlled over USB (USB mode set to MTP/PTP?)").into());
        }
        let mut nikon = Self { iso_switch: None, live: false, idle: false, focusing: None, zoomed: false, announced: VecDeque::new() };
        // Control from the computer. Some models refuse and work all the same.
        if ptp.has(CHANGE_CAMERA_MODE) { ptp.run(CHANGE_CAMERA_MODE, &[1])?; }
        // Photos go to the computer: no card needed.
        if nikon.prop(ptp, RECORDING_MEDIA).is_some_and(|media| media.number() != 1) {
            nikon.set(ptp, RECORDING_MEDIA, Value::Number(1)).map_err(|e| format!("photos to the computer: {e}"))?;
        }
        // A photo left in memory by an interrupted session would forbid the live view.
        if ptp.has(DELETE_SDRAM_IMAGE) { ptp.run(DELETE_SDRAM_IMAGE, &[0])?; }
        nikon.jpeg_only(ptp);
        if !keep_size() { nikon.photo_size(ptp); }
        // Largest live view (1024x768 on recent models; 640x480 by default).
        if let Some(size) = nikon.prop(ptp, LIVE_VIEW_SIZE) {
            if let Some(largest) = size.numbers().filter(|v| (1..=3).contains(v)).max().filter(|&v| v != size.number()) {
                let _ = nikon.set(ptp, LIVE_VIEW_SIZE, Value::Number(largest));
            }
        }
        nikon.iso_switch = ISO_AUTO_SWITCH.into_iter().find(|&code| nikon.prop(ptp, code).is_some());
        nikon.start_live(ptp)?;
        Ok(nikon)
    }

    /// Leaves the RAW settings: the numbers after the JPEG ones differ between models, so
    /// the best one the camera lists among the first (basic, normal, fine) is taken.
    fn jpeg_only(&mut self, ptp: &mut Ptp) {
        let Some(quality) = self.prop(ptp, COMPRESSION) else { return };
        // Without a RAW setting under 4, "fine" is 2 (older) or 4 and 5 (recent, with « * »).
        let recent = quality.numbers().any(|v| v > 8);
        let jpeg = if recent { 0..=5 } else { 0..=2 };
        if jpeg.contains(&quality.number()) { return; }
        if let Some(best) = quality.numbers().filter(|v| jpeg.contains(v)).max() {
            match self.set(ptp, COMPRESSION, Value::Number(best)) {
                Ok(()) => crate::log::info("Nikon: photos in JPEG only"),
                Err(error) => crate::log::info(format!("Nikon: JPEG setting refused ({error})")),
            }
        }
    }

    fn photo_size(&mut self, ptp: &mut Ptp) {
        let width = |value: &Value| if let Value::Text(text) = value { text.split(['x', 'X']).next()?.trim().parse::<u32>().ok() } else { None };
        let Some(size) = self.prop(ptp, IMAGE_SIZE) else { return };
        let wanted = size.choices.iter().filter(|v| width(v).is_some_and(|w| w >= PHOTO_WIDTH)).min_by_key(|v| width(v));
        if let Some(wanted) = wanted.filter(|v| **v != size.value) {
            if let Err(error) = self.set(ptp, IMAGE_SIZE, wanted.clone()) { crate::log::info(format!("Nikon: photo size refused ({error}), camera setting kept")); }
        }
    }

    fn start_live(&mut self, ptp: &mut Ptp) -> Result<(), String> {
        if let Some(reasons) = self.number(ptp, LIVE_VIEW_PROHIBITED) {
            // A lens still coming out is not a reason to give up.
            if let Some(reason) = prohibition(reasons as u32 & !(1 << 24)) { return Err(reason); }
        }
        let code = ptp.run(START_LIVE_VIEW, &[])?;
        if code != OK && code != DEVICE_BUSY { return Err(response_text(code)); }
        match ready(ptp, Duration::from_secs(2))? {
            OK => { self.live = true; Ok(()) }
            code => Err(response_text(code)),
        }
    }

    /// Value of a property whose description is not needed (or not given).
    fn number(&mut self, ptp: &mut Ptp, code: u16) -> Option<u64> {
        let mut data = Vec::new();
        (ptp.read(GET_PROP_VALUE, &[code.into()], &mut data).ok()? == OK && !data.is_empty()).then(|| Reader(&data).number(data.len().min(8)))?
    }

    fn release_focus(&mut self, ptp: &mut Ptp) {
        if self.focusing.take().is_some() && ptp.has(AF_DRIVE_CANCEL) { let _ = ptp.run(AF_DRIVE_CANCEL, &[]); }
    }

    /// Handle of the next photo announced by the camera.
    fn new_photo(&mut self, ptp: &mut Ptp) -> Result<Option<u32>, String> {
        if let Some(handle) = self.announced.pop_front() { return Ok(Some(handle)); }
        let mut data = Vec::new();
        let extended = ptp.has(GET_EVENT_EX);
        if ptp.read(if extended { GET_EVENT_EX } else { GET_EVENT }, &[], &mut data)? != OK { return Ok(None); }
        self.announced.extend(events(&data, extended).into_iter().filter_map(|(code, param)| match code {
            EVENT_OBJECT_IN_SDRAM => Some(if param == 0 { SDRAM_OBJECT } else { param }),
            EVENT_OBJECT_ADDED => Some(param),
            _ => None,
        }));
        Ok(self.announced.pop_front())
    }
}

/// `(event, first parameter)` of the camera's list.
fn events(data: &[u8], extended: bool) -> Vec<(u16, u32)> {
    let mut r = Reader(data);
    let mut list = Vec::new();
    let count = r.u16().unwrap_or(0);
    if extended { r.u16(); }
    for _ in 0..count {
        let Some(code) = r.u16() else { break };
        let params = if extended { r.u16().unwrap_or(0) } else { 1 };
        let mut first = 0;
        for index in 0..params {
            let Some(param) = r.u32() else { return list };
            if index == 0 { first = param; }
        }
        list.push((code, first));
    }
    list
}

/// Waits while the camera says it is busy; its last answer otherwise.
fn ready(ptp: &mut Ptp, patience: Duration) -> Result<u16, String> {
    const BULB_BUSY: u16 = 0xA200;
    const SILENT_BUSY: u16 = 0xA201; // "not relevant": answered forever by some models
    if !ptp.has(DEVICE_READY) { return Ok(OK); }
    let started = Instant::now();
    loop {
        match ptp.run(DEVICE_READY, &[])? {
            DEVICE_BUSY | BULB_BUSY if started.elapsed() < patience => std::thread::sleep(Duration::from_millis(10)),
            SILENT_BUSY => return Ok(OK),
            code => return Ok(code),
        }
    }
}

/// Why the camera refuses its live view, most useful first.
fn prohibition(reasons: u32) -> Option<String> {
    if reasons == 0 { return None; }
    let has = |bit: u32| reasons & 1 << bit != 0;
    Some(if has(8) { tr!(fr: "batterie vide", en: "battery empty").into() }
        else if has(17) { tr!(fr: "appareil trop chaud", en: "camera too hot").into() }
        else if has(14) || has(18) || has(19) || has(20) { tr!(fr: "carte mémoire absente, verrouillée ou non formatée", en: "memory card missing, locked or not formatted").into() }
        else { format!("live view refused (0x{reasons:08X})") })
}

impl Body for Nikon {
    fn prop(&mut self, ptp: &mut Ptp, code: u16) -> Option<Prop> {
        let mut data = Vec::new();
        if ptp.read(GET_PROP_DESC, &[code.into()], &mut data).ok()? != OK { return None; }
        let mut r = Reader(&data);
        let (_, kind, _) = (r.u16()?, r.u16()?, r.u8()?);
        Prop::parse(&mut r, kind)
    }

    fn set(&mut self, ptp: &mut Ptp, code: u16, value: Value) -> Result<(), String> {
        let kind = self.prop(ptp, code).ok_or("unknown setting")?.kind;
        let packed = value.pack(kind);
        for _ in 0..10 {
            match ptp.link.run(SET_PROP_VALUE, &[code.into()], Data::Send(&packed))? {
                OK => return Ok(()),
                DEVICE_BUSY => std::thread::sleep(Duration::from_millis(50)),
                code => return Err(response_text(code)),
            }
        }
        Err(response_text(DEVICE_BUSY))
    }

    fn property(&self, control: Control) -> Option<u16> {
        Some(match control {
            Control::Iso => ISO,
            Control::Shutter => 0xD100,
            Control::Aperture => 0x5007,
            Control::WhiteBalance => 0x5005,
            Control::PictureStyle => 0xD200,
            Control::Metering => 0x500B,
        })
    }

    fn label(&self, control: Control, code: u32) -> Option<String> {
        Some(match (control, code) {
            (Control::Iso, ISO_AUTO) => "Auto",
            (Control::Iso, _) => return Some(code.to_string()),
            (Control::Shutter, _) => return shutter_label(code),
            (Control::Aperture, _) => return aperture_label(code),
            (Control::WhiteBalance, _) => return white_balance_label(code),
            (Control::PictureStyle, 1) => "Standard",
            (Control::PictureStyle, 2) => tr!(fr: "Neutre", en: "Neutral"),
            (Control::PictureStyle, 3) => tr!(fr: "Saturé", en: "Vivid"),
            (Control::PictureStyle, 4) => tr!(fr: "Noir et blanc", en: "Monochrome"),
            (Control::PictureStyle, 5) => "Portrait",
            (Control::PictureStyle, 6) => tr!(fr: "Paysage", en: "Landscape"),
            (Control::Metering, 3) => tr!(fr: "Toute l'image", en: "Whole picture"),
            (Control::Metering, 2) => tr!(fr: "Moyenne au centre", en: "Centre-weighted"),
            (Control::Metering, 4) => tr!(fr: "Point central", en: "Spot"),
            _ => return None,
        }.into())
    }

    fn normal(&self, control: Control) -> Option<u32> {
        match control {
            Control::Iso => self.iso_switch.map(|_| ISO_AUTO),
            Control::WhiteBalance => Some(WHITE_BALANCE_AUTO),
            Control::PictureStyle => Some(1),
            Control::Metering => Some(3),
            // Chosen again by the brightness rule.
            Control::Shutter | Control::Aperture => None,
        }
    }

    fn iso(&mut self, ptp: &mut Ptp) -> Option<(u32, Vec<u32>)> {
        let iso = self.prop(ptp, ISO)?;
        let mut values: Vec<u32> = iso.numbers().map(|v| v as u32).filter(|&v| v != 0).collect();
        let mut now = iso.number() as u32;
        if let Some(switch) = self.iso_switch {
            values.insert(0, ISO_AUTO);
            if self.prop(ptp, switch).is_some_and(|p| p.number() != 0) { now = ISO_AUTO; }
        }
        Some((now, values))
    }

    fn set_iso(&mut self, ptp: &mut Ptp, iso: u32) -> Result<(), String> {
        if let Some(switch) = self.iso_switch { self.set(ptp, switch, Value::Number(i64::from(iso == ISO_AUTO)))?; }
        if iso == ISO_AUTO { Ok(()) } else { self.set(ptp, ISO, Value::Number(iso.into())) }
    }

    fn live(&mut self, ptp: &mut Ptp, out: &mut Vec<u8>) -> Result<Live, String> {
        if self.idle { return Ok(Live::Wait); }
        // Switched off by the camera (its own timer, or after a photo): on again.
        if !self.live { self.start_live(ptp)?; }
        match ptp.read(GET_LIVE_VIEW_IMAGE, &[], out)? {
            OK => Ok(jpeg_start(out).map_or(Live::Wait, Live::Frame)),
            NOT_LIVE_VIEW => { self.live = false; Ok(Live::Wait) }
            DEVICE_BUSY | ACCESS_DENIED => Ok(Live::Wait),
            code => Err(response_text(code)),
        }
    }

    fn rest(&mut self, ptp: &mut Ptp, idle: bool) -> bool {
        self.release_focus(ptp);
        self.idle = idle;
        if idle {
            if ptp.run(END_LIVE_VIEW, &[]) != Ok(OK) { self.idle = false; }
            self.live = self.live && !self.idle;
        }
        crate::log::info(if self.idle { "Nikon: live view off (resting)" } else { "Nikon: live view on" });
        self.idle
    }

    fn capture(&mut self, ptp: &mut Ptp) -> Result<Vec<u8>, String> {
        let deadline = Instant::now() + PHOTO_DEADLINE;
        self.release_focus(ptp);
        // Old announcements are not our photo.
        while self.new_photo(ptp)?.is_some() {}
        let (operation, params): (u16, &[u32]) = if ptp.has(CAPTURE) { (CAPTURE, &[0xFFFF_FFFF, 1]) } else { (CAPTURE_TO_SDRAM, &[0xFFFF_FFFF]) };
        loop {
            match ptp.run(operation, params)? {
                OK => break,
                DEVICE_BUSY | INVALID_STATUS if Instant::now() + Duration::from_secs(5) < deadline => std::thread::sleep(Duration::from_millis(20)),
                code => return Err(response_text(code)),
            }
        }
        let code = ready(ptp, deadline.saturating_duration_since(Instant::now()))?;
        if code != OK { return Err(response_text(code)); }
        loop {
            if let Some(handle) = self.new_photo(ptp)? {
                let mut file = Vec::new();
                match ptp.read(GET_OBJECT, &[handle], &mut file)? {
                    OK => {}
                    DEVICE_BUSY => { std::thread::sleep(Duration::from_millis(20)); ptp.expect(GET_OBJECT, &[handle], Data::Receive(&mut file))?; }
                    code => return Err(response_text(code)),
                }
                // Memory given back at once: a full one would block the next photo.
                if ptp.run(DELETE_OBJECT, &[handle, 0])? != OK && ptp.has(DELETE_SDRAM_IMAGE) { ptp.run(DELETE_SDRAM_IMAGE, &[handle])?; }
                if file.starts_with(&[0xFF, 0xD8]) { return Ok(file); }
                // RAW + JPEG: the other file follows.
            }
            if Instant::now() >= deadline { return Err("no JPEG received (image quality set to JPEG on the camera?)".into()); }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn focus(&mut self, ptp: &mut Ptp) -> Result<(), String> {
        if !self.live || !ptp.has(AF_DRIVE) { return Ok(()); }
        match ptp.run(AF_DRIVE, &[])? {
            OK | DEVICE_BUSY => { self.focusing = Some(Instant::now()); Ok(()) }
            code => Err(response_text(code)),
        }
    }

    fn tick(&mut self, ptp: &mut Ptp) {
        if self.focusing.is_some_and(|since| since.elapsed() > Duration::from_millis(1_500)) { self.release_focus(ptp); }
    }

    fn drive_lens(&mut self, ptp: &mut Ptp, step: i8) -> Result<(), String> {
        if !self.live { return Ok(()); }
        self.release_focus(ptp);
        // Direction 1: closer; 2: farther. Motor pulses for the three steps.
        let pulses = [20, 100, 400][usize::from(step.unsigned_abs().clamp(1, 3)) - 1];
        let mut code = ptp.run(MF_DRIVE, &[if step < 0 { 1 } else { 2 }, pulses])?;
        if code == OK { code = ready(ptp, Duration::from_millis(500))?; }
        // Still moving: the next step will do.
        if matches!(code, OK | DEVICE_BUSY | LENS_AT_END | LENS_STEP_TOO_SMALL) { Ok(()) } else { Err(response_text(code)) }
    }

    fn zoom(&mut self, ptp: &mut Ptp, on: bool) {
        if on == self.zoomed { return; }
        let Some(zoom) = self.prop(ptp, LIVE_VIEW_ZOOM) else { return };
        // 0 is the whole picture; the middle of the list, about x3 to x5, is enough to focus.
        let mut levels: Vec<i64> = zoom.numbers().filter(|&v| v > 0).collect();
        levels.sort_unstable();
        let Some(&level) = levels.get(levels.len() / 2) else { return };
        match self.set(ptp, LIVE_VIEW_ZOOM, Value::Number(if on { level } else { 0 })) {
            Ok(()) => self.zoomed = on,
            Err(error) => crate::log::info(format!("Nikon: live view zoom refused ({error})")),
        }
    }

    fn can_zoom(&mut self, ptp: &mut Ptp) -> bool { self.prop(ptp, LIVE_VIEW_ZOOM).is_some_and(|zoom| zoom.numbers().any(|v| v > 0)) }

    fn power(&mut self, ptp: &mut Ptp) -> Power {
        if self.number(ptp, AC_POWER) == Some(1) { return Power::Mains; }
        self.number(ptp, BATTERY).filter(|&level| level <= 100).map_or(Power::Unknown, |level| Power::Battery(level as u8))
    }

    fn close(&mut self, ptp: &mut Ptp) {
        self.release_focus(ptp);
        self.zoom(ptp, false);
        let _ = ptp.run(END_LIVE_VIEW, &[]);
        let _ = self.set(ptp, RECORDING_MEDIA, Value::Number(0));
        if ptp.has(CHANGE_CAMERA_MODE) { let _ = ptp.run(CHANGE_CAMERA_MODE, &[0]); }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn events_are_read_in_both_formats() {
        let plain = [2, 0, 0x02, 0x41, 9, 0, 0, 0, 0x01, 0xC1, 5, 0, 0, 0];
        assert_eq!(super::events(&plain, false), [(0x4102, 9), (0xC101, 5)]);
        let extended = [2, 0, 0, 0, 0x0D, 0x40, 0, 0, 0x01, 0xC1, 2, 0, 7, 0, 0, 0, 1, 0, 0, 0];
        assert_eq!(super::events(&extended, true), [(0x400D, 0), (0xC101, 7)]);
        assert_eq!(super::events(&[9, 0, 1], false), [], "cut short");
    }
}
