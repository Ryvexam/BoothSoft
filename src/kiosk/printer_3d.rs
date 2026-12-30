// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Animated 3D printer on the printer card (`docs/specs/PRINTER_STATUS.md`): shows
//! where to act — the top door opening, the ribbon, the trash box and the paper roll
//! coming out. A tiny flat-shaded renderer (boxes and cylinders, painter's algorithm,
//! drawn with egui polygons): no 3D engine, no texture. It only runs while a card
//! that needs it is shown, at 15 images/s.
//!
//! The model is recognised or chosen in maintenance (Impression › Modèle d'imprimante):
//! a generic dye-sublimation printer, or one of `printer_models.rs` with its size and
//! the way it opens (from the top, a front door, a front drawer).

use crate::printer_models::{Loading, PrinterModel};
use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke};

type V3 = [f32; 3];

fn loading(model: Option<&PrinterModel>) -> Loading { model.map_or(Loading::Top, |m| m.loading) }

/// What the animation shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Guide {
    /// Change the roll and the ribbon (they go together).
    Media,
    /// Close the top door and push the trash box back in.
    Close,
    /// Open the top door and remove the stuck sheet.
    Jam,
}

/// Steps shown one after the other under the model (same timing as the animation).
pub fn steps(model: Option<&PrinterModel>, guide: Guide) -> Vec<&'static str> {
    if loading(model) != Loading::Top {
        return match guide {
            Guide::Media => vec![
                crate::tr!(fr: "1 · Ouvrez l’avant de l’imprimante (levier ou bouton)", en: "1 · Open the front of the printer (lever or button)"),
                crate::tr!(fr: "2 · Retirez le bac à déchets et videz-le", en: "2 · Take out the scrap box and empty it"),
                crate::tr!(fr: "3 · Changez le rouleau et le ruban, toujours ensemble", en: "3 · Change the roll and the ribbon, always together"),
                crate::tr!(fr: "4 · Remettez le bac, puis refermez l’avant", en: "4 · Put the box back, then close the front"),
            ],
            Guide::Close => vec![crate::tr!(fr: "Refermez bien l’avant et remettez le bac à déchets", en: "Close the front firmly and put the scrap box back")],
            Guide::Jam => vec![
                crate::tr!(fr: "1 · Ouvrez l’avant de l’imprimante (levier ou bouton)", en: "1 · Open the front of the printer (lever or button)"),
                crate::tr!(fr: "2 · Retirez délicatement la feuille coincée, refermez", en: "2 · Gently remove the stuck sheet, close"),
            ],
        };
    }
    match guide {
        Guide::Media => vec![
            crate::tr!(fr: "1 · Tirez le levier devant : le capot du dessus s’ouvre", en: "1 · Pull the front lever: the top door opens"),
            crate::tr!(fr: "2 · Changez le ruban, puis refermez le capot", en: "2 · Change the ribbon, then close the top door"),
            crate::tr!(fr: "3 · Retirez le bac à déchets (en bas, devant)", en: "3 · Remove the trash box (front, bottom)"),
            crate::tr!(fr: "4 · Sortez le support, changez le rouleau, remettez tout", en: "4 · Pull out the holder, change the roll, put everything back"),
        ],
        Guide::Close => vec![crate::tr!(fr: "Refermez le capot du dessus et remettez le bac à déchets", en: "Close the top door and put the trash box back")],
        Guide::Jam => vec![
            crate::tr!(fr: "1 · Ouvrez le capot du dessus (levier devant)", en: "1 · Open the top door (front lever)"),
            crate::tr!(fr: "2 · Retirez délicatement la feuille coincée, refermez", en: "2 · Gently remove the stuck sheet, close"),
        ],
    }
}

/// Length of one loop of the animation, in seconds.
pub fn loop_seconds(guide: Guide) -> f32 {
    match guide { Guide::Media => 8.0, Guide::Close => 3.0, Guide::Jam => 5.0 }
}

/// Index of the step being shown at time `t`.
pub fn step_at(guide: Guide, t: f32) -> usize {
    let p = (t % loop_seconds(guide)) / loop_seconds(guide);
    let count = steps(None, guide).len();
    ((p * count as f32) as usize).min(count - 1)
}

struct Poly {
    points: Vec<V3>,
    color: Color32,
    /// Drawn later than its distance says (a wall hiding what is inside).
    nearer: f32,
}

