// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Maintenance menu: pages sorted into categories that unfold (one at a time), and the
//! folding card used inside the pages for the settings that are rarely touched.
use super::*;

const HEADER_H: f32 = 48.0;
const ITEM_H: f32 = 46.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(in crate::kiosk) enum AdminSection {
    #[default]
    Overview,
    Event,
    Data,
    Session,
    Camera,
    GuestBook,
    Printing,
    Frames,
    Theme,
    Display,
    Online,
    Security,
    Support,
}

/// A category of the menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::kiosk) enum AdminGroup { Events, Shooting, Prints, Look, System }

impl AdminGroup {
    const ALL: [Self; 5] = [Self::Events, Self::Shooting, Self::Prints, Self::Look, Self::System];

    fn title(self) -> &'static str {
        match self {
            Self::Events => tr!(fr: "Événements", en: "Events"),
            Self::Shooting => tr!(fr: "Prise de vue", en: "Shooting"),
            Self::Prints => tr!(fr: "Impression", en: "Printing"),
            Self::Look => tr!(fr: "Apparence", en: "Appearance"),
            Self::System => tr!(fr: "Système", en: "System"),
        }
    }

    fn sections(self) -> &'static [AdminSection] {
        match self {
            Self::Events => &[AdminSection::Event, AdminSection::Data],
            Self::Shooting => &[AdminSection::Session, AdminSection::Camera, AdminSection::GuestBook],
            Self::Prints => &[AdminSection::Printing, AdminSection::Frames],
            Self::Look => &[AdminSection::Theme, AdminSection::Display],
            Self::System => &[AdminSection::Online, AdminSection::Security, AdminSection::Support],
        }
    }
}

impl AdminSection {
    /// The category holding this page; none for the overview, always visible at the top.
    fn group(self) -> Option<AdminGroup> {
        AdminGroup::ALL.into_iter().find(|group| group.sections().contains(&self))
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Overview => tr!(fr: "Vue d'ensemble", en: "Overview"),
            Self::Event => tr!(fr: "Planning", en: "Schedule"),
            Self::Data => tr!(fr: "Photos & export", en: "Photos & export"),
            Self::Session => tr!(fr: "Séance photo", en: "Photo session"),
            Self::Camera => tr!(fr: "Appareil photo", en: "Camera"),
            Self::GuestBook => tr!(fr: "Livre d'or", en: "Guest book"),
            Self::Printing => tr!(fr: "Imprimante", en: "Printer"),
            Self::Frames => tr!(fr: "Format & cadres", en: "Format & frames"),
            Self::Theme => tr!(fr: "Thème", en: "Theme"),
            Self::Display => tr!(fr: "Écran & veille", en: "Screen & sleep"),
            Self::Online => tr!(fr: "Site & boutique", en: "Website & shop"),
            Self::Security => tr!(fr: "Sécurité", en: "Security"),
            Self::Support => tr!(fr: "Assistance", en: "Support"),
        }
    }

    pub(super) fn subtitle(self) -> &'static str {
        match self {
            Self::Overview => tr!(fr: "L'état de la borne en un coup d'œil.", en: "The booth at a glance."),
            Self::Event => tr!(fr: "Les événements à venir, jour par jour.", en: "Upcoming events, day by day."),
            Self::Data => tr!(fr: "Les photos de chaque événement : voir, exporter, supprimer.", en: "Each event's photos: view, export, delete."),
            Self::Session => tr!(fr: "Ce que les invités peuvent faire devant la borne.", en: "What guests can do in front of the booth."),
            Self::Camera => tr!(fr: "Mise au point, lumière et couleurs. L'aperçu montre chaque changement.", en: "Focus, light and colours. The preview shows every change."),
            Self::GuestBook => tr!(fr: "Messages vidéo des invités : écouter, supprimer, remettre à l'organisateur.", en: "Guests' video messages: play, delete, hand over to the host."),
            Self::Printing => tr!(fr: "Imprimante, exemplaires et tirages prévus pour l'événement.", en: "Printer, copies and prints planned for the event."),
            Self::Frames => tr!(fr: "Sens du tirage et cadre posé sur les photos.", en: "Print orientation and the frame laid over the photos."),
            Self::Theme => tr!(fr: "Habillage de la borne : couleurs, logo, cadre d'impression.", en: "The booth's look: colours, logo, print frame."),
            Self::Display => tr!(fr: "Langue, fluidité du live et mise en veille.", en: "Language, live view smoothness and sleep."),
            Self::Online => tr!(fr: "Facultatif : relier la borne à votre site ou à votre boutique.", en: "Optional: link the booth to your website or shop."),
            Self::Security => tr!(fr: "Code d'accès à la maintenance.", en: "Maintenance access code."),
            Self::Support => tr!(fr: "Version, emplacement des fichiers et dépannage.", en: "Version, file locations and troubleshooting."),
        }
    }
}

