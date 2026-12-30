// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Photo printers the booth knows (`COMPATIBILITY.md`, `docs/specs/PRINTER_STATUS.md`).
//!
//! Every printer goes through its maker's driver. Knowing the model adds what the
//! driver does not say: which of its paper sizes is the plain 10×15, how many prints
//! a roll gives, and where the printer opens to change paper and ribbon.
//! One more printer = one more line in `MODELS`.

/// Where paper and ribbon are changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loading {
    /// Ribbon under a top door, paper at the front behind the trash box.
    Top,
    /// The whole front swings down.
    FrontDoor,
    /// The mechanism slides out of the front.
    FrontDrawer,
}

#[derive(Debug, PartialEq)]
pub struct PrinterModel {
    /// Stored in the settings (`printer_model`).
    pub id: &'static str,
    pub name: &'static str,
    /// Found in the queue's or the driver's name, once reduced to letters and digits.
    keys: &'static [&'static str],
    /// 10×15 prints in one roll, from the maker; 0 = not known here.
    pub roll: u16,
    pub loading: Loading,
    /// Width, height, depth in millimetres, for the drawing.
    pub size: (f32, f32, f32),
}

const fn model(id: &'static str, name: &'static str, keys: &'static [&'static str], roll: u16, loading: Loading, size: (f32, f32, f32)) -> PrinterModel {
    PrinterModel { id, name, keys, roll, loading, size }
}

pub const MODELS: [PrinterModel; 12] = [
    model("dnp-qw410", "DNP QW410", &["QW410"], 150, Loading::Top, (280.0, 300.0, 370.0)),
    model("dnp-rx1hs", "DNP DS-RX1HS", &["DSRX1", "RX1HS"], 700, Loading::FrontDoor, (322.0, 281.0, 351.0)),
    model("dnp-ds620", "DNP DS620", &["DS620"], 400, Loading::FrontDrawer, (275.0, 170.0, 366.0)),
    model("citizen-cx-02", "Citizen CX-02", &["CX02"], 400, Loading::FrontDrawer, (322.0, 170.0, 366.0)),
    model("citizen-cy-02", "Citizen CY-02", &["CY02"], 700, Loading::FrontDoor, (322.0, 281.0, 351.0)),
    model("citizen-cz-01", "Citizen CZ-01", &["CZ01"], 150, Loading::Top, (280.0, 300.0, 370.0)),
    model("hiti-p525l", "HiTi P525L / P520L", &["P525L", "P520L"], 500, Loading::FrontDoor, (327.0, 300.0, 359.0)),
    model("sinfonia-cs2", "Sinfonia CS2", &["S6145", "COLORSTREAMCS2", "SINFONIACS2", "SHINKOCS2"], 300, Loading::FrontDrawer, (272.0, 168.0, 338.0)),
    model("sinfonia-s3", "Sinfonia S3", &["S2245", "COLORSTREAMS3", "SINFONIAS3", "SHINKOS3"], 900, Loading::FrontDoor, (290.0, 345.0, 375.0)),
    model("mitsubishi-d70", "Mitsubishi CP-D70DW / D707DW", &["CPD70", "CPD707", "D70D", "D70D707"], 400, Loading::FrontDrawer, (275.0, 170.0, 366.0)),
    model("mitsubishi-d90", "Mitsubishi CP-D90DW", &["CPD90", "D90D"], 400, Loading::FrontDoor, (275.0, 237.0, 365.0)),
    model("mitsubishi-m1", "Mitsubishi CP-M1", &["CPM1"], 0, Loading::FrontDrawer, (275.0, 170.0, 366.0)),
];

pub fn by_id(id: &str) -> Option<&'static PrinterModel> { MODELS.iter().find(|m| m.id == id) }

/// The model behind a print queue, from its name (free text, sometimes renamed by the
/// operator) or its driver's name.
pub fn recognise(names: &[&str]) -> Option<&'static PrinterModel> {
    names.iter().find_map(|name| {
        let plain: String = name.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect();
        MODELS.iter().find(|m| m.keys.iter().any(|key| plain.match_indices(key).any(|(at, _)| {
            // « CP-M15 » is not a CP-M1, and the CX-02W only takes 20 cm paper.
            plain[at + key.len()..].chars().next().is_none_or(|next| !next.is_ascii_digit() && !(m.id == "citizen-cx-02" && next == 'W'))
        })))
    })
}

/// One paper size offered by a driver.
#[derive(Clone, Debug, PartialEq)]
pub struct PaperSize {
    /// What the system wants back to choose it.
    pub id: String,
    pub name: String,
    /// Tenths of a millimetre, either way round.
    pub width: i32,
    pub height: i32,
}

impl PaperSize {
    /// 10×15 (4×6 inches), with or without the few millimetres trimmed by the printer.
    pub fn is_10x15(&self) -> bool {
        let (short, long) = (self.width.min(self.height), self.width.max(self.height));
        // The proportions rule out A6 (105 × 148).
        (980..=1080).contains(&short) && (1480..=1640).contains(&long) && long * 100 >= short * 144
    }

