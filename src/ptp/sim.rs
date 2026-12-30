// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Simulated Nikon and Sony, for the tests and to try the screens without a camera:
//! `BOOTHSOFT_SIMULATED_PTP=nikon` (or `sony`, or both). They answer like the published
//! protocol says, and refuse what is asked out of order. They prove nothing about a real
//! camera.
use super::{Data, Found, Link, Maker, Value, ACCESS_DENIED, DELETE_OBJECT, GET_DEVICE_INFO, GET_OBJECT, GET_OBJECT_INFO, INVALID_HANDLE, OK};
use std::{collections::BTreeMap, sync::OnceLock};

const NOT_SUPPORTED: u16 = 0x2005;
const BAD_PROPERTY: u16 = 0x200A;
const BAD_VALUE: u16 = 0x201C;

pub(super) fn requested() -> Option<Vec<Found>> {
    let wanted = std::env::var("BOOTHSOFT_SIMULATED_PTP").ok()?.to_lowercase();
    let known = [(Maker::Nikon, "nikon", "Z 50"), (Maker::Sony, "sony", "ILCE-6700")];
    Some(known.into_iter().filter(|(_, word, _)| wanted.contains(word)).map(|(maker, _, name)| Found { maker, name: name.into(), path: "simulated".into() }).collect())
}

pub(super) fn connect(maker: Maker) -> Box<dyn Link> { Box::new(Sim::new(maker)) }

struct Setting { kind: u16, value: Value, choices: Vec<Value> }

pub(super) struct Sim {
    maker: Maker,
    settings: BTreeMap<u16, Setting>,
    /// Sony: steps of the connection done so far. Nikon: control taken by the computer.
    connected: u32,
    live: bool,
    lens: i64,
    tick: u32,
    pressed: (bool, bool),
    /// Files waiting in the camera's memory.
    memory: Vec<Vec<u8>>,
    announced: Vec<u32>,
    pub(super) raw_too: bool,
}

impl Sim {
    pub(super) fn new(maker: Maker) -> Self {
        let mut sim = Self { maker, settings: BTreeMap::new(), connected: 0, live: false, lens: 40, tick: 0, pressed: (false, false), memory: Vec::new(), announced: Vec::new(), raw_too: false };
        let shutters = [0x0001_001E, 0x0001_0028, 0x0001_0032, 0x0001_003C, 0x0001_0050, 0x0001_0064, 0x0001_007D, 0x0001_00FA];
        let mut add = |code: u16, kind: u16, value: i64, choices: &[i64]| {
            sim.settings.insert(code, Setting { kind, value: Value::Number(value), choices: choices.iter().map(|&v| Value::Number(v)).collect() });
        };
        add(0x5007, 4, 560, &[280, 400, 560, 800]);
        add(0x5010, 3, 0, &[-1000, -667, -333, 0, 333, 667, 1000]);
        match maker {
            Maker::Nikon => {
                add(0x500E, 4, 1, &[1, 2, 3, 4]);
                add(0x5001, 2, 80, &[]);
                add(0x5004, 2, 7, &[0, 1, 2, 3, 4, 5, 7, 8, 9, 10, 11, 12, 13]);
                add(0x5005, 4, 2, &[2, 4, 5, 6, 7, 0x8010, 0x8011]);
                add(0x500B, 4, 3, &[2, 3, 4]);
                add(0x500F, 4, 800, &[100, 200, 400, 800, 1600, 3200]);
                add(0xD100, 6, 0x0001_007D, &shutters);
                add(0xD101, 2, 0, &[]);
                add(0xD10B, 2, 0, &[0, 1]);
                add(0xD16A, 2, 0, &[0, 1]);
                add(0xD1A3, 2, 0, &[0, 1, 2, 3, 4, 5]);
                add(0xD1A4, 6, 0, &[]);
                add(0xD1AC, 2, 2, &[1, 2, 3]);
                add(0xD200, 2, 1, &[1, 2, 3, 4, 5, 6]);
                let sizes = ["5568x3712", "4176x2784", "2784x1856"].map(|s| Value::Text(s.into()));
                sim.settings.insert(0x5003, Setting { kind: 0xFFFF, value: sizes[0].clone(), choices: sizes.into() });
            }
            Maker::Sony => {
                add(0x500E, 6, 1, &[1, 0x0001_0002, 0x0002_0003, 0x0003_0004]);
                add(0x5005, 4, 2, &[2, 4, 6, 7, 0x8001, 0x8010, 0x8011]);
                add(0x500A, 4, 2, &[1, 2, 3]);
                add(0x500B, 4, 0x8001, &[0x8001, 0x8002, 0x8004]);
                add(0xD203, 2, 1, &[1, 2, 3]);
                add(0xD20D, 6, 0x0001_007D, &shutters);
                add(0xD213, 2, 1, &[]);
                add(0xD215, 4, 0, &[]);
                add(0xD218, 1, 64, &[]);
                add(0xD21E, 6, 800, &[0x00FF_FFFF, 100, 200, 400, 800, 1600, 3200, 0x0100_0320]);
                add(0xD222, 4, 0x10, &[1, 0x10, 0x11]);
                add(0xD253, 2, 2, &[1, 2, 3]);
                add(0xD25A, 1, 0, &[0, 1]);
            }
        }
        sim
    }

