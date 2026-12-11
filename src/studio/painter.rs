//! Full-fledged Multi-Layer 2D Illustration & Sprite Studio workspace.
use crate::illustrate::{BlendMode, CanvasDoc, DrawTool, SymmetryMode};
use crate::studio::icons::{self, Icon};
use crate::studio::theme;
use eframe::egui::{
    self, pos2, vec2, Color32, ColorImage, CornerRadius, RichText, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions,
};
use std::path::Path;

pub enum PainterAction {
    None,
    SendSpriteToScene {
        name: String,
        rel_path: String,
        width: u32,
        height: u32,
    },
    Toast(String),
}

const SWATCHES: [[u8; 4]; 16] = [
    [244, 248, 255, 255], // Snow
    [125, 211, 252, 255], // Frost
    [56, 189, 248, 255],  // Ice
    [37, 99, 235, 255],   // Cobalt
    [139, 92, 246, 255],  // Violet
    [236, 72, 153, 255],  // Rose
    [248, 113, 113, 255], // Coral
    [251, 146, 60, 255],  // Amber
    [250, 204, 21, 255],  // Gold
    [52, 211, 153, 255],  // Emerald
    [20, 184, 166, 255],  // Teal
    [148, 163, 184, 255], // Slate
    [71, 85, 105, 255],   // Steel
    [30, 41, 59, 255],    // Dusk
    [15, 23, 42, 255],    // Midnight
    [8, 10, 14, 255],     // Obsidian
];

pub struct PainterState {
    pub sprite_name: String,
    pub doc: CanvasDoc,
    pub tool: DrawTool,
    pub color: [u8; 4],
    pub brush_size: f32,
    pub hardness: f32,
    pub opacity: f32,
    pub symmetry: SymmetryMode,
    pub shape_filled: bool,
    pub fill_tolerance: u8,
    pub zoom: f32,
    pub pan: egui::Vec2,
    stroke_active: bool,
    last_canvas_pos: Option<(f32, f32)>,
    shape_start: Option<(f32, f32)>,
    shape_cur: Option<(f32, f32)>,
    canvas_tex: Option<TextureHandle>,
    uploaded_rev: u64,
    last_nearest: bool,
}

impl Default for PainterState {
    fn default() -> Self {
        Self {
            sprite_name: "Illustration".into(),
            doc: CanvasDoc::new(512, 512),
            tool: DrawTool::Brush,
            color: [125, 211, 252, 255],
            brush_size: 14.0,
            hardness: 0.72,
            opacity: 1.0,
            symmetry: SymmetryMode::None,
            shape_filled: false,
            fill_tolerance: 24,
            zoom: 1.15,
            pan: vec2(0.0, 0.0),
            stroke_active: false,
            last_canvas_pos: None,
            shape_start: None,
            shape_cur: None,
            canvas_tex: None,
            uploaded_rev: 0,
            last_nearest: false,
        }
    }
}

