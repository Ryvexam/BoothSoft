// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Several photos on one 10×15 print (« Montage », `docs/specs/COLLAGE.md`).
//!
//! Pure geometry plus one composition function, run by the photo worker. The screens use
//! the same cells to show guests what each photo will keep, and maintenance to draw the
//! choice of layouts.
use crate::{compositor::{self, FrameRef, Window}, image_io};
use ab_glyph::{point, Font, FontRef, ScaleFont};
use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};

/// Also the interface's bold font (`kiosk/ui.rs`): embedded once.
pub const BOLD_FONT: &[u8] = include_bytes!("../assets/fonts/DMSans_700Bold.ttf");

const PAPER: Rgb<u8> = Rgb([255, 255, 255]);
const INK: Rgb<u8> = Rgb([45, 45, 48]);
const CUT_LINE: Rgb<u8> = Rgb([200, 200, 200]);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CollageLayout {
    /// Two photos side by side (one above the other on a portrait print).
    Two,
    /// Four equal photos, two by two.
    #[default]
    Four,
    /// One large photo and three thumbnails.
    Thumbnails,
    /// The same strip of three photos twice, to cut in the middle. Always a portrait sheet.
    Strips,
}

/// One photo on the sheet: which one, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell { pub photo: u8, pub area: Window }

impl CollageLayout {
    pub const ALL: [Self; 4] = [Self::Two, Self::Four, Self::Thumbnails, Self::Strips];

    /// Photos to take.
    pub fn photos(self) -> u8 {
        match self { Self::Two => 2, Self::Four | Self::Thumbnails => 4, Self::Strips => 3 }
    }

    /// The sheet to compose on: the frame of the other prints, or for strips (cut in two,
    /// so no frame fits) a plain portrait sheet.
    pub fn sheet(self, frame: Option<&FrameRef>) -> FrameRef {
        match (self, frame) {
            (Self::Strips, _) => FrameRef::plain(1200, 1800),
            (_, Some(frame)) => frame.clone(),
            (_, None) => FrameRef::plain(1800, 1200),
        }
    }

    /// Cells inside the frame's photo window, or inside the sheet minus a white margin when
    /// the photo area is the whole sheet (printers trim a millimetre or two at the edges).
    /// `footer`: strips keep room for a line of text under their photos.
    pub fn cells(self, width: u32, height: u32, window: Window, footer: bool) -> Vec<Cell> {
        let short = width.min(height);
        let (margin, gap) = (short / 28, short / 50);
        let area = if window == Window::full(width, height) { inset(window, margin) } else { window };
        let cell = |photo, area| Cell { photo, area };
        let wide = area.width >= area.height;
        match self {
            Self::Two => split(area, 2, gap, !wide).into_iter().zip(0..).map(|(a, i)| cell(i, a)).collect(),
            Self::Four => split(area, 2, gap, true).into_iter().flat_map(|row| split(row, 2, gap, false))
                .zip(0..).map(|(a, i)| cell(i, a)).collect(),
            Self::Thumbnails => {
                // Thumbnails take a quarter of the long side: beside the large photo, or under it.
                let small = if wide { area.width } else { area.height } / 4;
                let (large, strip) = if wide {
                    (Window { width: area.width - small - gap, ..area }, Window { x: area.x + area.width - small, width: small, ..area })
                } else {
                    (Window { height: area.height - small - gap, ..area }, Window { y: area.y + area.height - small, height: small, ..area })
                };
                std::iter::once(large).chain(split(strip, 3, gap, wide)).zip(0..).map(|(a, i)| cell(i, a)).collect()
            }
            Self::Strips => {
                let half = Window { x: 0, y: 0, width: width / 2, height };
                [half, Window { x: width - half.width, ..half }].into_iter().flat_map(|half| {
                    let mut strip = inset(half, margin);
                    if footer { strip.height -= footer_height(height); }
                    split(strip, 3, gap, true).into_iter().zip(0..).map(|(a, i)| cell(i, a)).collect::<Vec<_>>()
                }).collect()
            }
        }
    }

    /// Shape (width, height) printed for photo `index`: what the live view must show.
    pub fn photo_shape(self, sheet: &FrameRef, footer: bool, index: u8) -> (u32, u32) {
        self.cells(sheet.width, sheet.height, sheet.window, footer).iter().find(|c| c.photo == index)
            .map_or((sheet.width, sheet.height), |c| (c.area.width, c.area.height))
    }
}

fn footer_height(sheet_height: u32) -> u32 { sheet_height / 12 }

fn inset(w: Window, by: u32) -> Window {
    Window { x: w.x + by, y: w.y + by, width: w.width.saturating_sub(2 * by).max(1), height: w.height.saturating_sub(2 * by).max(1) }
}

/// Equal parts of an area, stacked (`rows`) or side by side, `gap` pixels apart.
fn split(area: Window, parts: u32, gap: u32, rows: bool) -> Vec<Window> {
    let length = if rows { area.height } else { area.width };
    let size = (length.saturating_sub(gap * (parts - 1)) / parts).max(1);
    (0..parts).map(|i| {
        let at = i * (size + gap);
        if rows { Window { y: area.y + at, height: size, ..area } } else { Window { x: area.x + at, width: size, ..area } }
    }).collect()
}

