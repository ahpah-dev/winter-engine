//! Full-fledged pure-Rust Multi-Layer 2D Illustration & Sprite Studio engine
//! (layers, blend modes, smooth brush/airbrush/pixel/eraser/fill/shapes, symmetry, PNG/JPG/WebP import & PNG export).
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendMode {
    Normal,
    Multiply,
    Screen,
    Add,
}

impl BlendMode {
    pub const ALL: [Self; 4] = [Self::Normal, Self::Multiply, Self::Screen, Self::Add];
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Multiply => "Multiply",
            Self::Screen => "Screen",
            Self::Add => "Add / Glow",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymmetryMode {
    None,
    MirrorX,
    MirrorY,
    Quad,
    Radial8,
}

impl SymmetryMode {
    pub const ALL: [Self; 5] = [Self::None, Self::MirrorX, Self::MirrorY, Self::Quad, Self::Radial8];
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Off",
            Self::MirrorX => "Mirror X",
            Self::MirrorY => "Mirror Y",
            Self::Quad => "Quad 4x",
            Self::Radial8 => "Radial 8x",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawTool {
    Brush,
    Airbrush,
    PixelPen,
    Eraser,
    Fill,
    Eyedropper,
    Line,
    Rect,
    Ellipse,
}

#[derive(Clone)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    pub rgba: Vec<u8>,
}

impl Layer {
    pub fn new_empty(name: impl Into<String>, w: u32, h: u32) -> Self {
        Self {
            name: name.into(),
            visible: true,
            locked: false,
            opacity: 1.0,
            blend: BlendMode::Normal,
            rgba: vec![0; (w * h * 4) as usize],
        }
    }