/// Moving parts at time t: (top door angle in degrees, trash box out, holder out, ribbon up), 0..1.
fn pose(guide: Guide, t: f32) -> (f32, f32, f32, f32) {
    let ease = |x: f32| { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
    let span = |t: f32, a: f32, b: f32| ease((t - a) / (b - a));
    let t = t % loop_seconds(guide);
    match guide {
        Guide::Media => {
            let door = span(t, 0.3, 1.3) - span(t, 3.2, 4.0);
            let ribbon = span(t, 1.5, 2.2) - span(t, 2.5, 3.1);
            let trash = span(t, 4.2, 5.0) - span(t, 7.0, 7.6);
            let holder = span(t, 5.1, 5.9) - span(t, 6.4, 7.0);
            (door * 100.0, trash, holder, ribbon)
        }
        Guide::Close => {
            let closing = 1.0 - span(t, 0.4, 1.6);
            (closing * 100.0, closing, 0.0, 0.0)
        }
        Guide::Jam => {
            let door = span(t, 0.3, 1.3) - span(t, 3.6, 4.4);
            (door * 100.0, 0.0, 0.0, 0.0)
        }
    }
}

fn shade(color: Color32, light: f32) -> Color32 {
    let k = 0.55 + 0.45 * light.clamp(0.0, 1.0);
    Color32::from_rgb((f32::from(color.r()) * k) as u8, (f32::from(color.g()) * k) as u8, (f32::from(color.b()) * k) as u8)
}

fn cuboid(min: V3, max: V3, color: Color32, out: &mut Vec<Poly>) {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let faces: [[V3; 4]; 6] = [
        [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]],
        [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
        [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
        [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
    ];
    out.extend(faces.into_iter().map(|f| Poly { points: f.to_vec(), color, nearer: 0.0 }));
}

/// Cylinder along x, 12 sides.
fn cylinder_x(center: V3, radius: f32, half: f32, color: Color32, out: &mut Vec<Poly>) {
    const N: usize = 12;
    let ring = |x: f32| -> Vec<V3> {
        (0..N).map(|i| {
            let a = i as f32 / N as f32 * std::f32::consts::TAU;
            [x, center[1] + radius * a.sin(), center[2] + radius * a.cos()]
        }).collect()
    };
    let (left, right) = (ring(center[0] - half), ring(center[0] + half));
    for i in 0..N {
        let j = (i + 1) % N;
        out.push(Poly { points: vec![left[i], left[j], right[j], right[i]], color, nearer: 0.0 });
    }
    out.push(Poly { points: left, color: shade(color, 0.6), nearer: 0.0 });
    out.push(Poly { points: right, color: shade(color, 0.6), nearer: 0.0 });
}

fn transform(polys: &mut [Poly], f: impl Fn(V3) -> V3) {
    for poly in polys { for p in &mut poly.points { *p = f(*p); } }
}

/// Moving parts of a printer that opens at the front: (front open, scrap box out, media out), 0..1.
fn front_pose(guide: Guide, t: f32) -> (f32, f32, f32) {
    let ease = |x: f32| { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
    let span = |a: f32, b: f32| ease((t % loop_seconds(guide) - a) / (b - a));
    match guide {
        Guide::Media => (span(0.3, 1.3) - span(6.8, 7.6), span(2.1, 2.8) - span(6.1, 6.7), span(4.1, 4.8) - span(5.3, 5.9)),
        Guide::Close => { let open = 1.0 - span(0.4, 1.6); (open, open, 0.0) }
        Guide::Jam => (span(0.3, 1.3) - span(3.6, 4.4), 0.0, 0.0),
    }
}

/// A printer whose front opens: a door that swings down, or a drawer that slides out.
fn front_model(printer: &PrinterModel, guide: Guide, t: f32, highlight: Color32) -> Vec<Poly> {
    let body = Color32::from_rgb(236, 236, 232);
    let front = Color32::from_rgb(214, 216, 218);
    let dark = Color32::from_rgb(70, 72, 78);
    let (open, trash_out, media_out) = front_pose(guide, t);
    let pulse = 0.875 + 0.125 * (t * 5.0).sin();
    let glow = Color32::from_rgb((f32::from(highlight.r()) * pulse) as u8, (f32::from(highlight.g()) * pulse) as u8, (f32::from(highlight.b()) * pulse) as u8);
    let (w, h, d) = (printer.size.0 / 2.0, printer.size.1, printer.size.2 / 2.0);
    let drawer = printer.loading == Loading::FrontDrawer;
    let mut polys = Vec::new();
    // Cabinet, open at the front.
    cuboid([-w, 0.0, -d], [-w + 8.0, h, d], body, &mut polys);
    // The roll and the ribbon stay behind the side the viewer sees.
    for poly in &mut polys { poly.nearer = 260.0; }
    cuboid([w - 8.0, 0.0, -d], [w, h, d], body, &mut polys);
    cuboid([-w, 0.0, -d], [w, h, -d + 8.0], body, &mut polys);
    cuboid([-w, 0.0, -d], [w, 8.0, d], body, &mut polys);
    cuboid([-w, h - 8.0, -d], [w, h, d], body, &mut polys);
    // Follows the front: out with the drawer, or down with the door.
    let slide = if drawer { open * 190.0 } else { 0.0 };
    let angle = if drawer { 0.0 } else { open * 95f32.to_radians() };
    let (s, c) = angle.sin_cos();
    let follow = move |[x, y, z]: V3| -> V3 { [x, y * c - (z - d) * s, d + y * s + (z - d) * c + slide] };
    // Paper roll and ribbon: only drawn once the front is open (flat sorting).
    if open > 0.15 {
        let changing = guide == Guide::Media && trash_out > 0.9;
        let radius = (h * 0.26).min(60.0);
        let mut media = Vec::new();
        cylinder_x([0.0, h * 0.36, d - 90.0], radius, w - 30.0, if changing { glow } else { Color32::from_rgb(250, 250, 246) }, &mut media);
        cylinder_x([0.0, h * 0.74, d - 50.0], radius * 0.42, w - 26.0, if changing { glow } else { dark }, &mut media);
        cylinder_x([0.0, h * 0.74, d - 120.0], radius * 0.42, w - 26.0, if changing { glow } else { dark }, &mut media);
        transform(&mut media, |[x, y, z]| [x, y + media_out * 90.0, z + slide * 0.75 + media_out * 210.0]);
        polys.extend(media);
        if drawer {
            for side in [-w + 12.0, w - 18.0] { cuboid([side, 12.0, d - 20.0], [side + 6.0, h * 0.5, d + slide], front, &mut polys); }
        }
        if guide == Guide::Jam && open > 0.8 {
            cuboid([-w + 45.0, h * 0.55, d - 40.0], [w - 45.0, h * 0.55 + 4.0, d + slide.max(40.0)], glow, &mut polys);
        }
    }
    let mut panel = Vec::new();
    cuboid([-w, 0.0, d], [w, h, d + 12.0], if guide == Guide::Close { glow } else { front }, &mut panel);
    cuboid([-w + 40.0, h * 0.60, d + 12.0], [w - 40.0, h * 0.60 + 12.0, d + 13.0], dark, &mut panel);
    cuboid([-w + 14.0, h * 0.86, d + 12.0], [-w + 26.0, h * 0.86 + 6.0, d + 13.0], Color32::from_rgb(60, 200, 90), &mut panel);
    // Lever, lit until the front is open.
    let lever = if guide != Guide::Close && open < 0.2 { glow } else { dark };
    cuboid([-w * 0.3, h * 0.84, d + 12.0], [w * 0.3, h * 0.84 + 14.0, d + 17.0], lever, &mut panel);
    transform(&mut panel, follow);
    polys.extend(panel);
    // Scrap box, under the print slot.
    let mut trash = Vec::new();
    let lit = guide == Guide::Close || (guide == Guide::Media && open > 0.9 && media_out < 0.05);
    cuboid([-w + 45.0, h * 0.14, d + 12.0], [w - 45.0, h * 0.50, d + 42.0], if lit { glow } else { body }, &mut trash);
    transform(&mut trash, |p| { let [x, y, z] = follow(p); [x + trash_out * 30.0, y + trash_out * 30.0, z + trash_out * 130.0] });
    // Set aside while the roll and the ribbon are changed.
    if media_out < 0.05 { polys.extend(trash); }
    polys
}

/// The printer in millimetres: x right, y up, z towards the viewer; origin bottom centre.
fn model(printer: Option<&PrinterModel>, guide: Guide, t: f32, highlight: Color32) -> Vec<Poly> {
    if let Some(printer) = printer.filter(|p| p.loading != Loading::Top) { return front_model(printer, guide, t, highlight); }
    let body = Color32::from_rgb(236, 236, 232);
    let dark = Color32::from_rgb(70, 72, 78);
    let inside = Color32::from_rgb(120, 124, 130);
    let (door_deg, trash_out, holder_out, ribbon_up) = pose(guide, t);
    let pulse = 0.5 + 0.5 * (t * 5.0).sin();
    let glow = |on: bool| if on { Color32::from_rgb(
        (f32::from(highlight.r()) * (0.75 + 0.25 * pulse)) as u8,
        (f32::from(highlight.g()) * (0.75 + 0.25 * pulse)) as u8,
        (f32::from(highlight.b()) * (0.75 + 0.25 * pulse)) as u8) } else { dark };
    // Proportions from the user guide's drawings (QW410: about 280 × 300 × 370 mm).
    let (w, h, d, split) = if printer.is_some() { (140.0, 300.0, 185.0, 225.0) } else { (150.0, 260.0, 170.0, 200.0) };
    let mut polys = Vec::new();
    // Lower body: two sides, back, floor, front frame around the trash box.
    cuboid([-w, 0.0, -d], [-w + 8.0, split, d], body, &mut polys);
    cuboid([w - 8.0, 0.0, -d], [w, split, d], body, &mut polys);
    cuboid([-w, 0.0, -d], [w, split, -d + 8.0], body, &mut polys);
    cuboid([-w, 0.0, -d], [w, 8.0, d], body, &mut polys);
    cuboid([-w, 150.0, d - 10.0], [w, split, d], body, &mut polys);
    cuboid([-w, 0.0, d - 10.0], [-w + 30.0, 150.0, d], body, &mut polys);
    cuboid([w - 30.0, 0.0, d - 10.0], [w, 150.0, d], body, &mut polys);
    // Paper output slot and LEDs (front).
    cuboid([-w + 40.0, 160.0, d], [w - 40.0, 172.0, d + 1.0], dark, &mut polys);
    cuboid([-w + 14.0, 185.0, d], [-w + 26.0, 191.0, d + 1.0], Color32::from_rgb(60, 200, 90), &mut polys);
    cuboid([-w + 14.0, 197.0, d], [-w + 26.0, 203.0, d + 1.0], Color32::from_rgb(230, 70, 60), &mut polys);
    // Inside: the ribbon (two spools) under the top door, and the paper roll in its holder.
    let mut ribbon = Vec::new();
    let ribbon_color = glow(matches!(guide, Guide::Media) && door_deg > 50.0);
    cylinder_x([0.0, split - 10.0, 60.0], 24.0, w - 22.0, ribbon_color, &mut ribbon);
    cylinder_x([0.0, split - 10.0, -70.0], 30.0, w - 22.0, ribbon_color, &mut ribbon);
    cuboid([-w + 20.0, split - 34.0, -70.0], [w - 20.0, split - 32.0, 60.0], ribbon_color, &mut ribbon);
    transform(&mut ribbon, |[x, y, z]| [x, y + ribbon_up * 140.0, z + ribbon_up * 60.0]);
    // Hidden parts are not drawn (flat sorting would let them show through the walls).
    if door_deg > 3.0 { polys.extend(ribbon); }
    let mut holder = Vec::new();
    let roll_color = glow(matches!(guide, Guide::Media) && trash_out > 0.9);
    cylinder_x([0.0, 85.0, 20.0], 55.0, w - 26.0, if holder_out > 0.05 { roll_color } else { Color32::from_rgb(250, 250, 246) }, &mut holder);
    cuboid([-w + 12.0, 25.0, -40.0], [-w + 18.0, 145.0, 80.0], inside, &mut holder);
    cuboid([w - 18.0, 25.0, -40.0], [w - 12.0, 145.0, 80.0], inside, &mut holder);
    transform(&mut holder, |[x, y, z]| [x, y, z + holder_out * 260.0]);
    if holder_out > 0.02 { polys.extend(holder); }
    if guide == Guide::Jam && door_deg > 50.0 {
        // The stuck sheet, near the output.
        cuboid([-w + 40.0, split - 6.0, 60.0], [w - 40.0, split - 2.0, d - 12.0], glow(true), &mut polys);
    }
    // Trash box: front lower panel, slides out towards the viewer.
    let mut trash = Vec::new();
    let trash_color = if matches!(guide, Guide::Media | Guide::Close) { glow(trash_out < 0.95 || guide == Guide::Close) } else { body };
    let trash_face = if matches!(guide, Guide::Media | Guide::Close) && trash_out > 0.02 { trash_color } else { body };
    cuboid([-w + 30.0, 8.0, d - 60.0], [w - 30.0, 150.0, d], trash_face, &mut trash);
    cuboid([-w + 70.0, 20.0, d], [w - 70.0, 26.0, d + 4.0], dark, &mut trash);
    transform(&mut trash, |[x, y, z]| [x, y, z + trash_out * 150.0]);
    polys.extend(trash);
    // Top door: hinged at the back of the split line, the front lifts up and back.
    let mut door = Vec::new();
    cuboid([-w, split, -d], [w, h, d], body, &mut door);
    cuboid([-w * 0.3, split + 8.0, d], [w * 0.3, split + 22.0, d + 4.0], glow(door_deg < 20.0 && guide != Guide::Close), &mut door);
    let angle = -door_deg.to_radians();
    let (s, c) = angle.sin_cos();
    transform(&mut door, |[x, y, z]| {
        let (py, pz) = (split, -d);
        let (dy, dz) = (y - py, z - pz);
        [x, py + dy * c - dz * s, pz + dy * s + dz * c]
    });
    polys.extend(door);
    polys
}

/// Draws the animated printer in `rect` at time `t` (seconds).
pub fn paint(painter: &egui::Painter, rect: Rect, printer: Option<&PrinterModel>, guide: Guide, t: f32, highlight: Color32) {
    let polys = model(printer, guide, t, highlight);
    // Three-quarter view from the front right (as in the user guide), a little from above.
    let (yaw, pitch) = (35f32.to_radians(), 22f32.to_radians());
    let (sy, cy, sp, cp) = (yaw.sin(), yaw.cos(), pitch.sin(), pitch.cos());
    let view = |[x, y, z]: V3| -> V3 {
        let (x1, z1) = (x * cy + z * sy, -x * sy + z * cy);
        let (y2, z2) = (y * cp - z1 * sp, y * sp + z1 * cp);
        [x1, y2, z2]
    };
    let light = { let l: V3 = [-0.4, 0.8, 0.45]; let n = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt(); [l[0] / n, l[1] / n, l[2] / n] };
    let mut drawn: Vec<(f32, Vec<V3>, Color32)> = polys.into_iter().map(|poly| {
        let points: Vec<V3> = poly.points.iter().map(|&p| view(p)).collect();
        let depth = points.iter().map(|p| p[2]).sum::<f32>() / points.len() as f32 + poly.nearer;
        let (a, b, c) = (points[0], points[1], points[2]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        let mut n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
        n = [n[0] / len, n[1] / len, n[2] / len];
        if n[2] < 0.0 { n = [-n[0], -n[1], -n[2]]; }
        let lit = n[0] * light[0] + n[1] * light[1] + n[2] * light[2];
        (depth, points, shade(poly.color, lit))
    }).collect();
    drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Fit: the top door standing open is about 620 mm wide and 640 mm high; a front
    // that is open reaches towards the viewer, down and to the right.
    let (scale, origin) = if loading(printer) == Loading::Top {
        let scale = (rect.width() / 640.0).min(rect.height() / 720.0);
        (scale, Pos2::new(rect.center().x - 10.0 * scale, rect.bottom() - 200.0 * scale))
    } else {
        let scale = (rect.width() / 700.0).min(rect.height() / 600.0);
        (scale, Pos2::new(rect.center().x - 85.0 * scale, rect.bottom() - 205.0 * scale))
    };
    let painter = painter.with_clip_rect(rect);
    let outline = Stroke::new(1.0_f32, Color32::from_black_alpha(70));
    for (_, points, color) in drawn {
        let screen: Vec<Pos2> = points.iter().map(|p| Pos2::new(origin.x + p[0] * scale, origin.y - p[1] * scale)).collect();
        painter.add(Shape::convex_polygon(screen, color, outline));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_guide_has_steps_and_a_closed_start() {
        for guide in [Guide::Media, Guide::Close, Guide::Jam] {
            for printer in std::iter::once(None).chain(crate::printer_models::MODELS.iter().map(Some)) {
                // Every way of opening has the same number of steps: they share the timing.
                assert_eq!(steps(printer, guide).len(), steps(None, guide).len());
                assert!(!steps(printer, guide).is_empty());
                assert!(model(printer, guide, 1.0, Color32::RED).len() > 50);
            }
            assert_eq!(step_at(guide, 0.0), 0);
            assert_eq!(step_at(guide, loop_seconds(guide) - 0.01), steps(None, guide).len() - 1);
        }
        // The media guide opens the door, then brings the paper out.
        assert!(pose(Guide::Media, 1.5).0 > 90.0);
        assert!(pose(Guide::Media, 6.0).2 > 0.9);
        assert!(pose(Guide::Media, 0.0).0 < 1.0);
        assert!(front_pose(Guide::Media, 1.5).0 > 0.9 && front_pose(Guide::Media, 5.0).2 > 0.9 && front_pose(Guide::Media, 0.0).0 < 0.1);
    }
}
