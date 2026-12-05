// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Estimated paper left in the printer (`docs/specs/PRINTER_STATUS.md`).
//!
//! Dye-sublimation printers take a roll and a ribbon that end together after a fixed
//! number of prints (the roll's capacity, set in maintenance). The booth counts the
//! prints confirmed since the roll was changed, so it can say « bientôt fini » before
//! the printer stops. Changing the roll resets the count: by hand in maintenance, or by
//! itself when the printer comes back after reporting paper or ribbon out.

use crate::durable_file;
use serde::{Deserialize, Serialize};
use std::{io, path::Path};

/// Below this many prints left, the booth warns.
pub const LOW: u32 = 10;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaperCounter {
    /// Prints confirmed since the roll was changed.
    pub printed: u32,
    /// When the roll was changed (`YYYY-MM-DD HH:MM`, local time), for maintenance.
    #[serde(default)]
    pub changed: String,
}

const FILE: &str = "paper.json";

impl PaperCounter {
    pub fn open(root: &Path) -> Self {
        durable_file::read_limited(&root.join(FILE), 4096).ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    pub fn save(&self, root: &Path) -> io::Result<()> {
        durable_file::replace(&root.join(FILE), &serde_json::to_vec(self).map_err(io::Error::other)?)
    }

    /// Prints left in a roll of `capacity` (`None` when the capacity is not set).
    pub fn left(&self, capacity: u16) -> Option<u32> {
        (capacity > 0).then(|| u32::from(capacity).saturating_sub(self.printed))
    }

    pub fn printed_one(&mut self) { self.printed = self.printed.saturating_add(1); }

    pub fn roll_changed(&mut self) {
        self.printed = 0;
        self.changed = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_down_from_the_roll_and_survives_a_restart() {
        let root = std::env::temp_dir().join(format!("boothsoft-paper-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut paper = PaperCounter::open(&root);
        assert_eq!(paper.left(150), Some(150));
        assert_eq!(paper.left(0), None, "capacity not set: no estimate");
        for _ in 0..145 { paper.printed_one(); }
        paper.save(&root).unwrap();
        let reopened = PaperCounter::open(&root);
        assert_eq!(reopened.left(150), Some(5));
        assert!(reopened.left(150).unwrap() <= LOW);
        let mut changed = reopened;
        changed.roll_changed();
        assert_eq!(changed.left(150), Some(150));
        let _ = std::fs::remove_dir_all(&root);
    }
}