    pub fn new_filled(name: impl Into<String>, w: u32, h: u32, col: [u8; 4]) -> Self {
        let mut l = Self::new_empty(name, w, h);
        for px in l.rgba.chunks_exact_mut(4) {
            px.copy_from_slice(&col);
        }
        l
    }
}

pub struct CanvasDoc {
    pub width: u32,
    pub height: u32,
    pub layers: Vec<Layer>,
    pub active_layer: usize,
    pub composite: Vec<u8>,
    pub dirty: bool,
    pub revision: u64,
    undo_stack: Vec<(usize, Vec<u8>)>,
    redo_stack: Vec<(usize, Vec<u8>)>,
}

impl CanvasDoc {
    pub fn new(width: u32, height: u32) -> Self {
        let bg = Layer::new_filled("Background", width, height, [15, 21, 32, 255]);
        let sketch = Layer::new_empty("Illustration", width, height);
        let mut doc = Self {
            width,
            height,
            layers: vec![bg, sketch],
            active_layer: 1,
            composite: vec![0; (width * height * 4) as usize],
            dirty: true,
            revision: 1,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.recomposite();
        doc
    }

    pub fn resize_new(&mut self, width: u32, height: u32) {
        *self = Self::new(width.clamp(16, 2048), height.clamp(16, 2048));
    }

    pub fn push_undo(&mut self) {
        if let Some(layer) = self.layers.get(self.active_layer) {
            if self.undo_stack.len() >= 25 {
                self.undo_stack.remove(0);
            }
            self.undo_stack.push((self.active_layer, layer.rgba.clone()));
            self.redo_stack.clear();
        }
    }

    pub fn undo(&mut self) -> bool {
        if let Some((idx, data)) = self.undo_stack.pop() {
            if let Some(layer) = self.layers.get_mut(idx) {
                let cur = std::mem::replace(&mut layer.rgba, data);
                self.redo_stack.push((idx, cur));
                self.mark_dirty();
                return true;
            }
        }
        false
    }

    pub fn redo(&mut self) -> bool {
        if let Some((idx, data)) = self.redo_stack.pop() {
            if let Some(layer) = self.layers.get_mut(idx) {
                let cur = std::mem::replace(&mut layer.rgba, data);
                self.undo_stack.push((idx, cur));
                self.mark_dirty();
                return true;
            }
        }
        false
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn add_layer(&mut self, name: impl Into<String>) {
        let l = Layer::new_empty(name, self.width, self.height);
        let insert_at = (self.active_layer + 1).min(self.layers.len());
        self.layers.insert(insert_at, l);
        self.active_layer = insert_at;
        self.mark_dirty();
    }

    pub fn duplicate_active_layer(&mut self) {
        if let Some(src) = self.layers.get(self.active_layer).cloned() {
            let mut copy = src;
            copy.name = format!("{} Copy", copy.name);
            let at = self.active_layer + 1;
            self.layers.insert(at, copy);
            self.active_layer = at;
            self.mark_dirty();
        }
    }

    pub fn delete_active_layer(&mut self) {
        if self.layers.len() <= 1 {
            return;
        }
        self.layers.remove(self.active_layer);
        self.active_layer = self.active_layer.min(self.layers.len() - 1);
        self.mark_dirty();
    }

    pub fn move_layer_up(&mut self) {
        if self.active_layer + 1 < self.layers.len() {
            self.layers.swap(self.active_layer, self.active_layer + 1);
            self.active_layer += 1;
            self.mark_dirty();
        }
    }

    pub fn move_layer_down(&mut self) {
        if self.active_layer > 0 {
            self.layers.swap(self.active_layer, self.active_layer - 1);
            self.active_layer -= 1;
            self.mark_dirty();
        }
    }

    pub fn merge_down(&mut self) {
        if self.active_layer == 0 || self.active_layer >= self.layers.len() {
            return;
        }
        let top = self.layers.remove(self.active_layer);
        self.active_layer -= 1;
        let dst = &mut self.layers[self.active_layer].rgba;
        blend_layer_into(dst, &top.rgba, top.opacity, top.blend);
        self.mark_dirty();
    }

    pub fn clear_active_layer(&mut self) {
        self.push_undo();
        if let Some(l) = self.layers.get_mut(self.active_layer) {
            if !l.locked {
                l.rgba.fill(0);
                self.mark_dirty();
            }
        }
    }

    pub fn flip_active_horizontal(&mut self) {
        self.push_undo();
        let (w, h) = (self.width as usize, self.height as usize);
        if let Some(l) = self.layers.get_mut(self.active_layer) {
            if l.locked {
                return;
            }
            for y in 0..h {
                for x in 0..(w / 2) {
                    let a = (y * w + x) * 4;
                    let b = (y * w + (w - 1 - x)) * 4;
                    for c in 0..4 {
                        l.rgba.swap(a + c, b + c);
                    }
                }
            }
            self.mark_dirty();
        }
    }

    pub fn recomposite(&mut self) {
        if !self.dirty {
            return;
        }
        self.composite.fill(0);
        for layer in &self.layers {
            if !layer.visible || layer.opacity <= 0.001 {
                continue;
            }
            blend_layer_into(&mut self.composite, &layer.rgba, layer.opacity, layer.blend);
        }
        self.dirty = false;
    }

    pub fn sample_color(&mut self, x: f32, y: f32) -> Option<[u8; 4]> {
        self.recomposite();
        let xi = x.round() as i32;
        let yi = y.round() as i32;
        if xi < 0 || yi < 0 || xi >= self.width as i32 || yi >= self.height as i32 {
            return None;
        }
        let idx = ((yi as u32 * self.width + xi as u32) * 4) as usize;
        Some([
            self.composite[idx],
            self.composite[idx + 1],
            self.composite[idx + 2],
            self.composite[idx + 3].max(255),
        ])
    }

    fn symmetry_points(&self, x: f32, y: f32, sym: SymmetryMode) -> Vec<(f32, f32)> {
        let cx = self.width as f32 * 0.5;
        let cy = self.height as f32 * 0.5;
        match sym {
            SymmetryMode::None => vec![(x, y)],
            SymmetryMode::MirrorX => vec![(x, y), (self.width as f32 - x, y)],
            SymmetryMode::MirrorY => vec![(x, y), (x, self.height as f32 - y)],
            SymmetryMode::Quad => vec![
                (x, y),
                (self.width as f32 - x, y),
                (x, self.height as f32 - y),
                (self.width as f32 - x, self.height as f32 - y),
            ],
            SymmetryMode::Radial8 => {
                let dx = x - cx;
                let dy = y - cy;
                let mut pts = Vec::with_capacity(8);
                for k in 0..8 {
                    let a = (k as f32) * std::f32::consts::FRAC_PI_4;
                    let (s, c) = a.sin_cos();
                    pts.push((cx + dx * c - dy * s, cy + dx * s + dy * c));
                }
                pts
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stroke_segment(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: [u8; 4],
        radius: f32,
        hardness: f32,
        opacity: f32,
        erase: bool,
        pixel_snap: bool,
        sym: SymmetryMode,
    ) {
        if self.layers.get(self.active_layer).map(|l| l.locked).unwrap_or(true) {
            return;
        }
        let dist = ((x1 - x0).hypot(y1 - y0)).max(0.01);
        let spacing = if pixel_snap { 0.8 } else { (radius * 0.25).max(1.0) };
        let steps = (dist / spacing).ceil().max(1.0) as usize;
        let (w, h) = (self.width, self.height);
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let px = x0 + (x1 - x0) * t;
            let py = y0 + (y1 - y0) * t;
            for (sx, sy) in self.symmetry_points(px, py, sym) {
                if let Some(layer) = self.layers.get_mut(self.active_layer) {
                    if pixel_snap {
                        stamp_square(&mut layer.rgba, w, h, sx.floor() as i32, sy.floor() as i32, radius.max(1.0).round() as i32, color, erase);
                    } else {
                        stamp_circle(&mut layer.rgba, w, h, sx, sy, radius.max(0.8), hardness, opacity, color, erase);
                    }
                }
            }
        }
        self.mark_dirty();
    }

    pub fn draw_rect_shape(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: [u8; 4], stroke_w: f32, filled: bool) {
        if self.layers.get(self.active_layer).map(|l| l.locked).unwrap_or(true) {
            return;
        }
        let min_x = x0.min(x1).floor().max(0.0) as i32;
        let max_x = x0.max(x1).ceil().min(self.width as f32 - 1.0) as i32;
        let min_y = y0.min(y1).floor().max(0.0) as i32;
        let max_y = y0.max(y1).ceil().min(self.height as f32 - 1.0) as i32;
        let sw = stroke_w.max(1.0).round() as i32;
        let w = self.width;
        if let Some(layer) = self.layers.get_mut(self.active_layer) {
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let on_edge = x - min_x < sw || max_x - x < sw || y - min_y < sw || max_y - y < sw;
                    if filled || on_edge {
                        paint_over(&mut layer.rgba, w, x as u32, y as u32, color, 1.0);
                    }
                }
            }
        }
        self.mark_dirty();
    }

    pub fn draw_ellipse_shape(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: [u8; 4], stroke_w: f32, filled: bool) {
        if self.layers.get(self.active_layer).map(|l| l.locked).unwrap_or(true) {
            return;
        }
        let cx = (x0 + x1) * 0.5;
        let cy = (y0 + y1) * 0.5;
        let rx = ((x1 - x0).abs() * 0.5).max(1.0);
        let ry = ((y1 - y0).abs() * 0.5).max(1.0);
        let min_x = (cx - rx - 2.0).floor().max(0.0) as i32;
        let max_x = (cx + rx + 2.0).ceil().min(self.width as f32 - 1.0) as i32;
        let min_y = (cy - ry - 2.0).floor().max(0.0) as i32;
        let max_y = (cy + ry + 2.0).ceil().min(self.height as f32 - 1.0) as i32;
        let inner_rx = (rx - stroke_w).max(0.0);
        let inner_ry = (ry - stroke_w).max(0.0);
        let w = self.width;
        if let Some(layer) = self.layers.get_mut(self.active_layer) {
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let nx = (x as f32 + 0.5 - cx) / rx;
                    let ny = (y as f32 + 0.5 - cy) / ry;
                    let d = nx * nx + ny * ny;
                    if d <= 1.0 {
                        if filled {
                            paint_over(&mut layer.rgba, w, x as u32, y as u32, color, 1.0);
                        } else if inner_rx > 0.5 && inner_ry > 0.5 {
                            let ix = (x as f32 + 0.5 - cx) / inner_rx;
                            let iy = (y as f32 + 0.5 - cy) / inner_ry;
                            if ix * ix + iy * iy >= 1.0 {
                                paint_over(&mut layer.rgba, w, x as u32, y as u32, color, 1.0);
                            }
                        } else {
                            paint_over(&mut layer.rgba, w, x as u32, y as u32, color, 1.0);
                        }
                    }
                }
            }
        }
        self.mark_dirty();
    }