/// Everything the photo worker needs to make one collage.
#[derive(Debug, Clone)]
pub struct Collage {
    pub layout: CollageLayout,
    pub sheet: FrameRef,
    /// Event name printed under each strip; empty: none.
    pub footer: String,
    /// Saved photos (filter already applied), in the order they were taken.
    pub photos: Vec<PathBuf>,
}

impl Collage {
    /// Decodes the photos one at a time, only as large as their cell. With fewer photos than
    /// cells (one was lost), the others are repeated: guests always get a full print.
    pub fn compose(&self) -> io::Result<RgbImage> {
        if self.photos.is_empty() { return Err(io::Error::new(io::ErrorKind::InvalidInput, "No photo for the collage")); }
        let (width, height) = (self.sheet.width, self.sheet.height);
        let footer = self.layout == CollageLayout::Strips && !self.footer.is_empty();
        let cells = self.layout.cells(width, height, self.sheet.window, footer);
        let mut canvas = RgbImage::from_pixel(width, height, PAPER);
        for photo in 0..self.layout.photos() {
            let path = &self.photos[usize::from(photo) % self.photos.len()];
            let mine = || cells.iter().filter(|c| c.photo == photo).map(|c| c.area);
            let Some(first) = mine().next() else { continue; };
            let image = image_io::decode_jpeg_at_least(&fs::read(path)?, image_io::MinSize::Cover(first.width, first.height))?;
            let placed = compositor::cover(&image, first.width, first.height);
            drop(image);
            for area in mine() { compositor::paste(&mut canvas, &placed, area.x, area.y); }
        }
        if self.layout == CollageLayout::Strips {
            if footer {
                let half = width / 2;
                let band = footer_height(height);
                let y = height - height.min(width) / 28 - band;
                for x in [0, width - half] { write_centred(&mut canvas, &self.footer, Window { x: x + half / 12, y, width: half - half / 6, height: band }); }
            }
            // Dashes to cut along.
            for y in (0..height).filter(|y| y % 36 < 18) {
                for x in width / 2 - 1..=width / 2 { canvas.put_pixel(x, y, CUT_LINE); }
            }
        }
        self.sheet.overlay(canvas)
    }
}