impl PainterState {
    pub fn import_image(&mut self, path: &Path) -> Result<String, String> {
        let name = self.doc.import_image_as_layer(path)?;
        self.sprite_name = name.clone();
        Ok(format!("Imported `{name}` as new layer"))
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, project_dir: &Path) -> PainterAction {
        let mut action = PainterAction::None;

        // 1. Left 44px Pro Vertical Tool Rail
        egui::Panel::left("painter_tool_rail")
            .exact_size(44.0)
            .frame(
                egui::Frame::NONE
                    .fill(theme::BG1)
                    .inner_margin(egui::Margin::symmetric(6, 10))
                    .stroke(Stroke::new(1.0, theme::BORDER)),
            )
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for (t, ic, tip) in [
                        (DrawTool::Brush, Icon::Brush, "Smooth Brush (B)"),
                        (DrawTool::Airbrush, Icon::Airbrush, "Soft Airbrush (A)"),
                        (DrawTool::PixelPen, Icon::Pixel, "Crisp Pixel Pen (P)"),
                        (DrawTool::Eraser, Icon::Eraser, "Eraser (E)"),
                        (DrawTool::Fill, Icon::Fill, "Flood Fill Bucket (G)"),
                        (DrawTool::Eyedropper, Icon::Eyedropper, "Eyedropper (I)"),
                        (DrawTool::Line, Icon::Line, "Line Tool (L)"),
                        (DrawTool::Rect, Icon::Rect2D, "Rectangle Tool (U)"),
                        (DrawTool::Ellipse, Icon::Circle2D, "Ellipse Tool (O)"),
                    ] {
                        if theme::icon_btn(ui, ic, self.tool == t, None, tip).clicked() {
                            self.tool = t;
                        }
                    }
                    ui.separator();
                    if theme::icon_btn(ui, Icon::Import, false, Some(theme::FROST), "Import Image Layer (.png/.jpg/.webp/.bmp)").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"])
                            .pick_file()
                        {
                            match self.import_image(&path) {
                                Ok(m) => action = PainterAction::Toast(m),
                                Err(e) => action = PainterAction::Toast(format!("Import error: {e}")),
                            }
                        }
                    }
                });
            });

        // 2. Right Brush, Color, & Multi-Layer Stack Inspector
        egui::Panel::right("painter_inspector")
            .default_size(308.0)
            .min_size(270.0)
            .frame(
                egui::Frame::NONE
                    .fill(theme::BG1)
                    .inner_margin(12.0)
                    .stroke(Stroke::new(1.0, theme::BORDER)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    // Sprite Name + Send to Scene CTA
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        icons::paint(ui.painter(), r.center(), 13.0, Icon::Brush, theme::FROST);
                        ui.add(egui::TextEdit::singleline(&mut self.sprite_name).desired_width(f32::INFINITY));
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if theme::primary_btn(ui, "Send to Scene (Sprite2D)").clicked() {
                            let safe: String = self
                                .sprite_name
                                .chars()
                                .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                                .collect();
                            let stem = if safe.is_empty() { "sprite".into() } else { safe };
                            let rel = format!("assets/sprites/{stem}.png");
                            let full = project_dir.join(&rel);
                            match self.doc.export_png(&full) {
                                Ok(()) => {
                                    action = PainterAction::SendSpriteToScene {
                                        name: self.sprite_name.clone(),
                                        rel_path: rel,
                                        width: self.doc.width,
                                        height: self.doc.height,
                                    };
                                }
                                Err(e) => action = PainterAction::Toast(format!("Save sprite error: {e}")),
                            }
                        }
                    });

                    ui.separator();
                    theme::section_title(ui, "Brush & Tool");
                    theme::pro_slider(ui, "Size", &mut self.brush_size, 1.0..=96.0, 14.0);
                    if matches!(self.tool, DrawTool::Brush | DrawTool::Airbrush | DrawTool::Eraser) {
                        theme::pro_slider(ui, "Hardness", &mut self.hardness, 0.0..=0.98, 0.72);
                        theme::pro_slider(ui, "Opacity", &mut self.opacity, 0.05..=1.0, 1.0);
                    }
                    if matches!(self.tool, DrawTool::Rect | DrawTool::Ellipse) {
                        theme::pro_checkbox(ui, &mut self.shape_filled, "Filled Shape");
                    }
                    if self.tool == DrawTool::Fill {
                        let mut tol = self.fill_tolerance as f32;
                        if theme::pro_slider(ui, "Tolerance", &mut tol, 0.0..=120.0, 24.0) {
                            self.fill_tolerance = tol.round() as u8;
                        }
                    }

                    ui.add_space(4.0);
                    theme::section_title(ui, "Symmetry");
                    ui.horizontal_wrapped(|ui| {
                        for s in SymmetryMode::ALL {
                            if theme::seg_tab(ui, s.label(), self.symmetry == s) {
                                self.symmetry = s;
                            }
                        }
                    });

                    ui.separator();
                    theme::section_title(ui, "Color & Palette");
                    ui.horizontal(|ui| {
                        ui.color_edit_button_srgba_unmultiplied(&mut self.color);
                        ui.label(
                            RichText::new(format!("#{:02X}{:02X}{:02X}", self.color[0], self.color[1], self.color[2]))
                                .monospace()
                                .size(11.5)
                                .color(theme::MUTED),
                        );
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                        for sw in SWATCHES {
                            let c = Color32::from_rgba_unmultiplied(sw[0], sw[1], sw[2], sw[3]);
                            let (rect, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                            ui.painter().rect_filled(rect, 4.0, c);
                            if self.color[0..3] == sw[0..3] {
                                ui.painter().rect_stroke(rect.expand(1.0), 4.0, Stroke::new(1.5, theme::TEXT), StrokeKind::Outside);
                            }
                            if resp.clicked() {
                                self.color = sw;
                            }
                        }
                    });

                    ui.separator();
                    ui.horizontal(|ui| {
                        theme::section_title(ui, &format!("Layers ({})", self.doc.layers.len()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::icon_btn(ui, Icon::Plus, false, Some(theme::FROST), "New Layer").clicked() {
                                let n = self.doc.layers.len() + 1;
                                self.doc.add_layer(format!("Layer {n}"));
                            }
                            if theme::icon_btn(ui, Icon::Duplicate, false, None, "Duplicate Layer").clicked() {
                                self.doc.duplicate_active_layer();
                            }
                            if theme::icon_btn(ui, Icon::Trash, false, None, "Delete Layer").clicked() {
                                self.doc.delete_active_layer();
                            }
                        });
                    });

                    // Active layer blend + opacity
                    if let Some(active) = self.doc.layers.get_mut(self.doc.active_layer) {
                        let mut changed = false;
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt("layer_blend")
                                .selected_text(active.blend.label())
                                .show_ui(ui, |ui| {
                                    for bm in BlendMode::ALL {
                                        if ui.selectable_value(&mut active.blend, bm, bm.label()).changed() {
                                            changed = true;
                                        }
                                    }
                                });
                            if theme::pro_checkbox(ui, &mut active.locked, "Lock") {
                                changed = true;
                            }
                        });
                        if theme::pro_slider(ui, "Opacity", &mut active.opacity, 0.0..=1.0, 1.0) {
                            changed = true;
                        }
                        if changed {
                            self.doc.mark_dirty();
                        }
                    }

                    ui.horizontal_wrapped(|ui| {
                        if theme::soft_btn(ui, "Up").clicked() {
                            self.doc.move_layer_up();
                        }
                        if theme::soft_btn(ui, "Down").clicked() {
                            self.doc.move_layer_down();
                        }
                        if theme::soft_btn(ui, "Merge").clicked() {
                            self.doc.merge_down();
                        }
                        if theme::soft_btn(ui, "Flip H").clicked() {
                            self.doc.flip_active_horizontal();
                        }
                        if theme::soft_btn(ui, "Clear").clicked() {
                            self.doc.clear_active_layer();
                        }
                    });
                    ui.add_space(4.0);

                    // Top-to-bottom visual layer stack
                    let mut select_idx = None;
                    let mut toggle_vis_idx = None;
                    for idx in (0..self.doc.layers.len()).rev() {
                        let is_act = idx == self.doc.active_layer;
                        let vis = self.doc.layers[idx].visible;
                        let locked = self.doc.layers[idx].locked;
                        let name = self.doc.layers[idx].name.clone();
                        let blend = self.doc.layers[idx].blend.label();

                        let row_w = ui.available_width();
                        let (row_rect, row_resp) = ui.allocate_exact_size(vec2(row_w, 26.0), Sense::click());
                        if is_act {
                            ui.painter().rect_filled(row_rect, 5.0, theme::ICE_FILL);
                        } else if row_resp.hovered() {
                            ui.painter().rect_filled(row_rect, 5.0, theme::BG2);
                        }

                        let eye_r = egui::Rect::from_center_size(pos2(row_rect.left() + 14.0, row_rect.center().y), vec2(18.0, 18.0));
                        let eye_resp = ui.interact(eye_r, ui.scope_id().with(("l_eye", idx)), Sense::click());
                        icons::paint(
                            ui.painter(),
                            eye_r.center(),
                            11.5,
                            if vis { Icon::Eye } else { Icon::EyeOff },
                            if vis { theme::FROST } else { theme::MUTED2 },
                        );
                        if eye_resp.clicked() {
                            toggle_vis_idx = Some(idx);
                        } else if row_resp.clicked() {
                            select_idx = Some(idx);
                        }

                        let lbl = if locked { format!("{name} [L]") } else { name };
                        ui.painter().text(
                            pos2(row_rect.left() + 30.0, row_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            &lbl,
                            egui::FontId::proportional(12.0),
                            if is_act { theme::TEXT } else if vis { theme::MUTED } else { theme::MUTED2 },
                        );
                        ui.painter().text(
                            pos2(row_rect.right() - 8.0, row_rect.center().y),
                            egui::Align2::RIGHT_CENTER,
                            blend,
                            egui::FontId::proportional(10.0),
                            theme::MUTED2,
                        );
                    }
                    if let Some(i) = select_idx {
                        self.doc.active_layer = i;
                    }
                    if let Some(i) = toggle_vis_idx {
                        self.doc.layers[i].visible = !self.doc.layers[i].visible;
                        self.doc.mark_dirty();
                    }

                    ui.separator();
                    theme::section_title(ui, "Canvas Size");
                    ui.horizontal_wrapped(|ui| {
                        for (lbl, cw, ch) in [
                            ("64² Pixel", 64, 64),
                            ("128² Sprite", 128, 128),
                            ("512²", 512, 512),
                            ("1024²", 1024, 1024),
                            ("1280×720", 1280, 720),
                        ] {
                            let active = self.doc.width == cw && self.doc.height == ch;
                            if theme::seg_tab(ui, lbl, active) && !active {
                                self.doc.resize_new(cw, ch);
                                self.zoom = if cw <= 128 { 4.5 } else if cw >= 1024 { 0.65 } else { 1.15 };
                                self.pan = vec2(0.0, 0.0);
                            }
                        }
                    });

                    ui.separator();
                    theme::section_title(ui, "Import & Export");
                    ui.horizontal_wrapped(|ui| {
                        if theme::soft_btn(ui, "Import Image...").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"])
                                .pick_file()
                            {
                                match self.import_image(&path) {
                                    Ok(m) => action = PainterAction::Toast(m),
                                    Err(e) => action = PainterAction::Toast(format!("Import error: {e}")),
                                }
                            }
                        }
                        if theme::soft_btn(ui, "Export .PNG").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_file_name(format!("{}.png", self.sprite_name))
                                .add_filter("PNG Image", &["png"])
                                .save_file()
                            {
                                match self.doc.export_png(&path) {
                                    Ok(()) => action = PainterAction::Toast(format!("Exported {}", path.display())),
                                    Err(e) => action = PainterAction::Toast(format!("Export error: {e}")),
                                }
                            }
                        }
                    });
                });
            });

        // 3. Center Interactive Multi-Layer 2D Canvas
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BG_STAGE).inner_margin(0.0))
            .show(ui, |ui| {
                let vp_rect = ui.available_rect_before_wrap();
                let resp = ui.allocate_rect(vp_rect, Sense::click_and_drag());

                // Tool hotkeys
                if !ctx.egui_wants_keyboard_input() {
                    if ctx.input(|i| i.key_pressed(egui::Key::B)) { self.tool = DrawTool::Brush; }
                    if ctx.input(|i| i.key_pressed(egui::Key::A)) { self.tool = DrawTool::Airbrush; }
                    if ctx.input(|i| i.key_pressed(egui::Key::P)) { self.tool = DrawTool::PixelPen; }
                    if ctx.input(|i| i.key_pressed(egui::Key::E)) { self.tool = DrawTool::Eraser; }
                    if ctx.input(|i| i.key_pressed(egui::Key::G)) { self.tool = DrawTool::Fill; }
                    if ctx.input(|i| i.key_pressed(egui::Key::I)) { self.tool = DrawTool::Eyedropper; }
                    if ctx.input(|i| i.key_pressed(egui::Key::L)) { self.tool = DrawTool::Line; }
                    if ctx.input(|i| i.key_pressed(egui::Key::U)) { self.tool = DrawTool::Rect; }
                    if ctx.input(|i| i.key_pressed(egui::Key::O)) { self.tool = DrawTool::Ellipse; }
                    if ctx.input(|i| i.key_pressed(egui::Key::OpenBracket)) {
                        self.brush_size = (self.brush_size - 2.0).clamp(1.0, 96.0);
                    }
                    if ctx.input(|i| i.key_pressed(egui::Key::CloseBracket)) {
                        self.brush_size = (self.brush_size + 2.0).clamp(1.0, 96.0);
                    }
                }

                // Pan & Zoom
                if resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Secondary) {
                    self.pan += resp.drag_delta();
                }
                if resp.hovered() {
                    let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
                    if scroll.abs() > 0.1 {
                        self.zoom = (self.zoom * (1.0 + scroll * 0.002)).clamp(0.15, 24.0);
                    }
                }

                let cw = self.doc.width as f32 * self.zoom;
                let ch = self.doc.height as f32 * self.zoom;
                let canvas_center = vp_rect.center() + self.pan;
                let canvas_rect = egui::Rect::from_center_size(canvas_center, vec2(cw, ch));

                let screen_to_canvas = |p: egui::Pos2| -> (f32, f32) {
                    ((p.x - canvas_rect.left()) / self.zoom, (p.y - canvas_rect.top()) / self.zoom)
                };
                let canvas_to_screen = |cx: f32, cy: f32| -> egui::Pos2 {
                    pos2(canvas_rect.left() + cx * self.zoom, canvas_rect.top() + cy * self.zoom)
                };

                // Interactive Painting / Shapes / Fill / Eyedropper
                if resp.dragged_by(egui::PointerButton::Primary) || resp.clicked_by(egui::PointerButton::Primary) {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let (cx, cy) = screen_to_canvas(pos);
                        match self.tool {
                            DrawTool::Brush | DrawTool::Airbrush | DrawTool::PixelPen | DrawTool::Eraser => {
                                if !self.stroke_active {
                                    self.doc.push_undo();
                                    self.stroke_active = true;
                                    self.last_canvas_pos = Some((cx, cy));
                                }
                                let (lx, ly) = self.last_canvas_pos.unwrap_or((cx, cy));
                                let (hard, op, erase, pixel) = match self.tool {
                                    DrawTool::Brush => (self.hardness, self.opacity, false, false),
                                    DrawTool::Airbrush => (0.05, (self.opacity * 0.22).clamp(0.02, 0.5), false, false),
                                    DrawTool::PixelPen => (1.0, 1.0, false, true),
                                    DrawTool::Eraser => (self.hardness, self.opacity, true, false),
                                    _ => unreachable!(),
                                };
                                self.doc.stroke_segment(
                                    lx,
                                    ly,
                                    cx,
                                    cy,
                                    self.color,
                                    self.brush_size * 0.5,
                                    hard,
                                    op,
                                    erase,
                                    pixel,
                                    self.symmetry,
                                );
                                self.last_canvas_pos = Some((cx, cy));
                            }
                            DrawTool::Fill => {
                                if resp.clicked_by(egui::PointerButton::Primary) {
                                    self.doc.flood_fill(cx.floor() as i32, cy.floor() as i32, self.color, self.fill_tolerance);
                                }
                            }
                            DrawTool::Eyedropper => {
                                if let Some(c) = self.doc.sample_color(cx, cy) {
                                    self.color = c;
                                }
                            }
                            DrawTool::Line | DrawTool::Rect | DrawTool::Ellipse => {
                                if self.shape_start.is_none() {
                                    self.shape_start = Some((cx, cy));
                                }
                                self.shape_cur = Some((cx, cy));
                            }
                        }
                    }
                } else {
                    // Finalize shape on release
                    if let (Some((x0, y0)), Some((x1, y1))) = (self.shape_start.take(), self.shape_cur.take()) {
                        self.doc.push_undo();
                        match self.tool {
                            DrawTool::Line => {
                                self.doc.stroke_segment(
                                    x0,
                                    y0,
                                    x1,
                                    y1,
                                    self.color,
                                    (self.brush_size * 0.5).max(1.0),
                                    self.hardness,
                                    self.opacity,
                                    false,
                                    false,
                                    self.symmetry,
                                );
                            }
                            DrawTool::Rect => {
                                self.doc.draw_rect_shape(x0, y0, x1, y1, self.color, self.brush_size * 0.4, self.shape_filled);
                            }
                            DrawTool::Ellipse => {
                                self.doc.draw_ellipse_shape(x0, y0, x1, y1, self.color, self.brush_size * 0.4, self.shape_filled);
                            }
                            _ => {}
                        }
                    }
                    self.stroke_active = false;
                    self.last_canvas_pos = None;
                }

                // Upload composited RGBA texture only when dirty or filter mode changed
                let use_nearest = self.zoom >= 3.0 || self.tool == DrawTool::PixelPen;
                if self.doc.dirty || self.uploaded_rev != self.doc.revision || self.canvas_tex.is_none() || self.last_nearest != use_nearest {
                    self.doc.recomposite();
                    let img = ColorImage::from_rgba_unmultiplied(
                        [self.doc.width as usize, self.doc.height as usize],
                        &self.doc.composite,
                    );
                    let opts = if use_nearest { TextureOptions::NEAREST } else { TextureOptions::LINEAR };
                    let tex = self.canvas_tex.get_or_insert_with(|| ctx.load_texture("winter_draw_canvas", img.clone(), opts));
                    tex.set(img, opts);
                    self.uploaded_rev = self.doc.revision;
                    self.last_nearest = use_nearest;
                }

                // Paint Canvas + Alpha Checkerboard + Guides + Cursor
                let p = ui.painter_at(vp_rect);
                p.rect_filled(canvas_rect.expand(1.0), 3.0, Color32::from_rgb(20, 26, 36));
                let tile = 14.0_f32;
                let vis_canvas = canvas_rect.intersect(vp_rect);
                if vis_canvas.is_positive() {
                    let cols = ((vis_canvas.width() / tile).ceil() as usize).min(120);
                    let rows = ((vis_canvas.height() / tile).ceil() as usize).min(120);
                    for r in 0..rows {
                        for c in 0..cols {
                            let col = if (r + c) % 2 == 0 {
                                Color32::from_rgb(30, 36, 48)
                            } else {
                                Color32::from_rgb(22, 27, 37)
                            };
                            let tr = egui::Rect::from_min_max(
                                pos2(vis_canvas.left() + c as f32 * tile, vis_canvas.top() + r as f32 * tile),
                                pos2(
                                    (vis_canvas.left() + (c + 1) as f32 * tile).min(vis_canvas.right()),
                                    (vis_canvas.top() + (r + 1) as f32 * tile).min(vis_canvas.bottom()),
                                ),
                            );
                            p.rect_filled(tr, 0.0, col);
                        }
                    }
                }

                if let Some(ref tex) = self.canvas_tex {
                    p.image(
                        tex.id(),
                        canvas_rect,
                        egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                p.rect_stroke(canvas_rect, 1.0, Stroke::new(1.0, theme::BORDER_HI), StrokeKind::Outside);

                // Symmetry guide lines
                let guide = Stroke::new(1.0, Color32::from_rgba_unmultiplied(56, 189, 248, 90));
                match self.symmetry {
                    SymmetryMode::None => {}
                    SymmetryMode::MirrorX => {
                        p.line_segment([pos2(canvas_rect.center().x, canvas_rect.top()), pos2(canvas_rect.center().x, canvas_rect.bottom())], guide);
                    }
                    SymmetryMode::MirrorY => {
                        p.line_segment([pos2(canvas_rect.left(), canvas_rect.center().y), pos2(canvas_rect.right(), canvas_rect.center().y)], guide);
                    }
                    SymmetryMode::Quad => {
                        p.line_segment([pos2(canvas_rect.center().x, canvas_rect.top()), pos2(canvas_rect.center().x, canvas_rect.bottom())], guide);
                        p.line_segment([pos2(canvas_rect.left(), canvas_rect.center().y), pos2(canvas_rect.right(), canvas_rect.center().y)], guide);
                    }
                    SymmetryMode::Radial8 => {
                        let c = canvas_rect.center();
                        let rad = canvas_rect.width().min(canvas_rect.height()) * 0.5;
                        for k in 0..4 {
                            let a = k as f32 * std::f32::consts::FRAC_PI_4;
                            let d = vec2(a.cos() * rad, a.sin() * rad);
                            p.line_segment([c - d, c + d], guide);
                        }
                    }
                }

                // Live Shape Drag Preview
                if let (Some((x0, y0)), Some((x1, y1))) = (self.shape_start, self.shape_cur) {
                    let s0 = canvas_to_screen(x0, y0);
                    let s1 = canvas_to_screen(x1, y1);
                    let st = Stroke::new(1.5, theme::FROST);
                    match self.tool {
                        DrawTool::Line => {
                            p.line_segment([s0, s1], st);
                        }
                        DrawTool::Rect => {
                            p.rect_stroke(egui::Rect::from_two_pos(s0, s1), 0.0, st, StrokeKind::Middle);
                        }
                        DrawTool::Ellipse => {
                            let r = egui::Rect::from_two_pos(s0, s1);
                            p.circle_stroke(r.center(), (r.width().min(r.height()) * 0.5).max(2.0), st);
                        }
                        _ => {}
                    }
                }

                // Live Brush Cursor Circle
                if let Some(hpos) = ctx.pointer_hover_pos() {
                    if vp_rect.contains(hpos) && matches!(self.tool, DrawTool::Brush | DrawTool::Airbrush | DrawTool::PixelPen | DrawTool::Eraser) {
                        let r = (self.brush_size * 0.5 * self.zoom).max(2.5);
                        p.circle_stroke(hpos, r, Stroke::new(1.2, Color32::from_rgba_unmultiplied(240, 248, 255, 200)));
                    }
                }

                // Bottom-left Canvas Telemetry Pill
                egui::Area::new(ui.scope_id().with("painter_hud_bl"))
                    .fixed_pos(pos2(vp_rect.left() + 12.0, (vp_rect.bottom() - 32.0).max(vp_rect.top() + 40.0)))
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(theme::glass())
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(10, 4))
                            .stroke(Stroke::new(1.0, theme::BORDER))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{}×{}  ·  {:.0}%  ·  LMB Paint · RMB/MMB Pan · Scroll Zoom · [ / ] Size",
                                            self.doc.width,
                                            self.doc.height,
                                            self.zoom * 100.0
                                        ))
                                        .color(theme::MUTED)
                                        .size(11.0),
                                    );
                                    if theme::seg_tab(ui, "Reset View", false) {
                                        self.zoom = 1.15;
                                        self.pan = vec2(0.0, 0.0);
                                    }
                                });
                            });
                    });
            });

        action
    }
}