    pub fn flood_fill(&mut self, sx: i32, sy: i32, fill_col: [u8; 4], tolerance: u8) {
        if sx < 0 || sy < 0 || sx >= self.width as i32 || sy >= self.height as i32 {
            return;
        }
        if self.layers.get(self.active_layer).map(|l| l.locked).unwrap_or(true) {
            return;
        }
        self.push_undo();
        let (w, h) = (self.width as usize, self.height as usize);
        let rgba = &mut self.layers[self.active_layer].rgba;
        let start_idx = (sy as usize * w + sx as usize) * 4;
        let target = [rgba[start_idx], rgba[start_idx + 1], rgba[start_idx + 2], rgba[start_idx + 3]];
        if target == fill_col {
            return;
        }
        let tol = tolerance as i32;
        let matches = |buf: &[u8], idx: usize| -> bool {
            (buf[idx] as i32 - target[0] as i32).abs() <= tol
                && (buf[idx + 1] as i32 - target[1] as i32).abs() <= tol
                && (buf[idx + 2] as i32 - target[2] as i32).abs() <= tol
                && (buf[idx + 3] as i32 - target[3] as i32).abs() <= tol
        };

        let mut visited = vec![false; w * h];
        let mut stack = vec![(sx as usize, sy as usize)];
        while let Some((x, y)) = stack.pop() {
            let p = y * w + x;
            if visited[p] {
                continue;
            }
            let idx = p * 4;
            if !matches(rgba, idx) {
                continue;
            }
            visited[p] = true;
            rgba[idx..idx + 4].copy_from_slice(&fill_col);
            if x > 0 { stack.push((x - 1, y)); }
            if x + 1 < w { stack.push((x + 1, y)); }
            if y > 0 { stack.push((x, y - 1)); }
            if y + 1 < h { stack.push((x, y + 1)); }
        }
        self.mark_dirty();
    }

