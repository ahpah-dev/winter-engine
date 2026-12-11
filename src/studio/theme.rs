//! Professional minimalist dark-obsidian design system with custom pro controls.
use crate::math::Vec3;
use crate::studio::icons::{self, Icon};
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Response, Sense, Stroke,
    TextStyle,
};

pub const BG0: Color32 = Color32::from_rgb(9, 12, 17);
pub const BG_STAGE: Color32 = Color32::from_rgb(11, 15, 22);
pub const BG1: Color32 = Color32::from_rgb(16, 21, 31);
pub const BG2: Color32 = Color32::from_rgb(23, 30, 43);
pub const BG3: Color32 = Color32::from_rgb(33, 43, 60);

pub const BORDER: Color32 = Color32::from_rgb(28, 37, 52);
pub const BORDER_HI: Color32 = Color32::from_rgb(46, 60, 84);

pub const TEXT: Color32 = Color32::from_rgb(238, 244, 252);
pub const MUTED: Color32 = Color32::from_rgb(138, 154, 176);
pub const MUTED2: Color32 = Color32::from_rgb(86, 102, 124);

pub const ICE: Color32 = Color32::from_rgb(56, 189, 248);
pub const FROST: Color32 = Color32::from_rgb(125, 211, 252);
pub const ICE_FILL: Color32 = Color32::from_rgb(16, 42, 64);

pub const OK_GREEN: Color32 = Color32::from_rgb(52, 211, 153);
pub const OK_FILL: Color32 = Color32::from_rgb(15, 42, 33);

pub const WARN: Color32 = Color32::from_rgb(251, 191, 36);
pub const DANGER: Color32 = Color32::from_rgb(248, 113, 113);

pub const AXIS_X: Color32 = Color32::from_rgb(239, 98, 98);
pub const AXIS_Y: Color32 = Color32::from_rgb(74, 212, 128);
pub const AXIS_Z: Color32 = Color32::from_rgb(92, 168, 250);

pub fn glass() -> Color32 {
    Color32::from_rgba_unmultiplied(12, 17, 26, 224)
}

fn load_ui_font_bytes() -> Option<Vec<u8>> {
    for path in [
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            return Some(bytes);
        }
    }
    None
}

pub fn apply(ctx: &egui::Context) {
    if let Some(bytes) = load_ui_font_bytes() {
        let mut fonts = FontDefinitions::default();
        fonts.font_data.insert("winter_ui".to_owned(), FontData::from_owned(bytes).into());
        if let Some(vec) = fonts.families.get_mut(&FontFamily::Proportional) {
            vec.insert(0, "winter_ui".to_owned());
        }
        ctx.set_fonts(fonts);
    }

    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(6.0, 6.0);
        s.spacing.button_padding = vec2(9.0, 4.5);
        s.spacing.slider_width = 132.0;

        s.text_styles.insert(TextStyle::Heading, FontId::proportional(15.0));
        s.text_styles.insert(TextStyle::Body, FontId::proportional(12.5));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(12.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(11.0));

        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = BG1;
        v.window_fill = BG1;
        v.extreme_bg_color = BG0;
        v.faint_bg_color = BG2;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = ICE_FILL;
        v.selection.stroke = Stroke::NONE;
        v.hyperlink_color = FROST;
        v.window_stroke = Stroke::new(1.0, BORDER_HI);
        v.window_corner_radius = CornerRadius::same(10);

        let r = CornerRadius::same(6);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = r;
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);

        v.widgets.inactive.bg_fill = BG2;
        v.widgets.inactive.weak_bg_fill = BG2;
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);

        v.widgets.hovered.bg_fill = BG3;
        v.widgets.hovered.weak_bg_fill = BG3;
        v.widgets.hovered.bg_stroke = Stroke::NONE;
        v.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);

        v.widgets.active.bg_fill = ICE_FILL;
        v.widgets.active.weak_bg_fill = ICE_FILL;
        v.widgets.active.bg_stroke = Stroke::NONE;
        v.widgets.active.fg_stroke = Stroke::new(1.0, FROST);

        v.widgets.open.bg_fill = BG3;
        v.widgets.open.weak_bg_fill = BG3;
        v.widgets.open.bg_stroke = Stroke::new(1.0, BORDER_HI);
    });
}

pub fn seg_group(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(BG0)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(7.0)
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                add_contents(ui);
            });
        });
}

