// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Sony Alpha and ZV, USB connection mode set to « PC Remote » on the camera.
use super::{
    aperture_label, jpeg_start, keep_size, response_text, shutter_label, white_balance_label, Body, Data, Live, Prop, Ptp, Reader, Value, ACCESS_DENIED, DEVICE_BUSY, GET_OBJECT,
    GET_OBJECT_INFO, INVALID_HANDLE, ISO_AUTO, OK, PHOTO_DEADLINE, WHITE_BALANCE_AUTO,
};
use crate::{camera::{Control, Power}, tr};
use std::{collections::BTreeMap, time::{Duration, Instant}};

const CONNECT: u16 = 0x9201;
const GET_EXT_DEVICE_INFO: u16 = 0x9202;
/// Settings (`A`) and buttons (`B`).
const SET_CONTROL_A: u16 = 0x9205;
const SET_CONTROL_B: u16 = 0x9207;
const GET_ALL_PROPS: u16 = 0x9209;

/// The photo waiting in the camera's memory, and the live view.
const PHOTO_OBJECT: u32 = 0xFFFF_C001;
const LIVE_OBJECT: u32 = 0xFFFF_C002;

const IMAGE_SIZE: u16 = 0xD203;
const FOCUS_FOUND: u16 = 0xD213;
/// 0x8000 and more: that many photos (low bits) are ready to be fetched.
const PHOTOS_WAITING: u16 = 0xD215;
const BATTERY: u16 = 0xD218;
const DESTINATION: u16 = 0xD222;
const FILE_TYPE: u16 = 0xD253;
const PRIORITY: u16 = 0xD25A;
const HALF_PRESS: u16 = 0xD2C1;
const FULL_PRESS: u16 = 0xD2C2;
const NEAR_FAR: u16 = 0xD2D1;
const FOCUS_MODE: u16 = 0x500A;
const MANUAL_FOCUS: i64 = 1;

const ISO_AUTO_CODE: i64 = 0x00FF_FFFF;
/// Just connected, several models ignore the shutter button for three seconds.
const SETTLING: Duration = Duration::from_secs(3);

pub(super) struct Sony {
    props: BTreeMap<u16, Prop>,
    opened: Instant,
    half_pressed: Option<Instant>,
}

impl Sony {
    pub(super) fn open(ptp: &mut Ptp) -> Result<Self, String> {
        if !ptp.has(CONNECT) {
            return Err(tr!(fr: "sur l'appareil, réglez la connexion USB sur « Commande à distance PC » (PC Remote)", en: "on the camera, set the USB connection mode to “PC Remote”").into());
        }
        let mut data = Vec::new();
        ptp.expect(CONNECT, &[1, 0, 0], Data::Receive(&mut data))?;
        data.clear();
        ptp.expect(CONNECT, &[2, 0, 0], Data::Receive(&mut data))?;
        // Protocol 3 for the recent models, 2 for those that refuse it. The answer is
        // empty until the camera is ready.
        let mut accepted = false;
        for attempt in 0..20 {
            let mut code = ptp.read(GET_EXT_DEVICE_INFO, &[300], &mut data)?;
            if code != OK { code = ptp.read(GET_EXT_DEVICE_INFO, &[200], &mut data)?; }
            accepted = code == OK && !data.is_empty();
            if accepted { break; }
            if attempt < 19 { std::thread::sleep(Duration::from_millis(100)); }
        }
        if !accepted { return Err("the camera does not list its functions".into()); }
        data.clear();
        ptp.expect(CONNECT, &[3, 0, 0], Data::Receive(&mut data))?;
        let mut sony = Self { props: BTreeMap::new(), opened: Instant::now(), half_pressed: None };
        sony.refresh(ptp)?;
        // The computer's settings win over the camera's dials.
        sony.prefer(ptp, PRIORITY, 1);
        // Photos go to the computer only: no card needed.
        sony.prefer(ptp, DESTINATION, 1);
        sony.prefer(ptp, FILE_TYPE, 3); // JPEG
        if !keep_size() { sony.prefer(ptp, IMAGE_SIZE, 3); } // S: about 3000 pixels wide
        Ok(sony)
    }