    #[cfg(test)]
    pub(super) fn setting(&self, code: u16) -> Value { self.settings[&code].value.clone() }

    fn number(&self, code: u16) -> i64 { self.settings.get(&code).map_or(0, |s| s.value.number()) }

    fn store(&mut self, code: u16, bytes: &[u8]) -> u16 {
        let Some(setting) = self.settings.get_mut(&code) else { return BAD_PROPERTY };
        let mut r = super::Reader(bytes);
        match r.value(setting.kind).filter(|value| r.0.is_empty() && setting.choices.contains(value)) {
            Some(value) => { setting.value = value; OK }
            None => BAD_VALUE,
        }
    }

    fn describe(&self, code: u16) -> Option<Vec<u8>> {
        let setting = self.settings.get(&code)?;
        let sony = self.maker == Maker::Sony;
        let mut out = [code.to_le_bytes(), setting.kind.to_le_bytes()].concat();
        out.push(1);
        if sony { out.push(1); }
        for value in [&setting.value, &setting.value] { out.extend(value.pack(setting.kind)); }
        out.push(if setting.choices.is_empty() { 0 } else { 2 });
        if !setting.choices.is_empty() {
            for _ in 0..if sony { 2 } else { 1 } {
                out.extend((setting.choices.len() as u16).to_le_bytes());
                for value in &setting.choices { out.extend(value.pack(setting.kind)); }
            }
        }
        Some(out)
    }

    fn info(&self) -> Vec<u8> {
        let operations: &[u16] = match self.maker {
            Maker::Nikon => &[0x1001, 0x1008, 0x1009, 0x100B, 0x1014, 0x1015, 0x1016, 0x90C1, 0x90C2, 0x90C3, 0x90C7, 0x90C8, 0x9201, 0x9202, 0x9203, 0x9204, 0x9206, 0x9207, 0x941C],
            Maker::Sony => &[0x1001, 0x1008, 0x1009, 0x9201, 0x9202, 0x9205, 0x9207, 0x9209],
        };
        let text = |s: &str| Value::Text(s.into()).pack(0xFFFF);
        let mut out = vec![100, 0, 0, 0, 0, 0, 100, 0, 0, 0, 0];
        out.extend((operations.len() as u32).to_le_bytes());
        for code in operations { out.extend(code.to_le_bytes()); }
        out.extend([0; 16]);
        out.extend(text(self.maker.name()));
        out.extend(text(if self.maker == Maker::Nikon { "Z 50" } else { "ILCE-6700" }));
        out
    }

    fn shoot(&mut self) {
        static PHOTO: OnceLock<Vec<u8>> = OnceLock::new();
        if self.raw_too { self.memory.push(b"RAW file".to_vec()); }
        self.memory.push(PHOTO.get_or_init(|| picture(2784, 1856, 0, 0)).clone());
        self.announced = (1..=self.memory.len() as u32).collect();
    }

    fn live_picture(&mut self, header: usize) -> Vec<u8> {
        self.tick += 1;
        // A false start of picture in the header, as seen on real cameras.
        let mut out = vec![0; header];
        out[..4].copy_from_slice(&(header as u32).to_le_bytes());
        out[8..10].copy_from_slice(&[0xFF, 0xD8]);
        out.extend(picture(1024, 680, self.tick, (self.lens - 60).unsigned_abs() as u32 / 10));
        out
    }

    fn nikon(&mut self, operation: u16, params: &[u32], sent: &[u8], out: &mut Vec<u8>) -> u16 {
        let first = params.first().copied().unwrap_or(0);
        match operation {
            0x1014 => match self.describe(first as u16) { Some(d) => *out = d, None => return BAD_PROPERTY },
            0x1015 => match self.settings.get(&(first as u16)) { Some(s) => *out = s.value.pack(s.kind), None => return BAD_PROPERTY },
            0x1016 => return if first == 0xD1AC && self.live { ACCESS_DENIED } else { self.store(first as u16, sent) },
            0x90C2 => self.connected = first,
            0x90C3 | 0x90C8 | 0x9206 => {}
            0x90C1 => { if !self.live { return 0xA00B; } self.lens = 60; }
            0x941C => {
                *out = [&(self.announced.len() as u16).to_le_bytes()[..], &[0, 0]].concat();
                for handle in self.announced.drain(..) { out.extend([0x01, 0xC1, 1, 0]); out.extend(handle.to_le_bytes()); }
            }
            0x9201 => { if self.connected != 1 { return ACCESS_DENIED; } self.live = true; }
            0x9202 => self.live = false,
            0x9203 => { if !self.live { return 0xA00B; } *out = self.live_picture(384); }
            0x9204 => {
                if !self.live { return 0xA00B; }
                let steps = i64::from(params.get(1).copied().unwrap_or(0)) / 20;
                self.lens = (self.lens + if first == 1 { -steps } else { steps }).clamp(0, 120);
            }
            // Without a card, a photo can only go to the camera's memory.
            0x9207 => { if params != [0xFFFF_FFFF, 1] || self.number(0xD10B) != 1 { return 0x2013; } self.shoot(); self.live = false; }
            GET_OBJECT => match self.memory.get((first as usize).wrapping_sub(1)) { Some(file) => out.clone_from(file), None => return INVALID_HANDLE },
            DELETE_OBJECT => if first as usize >= self.memory.len() { self.memory.clear(); },
            _ => return NOT_SUPPORTED,
        }
        OK
    }