/// Chevron: right when closed (`t` = 0), down when open (`t` = 1).
fn chevron(painter: &egui::Painter, center: Pos2, t: f32, color: Color32) {
    let turn = egui::emath::Rot2::from_angle(t * std::f32::consts::FRAC_PI_2);
    let stroke = Stroke::new(2.2_f32, color);
    let point = |x: f32, y: f32| center + turn * Vec2::new(x, y);
    painter.line_segment([point(-3.0, -5.5), point(2.8, 0.0)], stroke);
    painter.line_segment([point(2.8, 0.0), point(-3.0, 5.5)], stroke);
}

/// Card that unfolds: title and a one-glance `summary`, the settings only once opened.
/// `open` is how it starts; the operator's own choice is then kept until BoothSoft closes.
/// Returns whether it is open. Anything that must run while closed stays out of `add`.
pub(super) fn fold(ui: &mut egui::Ui, pal: &Pal, id: &str, title: &str, summary: &str, open: bool, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let id = egui::Id::new(("admin-fold", id));
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(open);
    egui::Frame::new().fill(pal.surface).corner_radius(16).stroke(Stroke::new(1.0_f32, pal.line))
        .inner_margin(Margin::symmetric(24, 14))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.set_width(width);
            let header = ui.allocate_ui_with_layout(Vec2::new(width - 44.0, 44.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(RichText::new(title).font(ui::display(20.0)).color(pal.ink));
                if !summary.is_empty() { ui.add(egui::Label::new(text(summary, 14.0, pal.muted)).wrap()); }
            }).response.rect;
            let target = Rect::from_min_size(header.min, Vec2::new(width, header.height())).expand2(Vec2::new(24.0, 14.0));
            let response = ui.interact(target, id, Sense::click());
            if response.clicked() {
                open = !open;
                ui.data_mut(|d| d.insert_temp(id, open));
            }
            let t = ui.ctx().animate_bool_with_time(id, open, 0.12);
            chevron(ui.painter(), Pos2::new(header.left() + width - 12.0, header.center().y), t, if response.hovered() { pal.ink } else { pal.muted });
            if open {
                ui.add_space(4.0);
                divider(ui, pal);
                add(ui);
            }
        });
    ui.add_space(12.0);
    open
}

impl Kiosk {
    /// Shows a page and unfolds its category in the menu.
    pub(super) fn open_section(&mut self, section: AdminSection) {
        self.admin_section = section;
        self.admin_group = section.group();
    }