    /// Writes a setting the camera has, when it differs; a refusal is only logged.
    fn prefer(&mut self, ptp: &mut Ptp, code: u16, value: i64) {
        let Some(prop) = self.props.get(&code) else { return };
        if prop.number() == value || !(prop.choices.is_empty() || prop.numbers().any(|v| v == value)) { return; }
        if let Err(error) = self.set(ptp, code, Value::Number(value)) { crate::log::info(format!("Sony: setting 0x{code:04X} refused ({error})")); }
    }

    fn button(ptp: &mut Ptp, code: u16, value: i16) -> Result<(), String> {
        ptp.expect(SET_CONTROL_B, &[code.into()], Data::Send(&value.to_le_bytes()))
    }

    fn release_focus(&mut self, ptp: &mut Ptp) {
        if self.half_pressed.take().is_some() { let _ = Self::button(ptp, HALF_PRESS, 1); }
    }

    fn number(&self, code: u16) -> Option<i64> { self.props.get(&code).map(Prop::number) }

    /// Fetches the photo waiting in memory, which also frees it.
    fn fetch(ptp: &mut Ptp) -> Result<Vec<u8>, String> {
        let mut data = Vec::new();
        ptp.expect(GET_OBJECT_INFO, &[PHOTO_OBJECT], Data::Receive(&mut data))?;
        data.clear();
        ptp.expect(GET_OBJECT, &[PHOTO_OBJECT], Data::Receive(&mut data))?;
        Ok(data)
    }

    fn photo_waiting(&mut self, ptp: &mut Ptp) -> Result<bool, String> {
        self.refresh(ptp)?;
        Ok(self.number(PHOTOS_WAITING).is_some_and(|count| count >= 0x8000 && count & 0x7FFF != 0))
    }

    /// Focus had its time (at most a second), or is not the camera's job.
    fn hold_until_focused(&mut self, ptp: &mut Ptp) -> Result<(), String> {
        let started = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(30));
            self.refresh(ptp)?;
            let manual = self.number(FOCUS_MODE).is_some_and(|mode| mode & 0xFFFF == MANUAL_FOCUS);
            let done = matches!(self.number(FOCUS_FOUND), Some(2 | 3)) || self.number(PHOTOS_WAITING).is_some_and(|n| n >= 0x8000);
            if (manual && started.elapsed() >= Duration::from_millis(100)) || done || started.elapsed() >= Duration::from_secs(1) { return Ok(()); }
        }
    }
}

/// Every setting of the camera, in one answer.
fn all_props(data: &[u8]) -> BTreeMap<u16, Prop> {
    let mut props = BTreeMap::new();
    let mut r = Reader(data);
    if r.number(8).is_none() { return props; } // how many, then zero
    while let Some((code, prop)) = one_prop(&mut r) { props.insert(code, prop); }
    props
}

fn one_prop(r: &mut Reader<'_>) -> Option<(u16, Prop)> {
    let (code, kind) = (r.u16()?, r.u16()?);
    r.number(2)?; // writable, enabled: not reliable on every model, the camera's answer decides
    let mut form = Reader(r.0);
    let mut prop = Prop::parse(&mut form, kind)?;
    let listed = form_is_list(r.0, kind);
    *r = form;
    // Recent models give two lists: values to choose from, then every value they may report.
    // A setting's code would be 0x5000 or more: a small number here is a second list's length.
    if listed && r.0.len() >= 2 && u16::from_le_bytes([r.0[0], r.0[1]]) < 0x200 {
        let second = Prop::list(r, kind)?;
        if prop.choices.is_empty() { prop.choices = second; }
    }
    Some((code, prop))
}

fn form_is_list(data: &[u8], kind: u16) -> bool {
    let mut r = Reader(data);
    r.value(kind).and_then(|_| r.value(kind)).and_then(|_| r.u8()) == Some(2)
}