/// One line of text in the middle of an area, as large as fits. A name the font cannot write
/// entirely (emoji, other scripts) loses only those characters.
fn write_centred(canvas: &mut RgbImage, text: &str, area: Window) {
    let Ok(font) = FontRef::try_from_slice(BOLD_FONT) else { return; };
    let text: String = text.chars().filter(|c| c.is_whitespace() || font.glyph_id(*c).0 != 0).collect();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() { return; }
    let measure = |size: f32| {
        let font = font.as_scaled(size);
        let mut last = None;
        text.chars().map(|c| {
            let id = font.glyph_id(c);
            let kern = last.replace(id).map_or(0.0, |l| font.kern(l, id));
            kern + font.h_advance(id)
        }).sum::<f32>()
    };
    let largest = area.height as f32 * 0.42;
    let size = largest.min(largest * area.width as f32 / measure(largest).max(1.0));
    let scaled = font.as_scaled(size);
    let mut x = area.x as f32 + (area.width as f32 - measure(size)) / 2.0;
    let baseline = area.y as f32 + (area.height as f32 + scaled.ascent() + scaled.descent()) / 2.0;
    let mut last = None;
    for c in text.chars() {
        let id = scaled.glyph_id(c);
        x += last.replace(id).map_or(0.0, |l| scaled.kern(l, id));
        if let Some(outline) = font.outline_glyph(id.with_scale_and_position(size, point(x, baseline))) {
            let bounds = outline.px_bounds();
            outline.draw(|gx, gy, coverage| {
                let (px, py) = (bounds.min.x + gx as f32, bounds.min.y + gy as f32);
                if px < 0.0 || py < 0.0 { return; }
                if let Some(pixel) = canvas.get_pixel_mut_checked(px as u32, py as u32) {
                    for channel in 0..3 {
                        let (from, to) = (f32::from(pixel[channel]), f32::from(INK[channel]));
                        pixel[channel] = (from + (to - from) * coverage.min(1.0)).round() as u8;
                    }
                }
            });
        }
        x += scaled.h_advance(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLOURS: [[u8; 3]; 4] = [[220, 30, 30], [30, 200, 40], [40, 60, 220], [230, 200, 30]];

    fn photos(name: &str, count: usize) -> (PathBuf, Vec<PathBuf>) {
        let root = std::env::temp_dir().join(format!("boothsoft-collage-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let paths = COLOURS.iter().take(count).enumerate().map(|(i, colour)| {
            let image = RgbImage::from_pixel(1280, 720, Rgb(*colour));
            let path = root.join(format!("{i}.jpg"));
            fs::write(&path, image_io::encode_jpeg(image.as_raw(), 1280, 720, 92).unwrap()).unwrap();
            path
        }).collect();
        (root, paths)
    }

    fn near(a: Rgb<u8>, b: [u8; 3]) -> bool { a.0.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 12) }

    #[test]
    fn cells_stay_in_the_window_without_overlapping() {
        for (w, h) in [(1800, 1200), (1200, 1800)] {
            for window in [Window::full(w, h), Window { x: 96, y: 150, width: w - 200, height: h - 320 }] {
                for layout in CollageLayout::ALL {
                    if layout == CollageLayout::Strips && w > h { continue; }
                    for footer in [false, true] {
                        let cells = layout.cells(w, h, window, footer);
                        let area = if layout == CollageLayout::Strips { Window::full(w, h) } else { window };
                        for (i, a) in cells.iter().enumerate() {
                            let a = a.area;
                            assert!(a.width > 200 && a.height > 200, "{layout:?} {a:?}");
                            assert!(a.x >= area.x && a.y >= area.y && a.x + a.width <= area.x + area.width && a.y + a.height <= area.y + area.height, "{layout:?} {a:?}");
                            for b in cells.iter().skip(i + 1).map(|c| c.area) {
                                assert!(a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y, "{layout:?} {a:?} {b:?}");
                            }
                        }
                        for photo in 0..layout.photos() { assert!(cells.iter().any(|c| c.photo == photo)); }
                    }
                }
            }
        }
    }

    #[test]
    fn every_photo_is_printed_in_its_cell() {
        let (root, paths) = photos("cells", 4);
        for layout in CollageLayout::ALL {
            let sheet = layout.sheet(None);
            let collage = Collage { layout, sheet: sheet.clone(), footer: String::new(), photos: paths[..usize::from(layout.photos())].to_vec() };
            let print = collage.compose().unwrap();
            assert_eq!(print.dimensions(), (sheet.width, sheet.height));
            for cell in layout.cells(sheet.width, sheet.height, sheet.window, false) {
                let a = cell.area;
                assert!(near(*print.get_pixel(a.x + a.width / 2, a.y + a.height / 2), COLOURS[usize::from(cell.photo)]), "{layout:?} photo {}", cell.photo);
            }
            assert_eq!(*print.get_pixel(2, 2), PAPER);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_lost_photo_leaves_no_hole() {
        let (root, paths) = photos("lost", 3);
        let layout = CollageLayout::Four;
        let sheet = layout.sheet(None);
        let print = Collage { layout, sheet: sheet.clone(), footer: String::new(), photos: paths }.compose().unwrap();
        let last = layout.cells(sheet.width, sheet.height, sheet.window, false)[3].area;
        assert!(near(*print.get_pixel(last.x + 50, last.y + 50), COLOURS[0]));
        assert!(Collage { layout, sheet, footer: String::new(), photos: Vec::new() }.compose().is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn both_strips_are_identical_and_carry_the_event_name() {
        let (root, paths) = photos("strips", 3);
        let layout = CollageLayout::Strips;
        let make = |footer: &str| Collage { layout, sheet: layout.sheet(None), footer: footer.into(), photos: paths.clone() }.compose().unwrap();
        let print = make("Mariage Léa & Hugo 💍");
        assert_eq!(print.dimensions(), (1200, 1800));
        let mut ink = 0;
        // The first two columns of the right strip carry the cut line.
        for y in 0..1800 { for x in 2..590 {
            // Same picture; the letters' soft edges may round one level apart.
            let (left, right) = (print.get_pixel(x, y), print.get_pixel(x + 600, y));
            assert!(left.0.iter().zip(right.0).all(|(l, r)| l.abs_diff(r) <= 2), "{x},{y}: {left:?} {right:?}");
            if y > 1600 && near(*print.get_pixel(x, y), INK.0) { ink += 1; }
        } }
        assert!(ink > 500, "the name is written: {ink}");
        // A very long name shrinks instead of leaving its strip.
        let long = make(&"Anniversaire de mariage ".repeat(5));
        for y in 1600..1800 { assert_eq!(*long.get_pixel(5, y), PAPER); }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_frame_stays_on_top() {
        use image::{Rgba, RgbaImage};
        let (root, paths) = photos("frame", 4);
        let window = Window { x: 100, y: 100, width: 1600, height: 900 };
        let mut frame = RgbaImage::from_pixel(1800, 1200, Rgba([10, 90, 60, 255]));
        for y in 100..1000 { for x in 100..1700 { frame.put_pixel(x, y, Rgba([0, 0, 0, 0])); } }
        let file = root.join("frame.png");
        frame.save(&file).unwrap();
        let sheet = FrameRef::open(&file).unwrap();
        assert_eq!(sheet.window, window);
        let print = Collage { layout: CollageLayout::Four, sheet, footer: String::new(), photos: paths }.compose().unwrap();
        assert_eq!(print.get_pixel(50, 50).0, [10, 90, 60]);
        assert!(near(*print.get_pixel(110, 110), COLOURS[0]) && near(*print.get_pixel(1690, 990), COLOURS[3]));
        fs::remove_dir_all(root).unwrap();
    }
}
