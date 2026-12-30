// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! The whole path of a booth, on the simulated cameras.
use super::{sim::Sim, *};
use std::{cell::RefCell, rc::Rc};

/// Keeps a hand on the simulated camera once it is given to the source.
struct Shared(Rc<RefCell<Sim>>);
impl Link for Shared {
    fn run(&mut self, operation: u16, params: &[u32], data: Data<'_>) -> Result<u16, String> { self.0.borrow_mut().run(operation, params, data) }
}

fn camera(maker: Maker) -> (Rc<RefCell<Sim>>, Source) {
    let sim = Rc::new(RefCell::new(Sim::new(maker)));
    let source = Source::open(maker, Box::new(Shared(Rc::clone(&sim)))).unwrap();
    (sim, source)
}

fn number(sim: &Rc<RefCell<Sim>>, code: u16) -> i64 { sim.borrow().setting(code).number() }

fn shoot(source: &mut Source) {
    let Ok(Captured::Jpeg(jpeg)) = source.capture() else { panic!("no photo") };
    assert_eq!(jpeg_size(&jpeg), Some((2784, 1856)));
    assert_eq!(source.status().photo_size, Some((2784, 1856)));
}

fn whole_path(maker: Maker) {
    let (sim, mut source) = camera(maker);
    let mut buffer = Vec::new();
    assert_eq!(source.read(&mut buffer, true), Ok((1024, 680)));
    assert!(source.last_jpeg().is_some_and(|jpeg| jpeg.starts_with(&[0xFF, 0xD8, 0xFF])));
    source.focus();
    shoot(&mut source);
    assert_eq!(source.read(&mut buffer, false), Ok((1024, 680)), "live view back after the photo");
    sim.borrow_mut().raw_too = true;
    shoot(&mut source);
    shoot(&mut source);
    // Sleep and wake.
    if source.set_idle(true) { assert!(!source.set_idle(false)); }
    assert!(source.read(&mut buffer, true).is_ok());
}

#[test]
fn a_nikon_shows_shoots_and_sleeps() {
    whole_path(Maker::Nikon);
    let (sim, source) = camera(Maker::Nikon);
    assert_eq!(source.status(), SourceStatus { model: "Nikon Z 50".into(), power: Power::Battery(80), photo_size: None });
    assert_eq!((number(&sim, 0xD10B), number(&sim, 0x5004), number(&sim, 0xD1AC)), (1, 5, 3), "computer, best JPEG, largest live view");
    assert_eq!(sim.borrow().setting(0x5003), Value::Text("2784x1856".into()));
    drop(source);
    assert_eq!(number(&sim, 0xD10B), 0, "the camera saves to its card again");
}

#[test]
fn a_sony_shows_and_shoots() {
    whole_path(Maker::Sony);
    let (sim, source) = camera(Maker::Sony);
    assert_eq!((source.status().model.as_str(), source.status().power), ("Sony ILCE-6700", Power::Battery(64)));
    assert_eq!([0xD25A, 0xD222, 0xD253, 0xD203].map(|code| number(&sim, code)), [1, 1, 3, 3], "computer first, no card, JPEG, small photos");
}

#[test]
fn settings_follow_the_operator_on_both() {
    for (maker, shutter, iso_auto) in [(Maker::Nikon, 0xD100, (0xD16A, 1)), (Maker::Sony, 0xD20D, (0xD21E, 0xFF_FFFF))] {
        let (sim, mut source) = camera(maker);
        // M: BoothSoft chooses the exposure, as with a Canon.
        source.set_tuning(&Tuning::new()).unwrap();
        source.set_brightness(0).unwrap();
        assert_eq!((number(&sim, shutter), number(&sim, 0x5007), number(&sim, iso_auto.0)), (0x0001_003C, 280, iso_auto.1), "{maker:?}: 1/60 s, widest, ISO auto");
        source.set_brightness(3).unwrap();
        assert_eq!(number(&sim, shutter), 0x0001_001E, "{maker:?}: +1 = 1/30 s");
        let controls = source.controls();
        assert_eq!(controls.mode, "M");
        let labels = |control| controls.items.iter().find(|s| s.control == control).unwrap().options.iter().map(|(_, l)| l.clone()).collect::<Vec<_>>();
        assert_eq!(labels(Control::Iso), ["Auto", "100", "200", "400", "800", "1600", "3200"]);
        assert_eq!(labels(Control::Aperture)[..2], ["f/2.8", "f/4"]);
        assert_eq!(labels(Control::Shutter)[..4], ["1/30 s", "1/40 s", "1/50 s", "1/60 s"]);
        // Chosen by hand, then given up.
        let chosen: Tuning = [("iso".to_owned(), 400), ("white_balance".to_owned(), 0x8010), ("shutter".to_owned(), 0x0001_0064)].into();
        source.set_tuning(&chosen).unwrap();
        assert_eq!((number(&sim, shutter), number(&sim, 0x5005)), (0x0001_0064, 0x8010));
        assert!(source.set_brightness(1).is_err(), "speed chosen by hand");
        source.set_tuning(&Tuning::new()).unwrap();
        source.set_brightness(0).unwrap();
        assert_eq!((number(&sim, shutter), number(&sim, 0x5005), number(&sim, iso_auto.0)), (0x0001_003C, 2, iso_auto.1));
        // A value from another camera is refused, not written.
        assert!(source.set_tuning(&[("iso".to_owned(), 0x48)].into()).is_err());
    }
}

#[test]
fn the_lens_moves_and_sony_asks_for_manual_focus() {
    let (_, mut nikon) = camera(Maker::Nikon);
    assert!(nikon.controls().zoom);
    nikon.set_zoom(true);
    nikon.drive_lens(3).unwrap();
    nikon.drive_lens(-1).unwrap();
    let (_, mut sony) = camera(Maker::Sony);
    assert!(sony.drive_lens(1).unwrap_err().contains("MF"));
}

#[test]
fn numbers_are_read_like_the_makers_write_them() {
    assert_eq!([0x0001_003C, 0x000A_000D, 0x0014_000A, 0xFFFF_FFFF, 0].map(shutter_label),
        [Some("1/60 s".to_owned()), Some("0.8 s".into()), Some("2 s".into()), None, None]);
    assert_eq!(aperture_label(280).as_deref(), Some("f/2.8"));
    let header = [6, 0, 0, 0, 0xFF, 0xD8, 0xFF, 0xD8, 0xFF, 0xE0];
    assert_eq!(jpeg_start(&header), Some(6));
    assert_eq!(jpeg_start(&header[..5]), None);
}