impl Body for Sony {
    fn refresh(&mut self, ptp: &mut Ptp) -> Result<(), String> {
        let mut data = Vec::new();
        match ptp.read(GET_ALL_PROPS, &[], &mut data)? {
            OK => { self.props = all_props(&data); Ok(()) }
            // Busy: the values of a moment ago will do.
            DEVICE_BUSY | ACCESS_DENIED if !self.props.is_empty() => Ok(()),
            code => Err(response_text(code)),
        }
    }

    fn prop(&mut self, _ptp: &mut Ptp, code: u16) -> Option<Prop> { self.props.get(&code).cloned() }

    fn set(&mut self, ptp: &mut Ptp, code: u16, value: Value) -> Result<(), String> {
        let prop = self.props.get_mut(&code).ok_or("unknown setting")?;
        ptp.expect(SET_CONTROL_A, &[code.into()], Data::Send(&value.pack(prop.kind)))?;
        prop.value = value;
        Ok(())
    }

    fn property(&self, control: Control) -> Option<u16> {
        Some(match control {
            Control::Iso => 0xD21E,
            Control::Shutter => 0xD20D,
            Control::Aperture => 0x5007,
            Control::WhiteBalance => 0x5005,
            Control::Metering => 0x500B,
            Control::PictureStyle => return None,
        })
    }

    fn label(&self, control: Control, code: u32) -> Option<String> {
        Some(match (control, code) {
            (Control::Iso, ISO_AUTO) => "Auto",
            (Control::Iso, _) => return Some(code.to_string()),
            (Control::Shutter, _) => return shutter_label(code),
            (Control::Aperture, _) => return aperture_label(code),
            (Control::WhiteBalance, 0x8001) => tr!(fr: "Néons chauds", en: "Warm fluorescent"),
            (Control::WhiteBalance, 0x8002) => tr!(fr: "Néons froids", en: "Cool fluorescent"),
            (Control::WhiteBalance, _) => return white_balance_label(code),
            (Control::Metering, 0x8001) => tr!(fr: "Toute l'image", en: "Whole picture"),
            (Control::Metering, 0x8002) => tr!(fr: "Moyenne au centre", en: "Centre-weighted"),
            (Control::Metering, 0x8004) => tr!(fr: "Point central", en: "Spot"),
            _ => return None,
        }.into())
    }

    fn normal(&self, control: Control) -> Option<u32> {
        match control {
            Control::Iso => Some(ISO_AUTO),
            Control::WhiteBalance => Some(WHITE_BALANCE_AUTO),
            Control::Metering => Some(0x8001),
            Control::PictureStyle | Control::Shutter | Control::Aperture => None,
        }
    }

    fn iso(&mut self, _ptp: &mut Ptp) -> Option<(u32, Vec<u32>)> {
        let iso = self.props.get(&0xD21E)?;
        // The high byte is a noise-reduction mode: only the plain values are offered.
        let plain = |v: i64| if v & 0x00FF_FFFF == ISO_AUTO_CODE { ISO_AUTO } else { (v & 0x00FF_FFFF) as u32 };
        Some((plain(iso.number()), iso.numbers().filter(|v| v >> 24 == 0 && *v != 0).map(plain).collect()))
    }

    fn set_iso(&mut self, ptp: &mut Ptp, iso: u32) -> Result<(), String> {
        self.set(ptp, 0xD21E, Value::Number(if iso == ISO_AUTO { ISO_AUTO_CODE } else { iso.into() }))
    }

    fn live(&mut self, ptp: &mut Ptp, out: &mut Vec<u8>) -> Result<Live, String> {
        for operation in [GET_OBJECT_INFO, GET_OBJECT] {
            match ptp.read(operation, &[LIVE_OBJECT], out)? {
                OK => {}
                // Not started yet, or asked faster than the camera makes them.
                INVALID_HANDLE | ACCESS_DENIED | DEVICE_BUSY => return Ok(Live::Wait),
                code => return Err(response_text(code)),
            }
        }
        Ok(jpeg_start(out).map_or(Live::Wait, Live::Frame))
    }