pub fn seg_tab(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    let (fill, txt) = if active { (BG3, TEXT) } else { (Color32::TRANSPARENT, MUTED) };
    let b = egui::Button::new(egui::RichText::new(label).size(11.5).color(txt))
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(5.0);
    ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub fn soft_btn(ui: &mut egui::Ui, label: &str) -> Response {
    let b = egui::Button::new(egui::RichText::new(label).size(12.0).color(TEXT))
        .fill(BG2)
        .stroke(Stroke::NONE)
        .corner_radius(6.0);
    ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn primary_btn(ui: &mut egui::Ui, label: &str) -> Response {
    let b = egui::Button::new(egui::RichText::new(label).strong().size(12.0).color(BG0))
        .fill(FROST)
        .stroke(Stroke::NONE)
        .corner_radius(6.0);
    ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn icon_btn(ui: &mut egui::Ui, icon: Icon, active: bool, tint: Option<Color32>, tip: &str) -> Response {
    let size = vec2(26.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if active {
        ICE_FILL
    } else if resp.hovered() {
        BG3
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, 5.0, fill);
    }
    let col = tint.unwrap_or(if active { FROST } else if resp.hovered() { TEXT } else { MUTED });
    icons::paint(ui.painter(), rect.center(), 13.5, icon, col);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip)
}

pub fn pro_checkbox(ui: &mut egui::Ui, checked: &mut bool, label: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
        let p = ui.painter();
        if *checked {
            p.rect_filled(rect, 3.5, ICE);
            let c = rect.center();
            p.line_segment([c + vec2(-3.2, 0.2), c + vec2(-0.8, 2.6)], Stroke::new(1.6, BG0));
            p.line_segment([c + vec2(-0.8, 2.6), c + vec2(3.5, -2.5)], Stroke::new(1.6, BG0));
        } else {
            p.rect_filled(rect, 3.5, BG3);
        }
        let lresp = ui.add(
            egui::Label::new(egui::RichText::new(label).size(12.0).color(if *checked { TEXT } else { MUTED }))
                .sense(Sense::click()),
        );
        if resp.clicked() || lresp.clicked() {
            *checked = !*checked;
            changed = true;
        }
        if resp.hovered() || lresp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    });
    changed
}

pub fn pro_slider(ui: &mut egui::Ui, label: &str, val: &mut f32, range: std::ops::RangeInclusive<f32>, default: f32) -> bool {
    let mut changed = false;
    let lo = *range.start();
    let hi = *range.end();
    ui.horizontal(|ui| {
        ui.allocate_ui(vec2(72.0, 18.0), |ui| {
            ui.label(egui::RichText::new(label).size(11.5).color(MUTED));
        });
        let desired = vec2((ui.available_width() - 44.0).max(60.0), 18.0);
        let (rect, resp) = ui.allocate_exact_size(desired, Sense::click_and_drag());
        if resp.double_clicked() {
            *val = default;
            changed = true;
        } else if (resp.dragged() || resp.clicked()) && rect.width() > 1.0 {
            if let Some(pos) = resp.interact_pointer_pos() {
                let t = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                *val = lo + (hi - lo) * t;
                changed = true;
            }
        }
        let t = ((*val - lo) / (hi - lo).max(1e-6)).clamp(0.0, 1.0);
        let p = ui.painter();
        let cy = rect.center().y;
        let track = egui::Rect::from_min_max(pos2(rect.left(), cy - 2.0), pos2(rect.right(), cy + 2.0));
        p.rect_filled(track, 2.0, BG0);
        let fill_x = rect.left() + rect.width() * t;
        let filled = egui::Rect::from_min_max(pos2(rect.left(), cy - 2.0), pos2(fill_x, cy + 2.0));
        p.rect_filled(filled, 2.0, ICE);
        p.circle_filled(pos2(fill_x, cy), if resp.hovered() || resp.dragged() { 5.2 } else { 4.2 }, TEXT);

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new(format!("{:.2}", *val)).monospace().size(11.0).color(MUTED));
        });
    });
    changed
}

pub fn axis_vec3(ui: &mut egui::Ui, label: &str, v: &mut Vec3, speed: f32) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.allocate_ui(vec2(48.0, 18.0), |ui| {
            ui.label(egui::RichText::new(label).size(11.5).color(MUTED));
        });
        for (axis_lbl, col, val) in [("X", AXIS_X, &mut v.x), ("Y", AXIS_Y, &mut v.y), ("Z", AXIS_Z, &mut v.z)] {
            egui::Frame::new()
                .fill(BG0)
                .corner_radius(5.0)
                .inner_margin(egui::Margin::symmetric(4, 2))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        ui.label(egui::RichText::new(axis_lbl).strong().size(10.5).color(col));
                        if ui.add(egui::DragValue::new(val).speed(speed).fixed_decimals(2)).changed() {
                            changed = true;
                        }
                    });
                });
        }
    });
    changed
}

pub fn section_title(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(title.to_ascii_uppercase()).strong().size(10.0).color(MUTED2));
    ui.add_space(3.0);
}