    pub(super) fn render_sidebar(&mut self, ui: &mut egui::Ui, pal: &Pal) {
        ui.spacing_mut().item_spacing.y = 4.0;
        // Scrolls when the touch keyboard leaves little room.
        egui::ScrollArea::vertical().id_salt("admin-nav").auto_shrink([false, true]).show(ui, |ui| {
            if self.nav_page(ui, pal, AdminSection::Overview, 18.0) { self.open_section(AdminSection::Overview); }
            for group in AdminGroup::ALL { self.nav_group(ui, pal, group); }
        });
        // While the touch keyboard is up there may be no room: the credit comes back with the full menu.
        if ui.available_height() < 90.0 { return; }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let faint = ui::alpha(pal.side_ink, 140);
            ui.label(text(if self.software_renderer() { tr!(fr: "Rendu logiciel (sans GPU)", en: "Software rendering (no GPU)") } else { tr!(fr: "Rendu GPU", en: "GPU rendering") }, 12.5, faint));
            ui.label(text(format!("{} · v{}", crate::ATTRIBUTION, env!("CARGO_PKG_VERSION")), 12.5, faint));
            if let Some(active) = theme::active() {
                ui.label(strong(tr!(fr: format!("Thème {}", active.config.name), en: format!("Theme {}", active.config.name)), 13.5, pal.side_ink));
            }
        });
    }

    /// Something on this page needs the operator (orange dot in the menu).
    fn section_warns(&self, section: AdminSection) -> bool {
        section == AdminSection::Printing && self.storage.settings.print_enabled && self.effective_printer().is_none() && self.device_scan.is_none()
    }

    /// Category: opening it goes to its first page and folds the others; a second tap folds it.
    fn nav_group(&mut self, ui: &mut egui::Ui, pal: &Pal, group: AdminGroup) {
        let open = self.admin_group == Some(group);
        let holds_page = self.admin_section.group() == Some(group);
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), HEADER_H), Sense::click());
        let painter = ui.painter();
        // Folded over the page being shown: the category takes its highlight.
        if holds_page && !open {
            painter.rect_filled(rect, CornerRadius::same(12), ui::alpha(pal.side_ink, 34));
        } else if response.hovered() {
            painter.rect_filled(rect, CornerRadius::same(12), ui::alpha(pal.side_ink, 14));
        }
        painter.text(rect.left_center() + Vec2::new(18.0, 0.0), Align2::LEFT_CENTER, group.title(), ui::bold(16.0),
            if holds_page || open { pal.side_ink } else { ui::alpha(pal.side_ink, 210) });
        if !open && group.sections().iter().any(|section| self.section_warns(*section)) {
            painter.circle_filled(Pos2::new(rect.right() - 40.0, rect.center().y), 5.0, pal.warn);
        }
        let t = ui.ctx().animate_bool_with_time(response.id, open, 0.15);
        chevron(painter, Pos2::new(rect.right() - 18.0, rect.center().y), t, ui::alpha(pal.side_ink, 190));
        if response.clicked() {
            if open { self.admin_group = None; } else {
                self.admin_group = Some(group);
                if !holds_page { self.admin_section = group.sections()[0]; }
            }
        }
        if t <= 0.0 { return; }
        // The pages slide out from under the header.
        let gap = ui.spacing().item_spacing.y;
        let full = group.sections().len() as f32 * (ITEM_H + gap) - gap;
        let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), full * t), Sense::hover());
        let mut list = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(area.min, Vec2::new(area.width(), full))).layout(Layout::top_down(Align::Min)));
        list.set_clip_rect(area.intersect(ui.clip_rect()));
        for section in group.sections() {
            if self.nav_page(&mut list, pal, *section, 34.0) { self.open_section(*section); }
        }
    }

    fn nav_page(&self, ui: &mut egui::Ui, pal: &Pal, section: AdminSection, indent: f32) -> bool {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ITEM_H), Sense::click());
        let selected = self.admin_section == section;
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, CornerRadius::same(12), ui::alpha(pal.side_ink, 34));
            painter.rect_filled(Rect::from_min_size(rect.left_top() + Vec2::new(0.0, 11.0), Vec2::new(4.0, 24.0)), CornerRadius::same(2), pal.side_ink);
        } else if response.hovered() {
            painter.rect_filled(rect, CornerRadius::same(12), ui::alpha(pal.side_ink, 14));
        }
        let font = if selected { ui::bold(16.0) } else { ui::body(16.0) };
        painter.text(rect.left_center() + Vec2::new(indent, 0.0), Align2::LEFT_CENTER, section.title(), font,
            if selected { pal.side_ink } else { ui::alpha(pal.side_ink, 190) });
        if self.section_warns(section) { painter.circle_filled(Pos2::new(rect.right() - 18.0, rect.center().y), 5.0, pal.warn); }
        response.clicked()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_is_in_one_category_only() {
        use AdminSection as S;
        let pages = [S::Event, S::Data, S::Session, S::Camera, S::GuestBook, S::Printing, S::Frames, S::Theme, S::Display, S::Online, S::Security, S::Support];
        let listed: Vec<S> = AdminGroup::ALL.into_iter().flat_map(|group| group.sections().iter().copied()).collect();
        assert_eq!(listed, pages);
        assert!(pages.iter().all(|page| page.group().is_some()));
        assert_eq!(S::Overview.group(), None);
    }
}