    /// Cut into strips or several pictures, or a smaller picture on the same sheet
    /// (3.375×6 and 3.75×6 on a DS620): never what the booth prints.
    fn split(&self) -> bool {
        let text: String = format!("{} {}", self.id, self.name).to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
        ["div", "x2", "*2", "x3", "*3", "2x6", "6x2", "strip", "split", "2up", "3.375", "3.75"].iter().any(|word| text.contains(word))
    }
}

/// The paper to ask for, or `None` to leave the driver on its own setting: when it is
/// already a plain 10×15, or when it offers none.
pub fn choose_paper<'a>(papers: &'a [PaperSize], current: Option<&str>) -> Option<&'a PaperSize> {
    let plain = |p: &&PaperSize| p.is_10x15() && !p.split();
    if papers.iter().filter(|p| Some(p.id.as_str()) == current).any(|p| plain(&p)) { return None; }
    // DNP and Citizen list « (6x4) » and « PR (4x6) », same size: they advise the first.
    let named = |p: &PaperSize| ["4x6", "6x4", "10x15", "15x10", "w288h432"].iter().any(|size| p.name.to_lowercase().replace(' ', "").contains(size));
    papers.iter().filter(plain).min_by_key(|p| (!named(p), p.name.trim_start().to_uppercase().starts_with("PR")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper(id: &str, name: &str, width: i32, height: i32) -> PaperSize {
        PaperSize { id: id.into(), name: name.into(), width, height }
    }

    #[test]
    fn queues_and_drivers_are_recognised() {
        let id = |names: &[&str]| recognise(names).map(|m| m.id);
        for (name, expected) in [
            ("DP-QW410", "dnp-qw410"), ("DNP DS-RX1", "dnp-rx1hs"), ("DS-RX1HS (Copy 1)", "dnp-rx1hs"), ("Dai_Nippon_Printing_DS620", "dnp-ds620"),
            ("DP-DS620", "dnp-ds620"), ("CITIZEN CX-02", "citizen-cx-02"), ("CITIZEN CX-02S", "citizen-cx-02"), ("Citizen CY-02", "citizen-cy-02"),
            ("CITIZEN CZ-01", "citizen-cz-01"), ("HiTi P525L", "hiti-p525l"), ("HiTi P520L", "hiti-p525l"), ("Sinfonia CHC-S6145/CS2", "sinfonia-cs2"),
            ("Sinfonia CHC-S2245/S3", "sinfonia-s3"), ("Color Stream CS2", "sinfonia-cs2"), ("MITSUBISHI CP-D70DW", "mitsubishi-d70"),
            ("Mitsubishi CP60D70D707D", "mitsubishi-d70"), ("Mitsubishi CP-D707DW", "mitsubishi-d70"), ("MITSUBISHI CP-D90DW-P", "mitsubishi-d90"), ("mitsubishi-d90dw", "mitsubishi-d90"), ("Mitsubishi CP-M1", "mitsubishi-m1"),
        ] { assert_eq!(id(&[name]), Some(expected), "{name}"); }
        // Renamed queue: the driver's name says it.
        assert_eq!(id(&["Borne 1", "DP-DS620"]), Some("dnp-ds620"));
        for other in ["Microsoft Print to PDF", "CITIZEN CX-02W", "Mitsubishi CP-M15", "Shinko CHC-S2145", "HP LaserJet P2055", ""] { assert_eq!(id(&[other]), None, "{other}"); }
        assert!(MODELS.iter().all(|m| by_id(m.id) == Some(m)));
    }

    #[test]
    fn the_plain_10x15_is_chosen_whatever_the_driver_was_left_on() {
        // Names and sizes of the Citizen CX-02 driver manual.
        let citizen = [paper("1", "(5x3.5)", 1311, 921), paper("2", "PR (4x6)", 1050, 1561), paper("3", "(6x4)", 1561, 1050),
            paper("4", "(6x4.5)", 1561, 1173), paper("5", "(6x8)", 1561, 2062), paper("6", "(6x4) x 2", 1561, 1050)];
        let chosen = |papers: &[PaperSize], current: &str| choose_paper(papers, Some(current)).map(|p| p.id.clone());
        assert_eq!(chosen(&citizen, "5").as_deref(), Some("3"), "left on 6x8");
        assert_eq!(chosen(&citizen, "6").as_deref(), Some("3"), "left on two pictures");
        assert_eq!(chosen(&citizen, "3"), None, "already right");
        assert_eq!(chosen(&citizen, "2"), None, "the operator's choice of the same size is kept");
        let ds620 = [paper("1", "3.375x6", 1050, 1626), paper("2", "Photo", 1050, 1626), paper("3", "4x6", 1050, 1626)];
        assert_eq!(chosen(&ds620, "1").as_deref(), Some("3"), "same sheet, smaller picture");
        assert_eq!(chosen(&[paper("9", "A4", 2100, 2970), paper("70", "A6", 1050, 1480)], "9"), None, "no 10×15: driver untouched");
    }
}