    /// Import PNG/JPG/BMP/WebP image onto a new centered layer (auto-scaled to fit canvas).
    pub fn import_image_as_layer(&mut self, path: &Path) -> Result<String, String> {
        let dyn_img = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let src = dyn_img.to_rgba8();
        let (sw, sh) = src.dimensions();
        let scale = (self.width as f32 / sw.max(1) as f32)
            .min(self.height as f32 / sh.max(1) as f32)
            .min(1.0);
        let dw = ((sw as f32 * scale).round() as u32).max(1);
        let dh = ((sh as f32 * scale).round() as u32).max(1);
        let ox = (self.width.saturating_sub(dw)) / 2;
        let oy = (self.height.saturating_sub(dh)) / 2;

        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported").to_string();
        let mut layer = Layer::new_empty(name.clone(), self.width, self.height);
        for y in 0..dh {
            let sy = ((y as f32 / dh as f32) * sh as f32).min((sh - 1) as f32) as u32;
            for x in 0..dw {
                let sx = ((x as f32 / dw as f32) * sw as f32).min((sw - 1) as f32) as u32;
                let sp = src.get_pixel(sx, sy).0;
                let di = (((oy + y) * self.width + (ox + x)) * 4) as usize;
                layer.rgba[di..di + 4].copy_from_slice(&sp);
            }
        }
        let at = (self.active_layer + 1).min(self.layers.len());
        self.layers.insert(at, layer);
        self.active_layer = at;
        self.mark_dirty();
        Ok(name)
    }