    fn capture(&mut self, ptp: &mut Ptp) -> Result<Vec<u8>, String> {
        let deadline = Instant::now() + PHOTO_DEADLINE;
        std::thread::sleep(SETTLING.saturating_sub(self.opened.elapsed()));
        // A photo taken with the camera's own button would be mistaken for ours.
        for _ in 0..5 {
            if !self.photo_waiting(ptp)? { break; }
            Self::fetch(ptp)?;
        }
        if self.half_pressed.is_none() { Self::button(ptp, HALF_PRESS, 2)?; }
        self.half_pressed = Some(Instant::now());
        let pressed = Self::button(ptp, FULL_PRESS, 2).and_then(|()| self.hold_until_focused(ptp));
        // Always let go of the buttons, even after an error.
        let released = Self::button(ptp, FULL_PRESS, 1);
        self.release_focus(ptp);
        pressed.and(released)?;
        while Instant::now() < deadline {
            if self.photo_waiting(ptp)? {
                let file = Self::fetch(ptp)?;
                if file.starts_with(&[0xFF, 0xD8]) { return Ok(file); }
                // RAW + JPEG: the other file follows.
            } else { std::thread::sleep(Duration::from_millis(20)); }
        }
        Err("no JPEG received (focus not found? set the camera to manual focus, and its files to JPEG)".into())
    }

    fn focus(&mut self, ptp: &mut Ptp) -> Result<(), String> {
        if self.half_pressed.is_some() { return Ok(()); }
        Self::button(ptp, HALF_PRESS, 2)?;
        self.half_pressed = Some(Instant::now());
        Ok(())
    }

    // Held until the photo, so that it is taken without focusing again; let go if none comes.
    fn tick(&mut self, ptp: &mut Ptp) {
        if self.half_pressed.is_some_and(|since| since.elapsed() > Duration::from_secs(5)) { self.release_focus(ptp); }
    }

    fn drive_lens(&mut self, ptp: &mut Ptp, step: i8) -> Result<(), String> {
        self.release_focus(ptp);
        let speed = [1, 3, 7][usize::from(step.unsigned_abs().clamp(1, 3)) - 1] * i16::from(step.signum());
        Self::button(ptp, NEAR_FAR, speed).map_err(|error| {
            let manual = self.number(FOCUS_MODE).is_some_and(|mode| mode & 0xFFFF == MANUAL_FOCUS);
            if manual { error } else { tr!(fr: "mettez l'appareil en mise au point manuelle (MF)", en: "set the camera to manual focus (MF)").into() }
        })
    }

    fn power(&mut self, _ptp: &mut Ptp) -> Power {
        self.number(BATTERY).filter(|level| (0..=100).contains(level)).map_or(Power::Unknown, |level| Power::Battery(level as u8))
    }

    fn close(&mut self, ptp: &mut Ptp) { self.release_focus(ptp); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_generations_of_descriptions_are_read() {
        let one_list = [0x07, 0x50, 4, 0, 1, 1, 0, 0, 0x18, 1, 2, 2, 0, 0x18, 1, 0x90, 1];
        let mut two_lists = one_list.to_vec();
        two_lists.extend([1, 0, 0x30, 2]);
        let empty_first = [0x07, 0x50, 4, 0, 1, 1, 0, 0, 0x18, 1, 2, 0, 0, 1, 0, 0x30, 2];
        let battery = [0x18, 0xD2, 1, 0, 0, 1, 0, 0xFF, 0];
        for (first, choices) in [(&one_list[..], vec![280, 400]), (&two_lists, vec![280, 400]), (&empty_first, vec![560])] {
            let props = all_props(&[&[2, 0, 0, 0, 0, 0, 0, 0], first, &battery].concat());
            assert_eq!(props[&0x5007].numbers().collect::<Vec<_>>(), choices);
            assert_eq!(props[&BATTERY].number(), -1, "what follows is still read");
        }
        assert!(all_props(&[1, 0, 0]).is_empty(), "cut short");
    }
}
