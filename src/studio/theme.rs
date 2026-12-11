//! Minimalist Winter Studio dark obsidian & frost-cyan theme.
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke};

pub const BG0: Color32 = Color32::from_rgb(7, 10, 15);
pub const BG_STAGE: Color32 = Color32::from_rgb(9, 13, 20);
pub const BG1: Color32 = Color32::from_rgb(14, 19, 28);
pub const BG2: Color32 = Color32::from_rgb(21, 28, 40);
pub const BG3: Color32 = Color32::from_rgb(30, 40, 56);
pub fn glass() -> Color32 {
    Color32::from_rgba_unmultiplied(12, 17, 26, 215)
}

pub const BORDER: Color32 = Color32::from_rgb(27, 36, 50);
pub const BORDER_HI: Color32 = Color32::from_rgb(46, 60, 82);

pub const TEXT: Color32 = Color32::from_rgb(238, 244, 252);
pub const MUTED: Color32 = Color32::from_rgb(138, 154, 176);
pub const MUTED2: Color32 = Color32::from_rgb(86, 102, 124);

pub const ICE: Color32 = Color32::from_rgb(56, 189, 248);
pub const FROST: Color32 = Color32::from_rgb(125, 211, 252);
pub const ICE_FILL: Color32 = Color32::from_rgb(16, 44, 68);

pub const OK_GREEN: Color32 = Color32::from_rgb(52, 211, 153);
pub const OK_FILL: Color32 = Color32::from_rgb(16, 44, 34);

pub const WARN: Color32 = Color32::from_rgb(251, 191, 36);
pub const DANGER: Color32 = Color32::from_rgb(248, 113, 113);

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
        s.spacing.item_spacing = egui::vec2(6.0, 5.0);
        s.spacing.button_padding = egui::vec2(9.0, 4.5);

        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = BG1;
        v.window_fill = BG1;
        v.extreme_bg_color = BG0;
        v.faint_bg_color = BG2;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = ICE_FILL;
        v.selection.stroke = Stroke::new(1.0, ICE);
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
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);

        v.widgets.hovered.bg_fill = BG3;
        v.widgets.hovered.weak_bg_fill = BG3;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER_HI);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);

        v.widgets.active.bg_fill = ICE_FILL;
        v.widgets.active.weak_bg_fill = ICE_FILL;
        v.widgets.active.bg_stroke = Stroke::new(1.0, ICE);
        v.widgets.active.fg_stroke = Stroke::new(1.0, FROST);
    });
}