    pub fn export_png(&mut self, path: &Path) -> Result<(), String> {
        self.recomposite();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
            }
        }
        let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let w = std::io::BufWriter::new(file);
        let mut enc = png::Encoder::new(w, self.width, self.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&self.composite).map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn stamp_circle(
    buf: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    r: f32,
    hardness: f32,
    opacity: f32,
    col: [u8; 4],
    erase: bool,
) {
    let x0 = (cx - r - 1.0).floor().max(0.0) as i32;
    let x1 = (cx + r + 1.0).ceil().min(w as f32 - 1.0) as i32;
    let y0 = (cy - r - 1.0).floor().max(0.0) as i32;
    let y1 = (cy + r + 1.0).ceil().min(h as f32 - 1.0) as i32;
    let hard = hardness.clamp(0.0, 0.98);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = ((x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy)) / r;
            if d >= 1.0 {
                continue;
            }
            let falloff = if d <= hard {
                1.0
            } else {
                let t = (1.0 - (d - hard) / (1.0 - hard)).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            };
            let a = falloff * opacity * (col[3] as f32 / 255.0);
            let idx = ((y as u32 * w + x as u32) * 4) as usize;
            if erase {
                let da = buf[idx + 3] as f32 / 255.0;
                buf[idx + 3] = ((da * (1.0 - a)).clamp(0.0, 1.0) * 255.0) as u8;
            } else {
                paint_over(buf, w, x as u32, y as u32, col, falloff * opacity);
            }
        }
    }
}

fn stamp_square(buf: &mut [u8], w: u32, h: u32, cx: i32, cy: i32, size: i32, col: [u8; 4], erase: bool) {
    let half = size / 2;
    for dy in -half..=(size - 1 - half) {
        let y = cy + dy;
        if y < 0 || y >= h as i32 { continue; }
        for dx in -half..=(size - 1 - half) {
            let x = cx + dx;
            if x < 0 || x >= w as i32 { continue; }
            let idx = ((y as u32 * w + x as u32) * 4) as usize;
            if erase {
                buf[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
            } else {
                buf[idx..idx + 4].copy_from_slice(&col);
            }
        }
    }
}

#[inline]
fn paint_over(buf: &mut [u8], w: u32, x: u32, y: u32, col: [u8; 4], alpha_mul: f32) {
    let idx = ((y * w + x) * 4) as usize;
    let sa = (col[3] as f32 / 255.0) * alpha_mul.clamp(0.0, 1.0);
    if sa <= 1e-4 {
        return;
    }
    let da = buf[idx + 3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-4 {
        return;
    }
    for c in 0..3 {
        let sc = col[c] as f32 / 255.0;
        let dc = buf[idx + c] as f32 / 255.0;
        let oc = (sc * sa + dc * da * (1.0 - sa)) / out_a;
        buf[idx + c] = (oc.clamp(0.0, 1.0) * 255.0) as u8;
    }
    buf[idx + 3] = (out_a.clamp(0.0, 1.0) * 255.0) as u8;
}

fn blend_layer_into(dst: &mut [u8], src: &[u8], opacity: f32, mode: BlendMode) {
    let op = opacity.clamp(0.0, 1.0);
    for i in (0..dst.len()).step_by(4) {
        let sa = (src[i + 3] as f32 / 255.0) * op;
        if sa <= 1e-4 {
            continue;
        }
        let da = dst[i + 3] as f32 / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a <= 1e-4 {
            continue;
        }
        for c in 0..3 {
            let sc = src[i + c] as f32 / 255.0;
            let dc = dst[i + c] as f32 / 255.0;
            let blended = match mode {
                BlendMode::Normal => sc,
                BlendMode::Multiply => sc * dc,
                BlendMode::Screen => 1.0 - (1.0 - sc) * (1.0 - dc),
                BlendMode::Add => (sc + dc).min(1.0),
            };
            let oc = if da < 1e-4 {
                sc
            } else {
                (blended * sa + dc * da * (1.0 - sa)) / out_a
            };
            dst[i + c] = (oc.clamp(0.0, 1.0) * 255.0) as u8;
        }
        dst[i + 3] = (out_a.clamp(0.0, 1.0) * 255.0) as u8;
    }
}