    fn sony(&mut self, operation: u16, params: &[u32], sent: &[u8], out: &mut Vec<u8>) -> u16 {
        let first = params.first().copied().unwrap_or(0);
        if operation == 0x9201 {
            if first != self.connected + 1 { return ACCESS_DENIED; }
            self.connected = first;
            *out = vec![0; 8];
            return OK;
        }
        if operation == 0x9202 && self.connected == 2 { *out = vec![0x2C, 1, 0, 0, 0, 0]; return if first == 300 { OK } else { BAD_VALUE }; }
        if self.connected < 3 { return ACCESS_DENIED; }
        match (operation, first) {
            (0x9205, _) => return self.store(first as u16, sent),
            (0x9207, code) => {
                let &[a, b] = sent else { return BAD_VALUE };
                let value = i16::from_le_bytes([a, b]);
                match code {
                    0xD2C1 => self.pressed.0 = value == 2,
                    0xD2C2 => {
                        if value == 2 && !self.pressed.0 { return ACCESS_DENIED; }
                        if value == 1 && self.pressed.1 { self.shoot(); }
                        self.pressed.1 = value == 2;
                    }
                    0xD2D1 => { if self.number(0x500A) != 1 { return ACCESS_DENIED; } self.lens = (self.lens + i64::from(value)).clamp(0, 120); }
                    _ => return BAD_PROPERTY,
                }
                let focused = if self.pressed.0 { 2 } else { 1 };
                if let Some(setting) = self.settings.get_mut(&0xD213) { setting.value = Value::Number(focused); }
            }
            (0x9209, _) => {
                let waiting = if self.memory.is_empty() { 0 } else { 0x8000 + self.memory.len() as i64 };
                if let Some(setting) = self.settings.get_mut(&0xD215) { setting.value = Value::Number(waiting); }
                out.extend((self.settings.len() as u64).to_le_bytes());
                for code in self.settings.keys() { out.extend(self.describe(*code).unwrap_or_default()); }
            }
            (GET_OBJECT_INFO, 0xFFFF_C001) if !self.memory.is_empty() => *out = vec![0; 52],
            (GET_OBJECT_INFO, 0xFFFF_C002) => *out = vec![0; 52],
            (GET_OBJECT, 0xFFFF_C001) if !self.memory.is_empty() => *out = self.memory.remove(0),
            (GET_OBJECT, 0xFFFF_C002) => *out = self.live_picture(136),
            (GET_OBJECT_INFO | GET_OBJECT, _) => return INVALID_HANDLE,
            _ => return NOT_SUPPORTED,
        }
        OK
    }
}

impl Link for Sim {
    fn run(&mut self, operation: u16, params: &[u32], data: Data<'_>) -> Result<u16, String> {
        let mut answer = Vec::new();
        let sent: &[u8] = if let Data::Send(bytes) = &data { bytes } else { &[] };
        let code = match (operation, self.maker) {
            (GET_DEVICE_INFO, _) => { answer = self.info(); OK }
            (_, Maker::Nikon) => self.nikon(operation, params, sent, &mut answer),
            (_, Maker::Sony) => self.sony(operation, params, sent, &mut answer),
        };
        if let Data::Receive(out) = data { *out = answer; }
        Ok(code)
    }
}

/// A test card with a moving band, blurred by `blur`, as a JPEG.
fn picture(width: usize, height: usize, tick: u32, blur: u32) -> Vec<u8> {
    let band = (tick as usize * 8) % width;
    let contrast = 90 / (blur + 1);
    let mut pixels = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let check = if (x * 32 / width + y * 20 / height).is_multiple_of(2) { contrast } else { 0 } as u8;
            let light = 90 + (y * 60 / height) as u8 + check;
            pixels.extend(if x.abs_diff(band) < width / 24 { [230, 180, 90] } else { [light, light / 2 + 40, 110] });
        }
    }
    let mut compress = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
    compress.set_size(width, height);
    compress.set_quality(80.0);
    compress.set_fastest_defaults();
    compress.start_compress(Vec::new()).and_then(|mut started| { started.write_scanlines(&pixels)?; started.finish() }).unwrap_or_default()
}
