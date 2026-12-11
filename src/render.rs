//! Pure-Rust 2D & 3D software rasterizer, gizmos, text renderer, and PNG/base64 exporter.
use crate::math::{Color, Mat4, Vec3};
use crate::scene::{DimensionMode, LightKind, MeshShape, NodeKind, Project, SceneNode};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use std::path::Path;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug)]
pub struct EditorCamera {
    pub target: Vec3,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub distance: f32,
    pub pan_2d: [f32; 2],
    pub zoom_2d: f32,
}

impl Default for EditorCamera {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 1.0, 0.0),
            yaw_deg: 32.0,
            pitch_deg: 24.0,
            distance: 14.0,
            pan_2d: [0.0, 0.0],
            zoom_2d: 1.0,
        }
    }
}

impl EditorCamera {
    pub fn eye_3d(self) -> Vec3 {
        let yaw = self.yaw_deg.to_radians();
        let pitch = self.pitch_deg.clamp(-85.0, 85.0).to_radians();
        let cp = pitch.cos();
        Vec3::new(
            self.target.x + self.distance * cp * yaw.sin(),
            self.target.y + self.distance * pitch.sin(),
            self.target.z + self.distance * cp * yaw.cos(),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderView {
    Editor,
    GameCamera,
}

pub struct RenderOptions<'a> {
    pub width: u32,
    pub height: u32,
    pub view: RenderView,
    pub editor_cam: EditorCamera,
    pub selected_id: Option<&'a str>,
    pub show_grid: bool,
    pub show_gizmos: bool,
    pub hud_lines: &'a [String],
    pub time: f32,
}

pub struct FrameBuffer {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    depth: Vec<f32>,
}

impl FrameBuffer {
    pub fn new(width: u32, height: u32) -> Self {
        let n = (width * height) as usize;
        Self {
            width,
            height,
            rgba: vec![0; n * 4],
            depth: vec![f32::INFINITY; n],
        }
    }

    #[inline]
    fn blend_pixel(&mut self, x: i32, y: i32, r: f32, g: f32, b: f32, a: f32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = ((y as u32 * self.width + x as u32) * 4) as usize;
        let inv = 1.0 - a;
        self.rgba[idx] = ((self.rgba[idx] as f32 * inv + r * 255.0 * a).clamp(0.0, 255.0)) as u8;
        self.rgba[idx + 1] = ((self.rgba[idx + 1] as f32 * inv + g * 255.0 * a).clamp(0.0, 255.0)) as u8;
        self.rgba[idx + 2] = ((self.rgba[idx + 2] as f32 * inv + b * 255.0 * a).clamp(0.0, 255.0)) as u8;
        self.rgba[idx + 3] = 255;
    }

    #[inline]
    fn set_pixel_depth(&mut self, x: i32, y: i32, z: f32, rgb: [u8; 3]) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let pidx = (y as u32 * self.width + x as u32) as usize;
        if z < self.depth[pidx] {
            self.depth[pidx] = z;
            let o = pidx * 4;
            self.rgba[o] = rgb[0];
            self.rgba[o + 1] = rgb[1];
            self.rgba[o + 2] = rgb[2];
            self.rgba[o + 3] = 255;
        }
    }

    pub fn draw_line_2d(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: Color) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let steps = dx.abs().max(dy.abs()).ceil().max(1.0) as i32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = (x0 + dx * t).round() as i32;
            let y = (y0 + dy * t).round() as i32;
            self.blend_pixel(x, y, c.r, c.g, c.b, c.a);
        }
    }

    pub fn draw_rect_2d(&mut self, cx: f32, cy: f32, w: f32, h: f32, radius: f32, c: Color) {
        let hw = (w * 0.5).max(0.5);
        let hh = (h * 0.5).max(0.5);
        let r = radius.clamp(0.0, hw.min(hh));
        let x0 = (cx - hw).floor() as i32;
        let x1 = (cx + hw).ceil() as i32;
        let y0 = (cy - hh).floor() as i32;
        let y1 = (cy + hh).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let px = (x as f32 + 0.5 - cx).abs();
                let py = (y as f32 + 0.5 - cy).abs();
                if r > 0.5 && px > hw - r && py > hh - r {
                    let dx = px - (hw - r);
                    let dy = py - (hh - r);
                    let d = (dx * dx + dy * dy).sqrt();
                    if d > r + 0.5 {
                        continue;
                    }
                    let aa = (r + 0.5 - d).clamp(0.0, 1.0);
                    self.blend_pixel(x, y, c.r, c.g, c.b, c.a * aa);
                } else {
                    self.blend_pixel(x, y, c.r, c.g, c.b, c.a);
                }
            }
        }
    }

    pub fn draw_circle_2d(&mut self, cx: f32, cy: f32, radius: f32, c: Color) {
        let r = radius.max(1.0);
        let x0 = (cx - r - 1.0).floor() as i32;
        let x1 = (cx + r + 1.0).ceil() as i32;
        let y0 = (cy - r - 1.0).floor() as i32;
        let y1 = (cy + r + 1.0).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let d = (dx * dx + dy * dy).sqrt();
                if d <= r + 0.6 {
                    let aa = (r + 0.6 - d).clamp(0.0, 1.0);
                    self.blend_pixel(x, y, c.r, c.g, c.b, c.a * aa);
                }
            }
        }
    }

    pub fn draw_text(&mut self, x: f32, y: f32, text: &str, size: f32, color: Color) {
        if let Some(font_bytes) = ui_font_bytes() {
            if let Ok(font) = FontRef::try_from_slice(font_bytes) {
                let scale = PxScale::from(size.max(8.0));
                let scaled = font.as_scaled(scale);
                let mut pen_x = x;
                let baseline = y + scaled.ascent();
                for ch in text.chars() {
                    let gid = scaled.glyph_id(ch);
                    let mut g = gid.with_scale_and_position(scale, ab_glyph::point(pen_x, baseline));
                    if let Some(q) = font.outline_glyph(g.clone()) {
                        let bounds = q.px_bounds();
                        q.draw(|gx, gy, cov| {
                            let px = bounds.min.x as i32 + gx as i32;
                            let py = bounds.min.y as i32 + gy as i32;
                            self.blend_pixel(px, py, color.r, color.g, color.b, color.a * cov);
                        });
                    }
                    pen_x += scaled.h_advance(gid);
                    let _ = &mut g;
                }
                return;
            }
        }
        draw_bitmap_text(self, x, y, text, (size / 9.0).round().max(1.0) as i32, color);
    }

    pub fn save_png(&self, path: &Path) -> Result<(), String> {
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
        writer.write_image_data(&self.rgba).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn to_png_bytes(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, self.width, self.height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().map_err(|e| e.to_string())?;
            writer.write_image_data(&self.rgba).map_err(|e| e.to_string())?;
        }
        Ok(out)
    }
}

pub fn encode_base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

fn ui_font_bytes() -> Option<&'static [u8]> {
    static FONT: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    FONT.get_or_init(|| {
        for p in [
            "C:\\Windows\\Fonts\\segoeui.ttf",
            "C:\\Windows\\Fonts\\arial.ttf",
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/Helvetica.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ] {
            if let Ok(b) = std::fs::read(p) {
                return Some(b);
            }
        }
        None
    })
    .as_deref()
}

pub fn render_project(proj: &Project, opts: &RenderOptions) -> FrameBuffer {
    let w = opts.width.max(64);
    let h = opts.height.max(64);
    let mut fb = FrameBuffer::new(w, h);

    // 1. Sky / Background gradient
    for y in 0..h {
        let t = y as f32 / (h.max(2) - 1) as f32;
        let r = proj.world.sky_top.r * (1.0 - t) + proj.world.sky_bottom.r * t;
        let g = proj.world.sky_top.g * (1.0 - t) + proj.world.sky_bottom.g * t;
        let b = proj.world.sky_top.b * (1.0 - t) + proj.world.sky_bottom.b * t;
        let rb = (r.clamp(0.0, 1.0) * 255.0) as u8;
        let gb = (g.clamp(0.0, 1.0) * 255.0) as u8;
        let bb = (b.clamp(0.0, 1.0) * 255.0) as u8;
        let row_start = (y * w * 4) as usize;
        for x in 0..w {
            let idx = row_start + (x * 4) as usize;
            fb.rgba[idx] = rb;
            fb.rgba[idx + 1] = gb;
            fb.rgba[idx + 2] = bb;
            fb.rgba[idx + 3] = 255;
        }
    }

    // 2. 3D Pass (if Mode3D or Hybrid or any 3D nodes exist)
    let has_3d = proj.mode != DimensionMode::Mode2D
        || proj.nodes.iter().any(|n| matches!(n.kind, NodeKind::Mesh3D | NodeKind::Light3D | NodeKind::Camera3D));
    if has_3d {
        render_3d_pass(proj, opts, &mut fb);
    }

    // 3. 2D Pass (2D nodes & HUD)
    render_2d_pass(proj, opts, &mut fb);

    // 4. Runtime HUD lines
    if !opts.hud_lines.is_empty() {
        let mut hy = 14.0;
        for line in opts.hud_lines {
            let bw = (line.len() as f32 * 8.6 + 20.0).min(w as f32 - 24.0);
            fb.draw_rect_2d(14.0 + bw * 0.5, hy + 13.0, bw, 26.0, 6.0, Color::rgba(0.04, 0.06, 0.10, 0.72));
            fb.draw_text(24.0, hy + 4.0, line, 16.0, Color::SNOW);
            hy += 32.0;
        }
    }

    fb
}

struct Camera3DView {
    view: Mat4,
    eye: Vec3,
    fov_rad: f32,
}

fn resolve_3d_camera(proj: &Project, opts: &RenderOptions) -> Camera3DView {
    if opts.view == RenderView::GameCamera {
        if let Some(cam) = proj.nodes.iter().find(|n| n.visible && n.kind == NodeKind::Camera3D) {
            let rot = Mat4::rot_y(cam.rotation.y).mul(&Mat4::rot_x(cam.rotation.x));
            let forward = rot.transform_dir(Vec3::new(0.0, 0.0, -1.0)).normalized();
            let eye = cam.position;
            let target = eye.add(forward);
            return Camera3DView {
                view: Mat4::look_at(eye, target, Vec3::UP),
                eye,
                fov_rad: cam.fov_deg.clamp(25.0, 110.0).to_radians(),
            };
        }
    }
    let eye = opts.editor_cam.eye_3d();
    Camera3DView {
        view: Mat4::look_at(eye, opts.editor_cam.target, Vec3::UP),
        eye,
        fov_rad: 55.0_f32.to_radians(),
    }
}

struct LightSample {
    kind: LightKind,
    pos: Vec3,
    dir: Vec3,
    color: Color,
    intensity: f32,
    range: f32,
}

fn render_3d_pass(proj: &Project, opts: &RenderOptions, fb: &mut FrameBuffer) {
    let cam = resolve_3d_camera(proj, opts);
    let w = fb.width as f32;
    let h = fb.height as f32;
    let focal = (h * 0.5) / (cam.fov_rad * 0.5).tan();

    let mut lights: Vec<LightSample> = proj
        .nodes
        .iter()
        .filter(|n| n.visible && n.kind == NodeKind::Light3D)
        .map(|n| {
            let rot = Mat4::rot_y(n.rotation.y).mul(&Mat4::rot_x(n.rotation.x));
            let dir = rot.transform_dir(Vec3::new(0.0, 0.0, -1.0)).normalized();
            LightSample {
                kind: n.light_kind,
                pos: n.position,
                dir,
                color: n.color,
                intensity: n.light_intensity,
                range: n.light_range.max(1.0),
            }
        })
        .collect();
    if lights.is_empty() {
        lights.push(LightSample {
            kind: LightKind::Directional,
            pos: Vec3::new(6.0, 10.0, 6.0),
            dir: Vec3::new(-0.5, -0.8, -0.4).normalized(),
            color: Color::WHITE,
            intensity: 1.1,
            range: 20.0,
        });
    }

    // Optional ground grid on y = floor_y (or 0.0)
    if opts.show_grid && proj.world.show_grid && proj.mode != DimensionMode::Mode2D {
        let gy = proj.world.floor_y.unwrap_or(0.0);
        for i in -12..=12 {
            let f = i as f32 * 2.0;
            let col = if i == 0 {
                Color::rgba(0.22, 0.74, 0.97, 0.42)
            } else {
                Color::rgba(0.38, 0.50, 0.66, 0.22)
            };
            draw_line_3d(fb, &cam.view, focal, Vec3::new(f, gy, -24.0), Vec3::new(f, gy, 24.0), col);
            draw_line_3d(fb, &cam.view, focal, Vec3::new(-24.0, gy, f), Vec3::new(24.0, gy, f), col);
        }
    }

    // Draw 3D meshes
    for node in &proj.nodes {
        if !node.visible {
            continue;
        }
        match node.kind {
            NodeKind::Mesh3D => {
                let tris = mesh_triangles(node.mesh);
                let model = Mat4::trs(node.position, node.rotation, node.scale);
                let is_sel = opts.selected_id == Some(node.id.as_str());
                rasterize_mesh(
                    fb,
                    &tris,
                    &model,
                    &cam,
                    focal,
                    node,
                    &lights,
                    proj,
                    is_sel && opts.show_gizmos,
                );
            }
            NodeKind::Particles => {
                let count = 18;
                for i in 0..count {
                    let phase = opts.time * 1.4 + i as f32 * 0.37;
                    let ang = i as f32 * 2.39996 + opts.time * 0.6;
                    let r = 0.2 + (phase.fract()) * node.scale.x.max(1.0);
                    let p = Vec3::new(
                        node.position.x + ang.cos() * r,
                        node.position.y + (phase.fract()) * node.scale.y.max(1.5),
                        node.position.z + ang.sin() * r,
                    );
                    if let Some((sx, sy, depth)) = project_point(&cam.view, focal, w, h, p) {
                        let rad = (14.0 / depth.max(0.5)).clamp(1.5, 9.0);
                        fb.draw_circle_2d(sx, sy, rad, Color::rgba(node.color.r, node.color.g, node.color.b, 0.8));
                    }
                }
            }
            NodeKind::Light3D | NodeKind::Camera3D if opts.show_gizmos => {
                if let Some((sx, sy, _)) = project_point(&cam.view, focal, w, h, node.position) {
                    let c = if node.kind == NodeKind::Light3D {
                        Color::rgba(1.0, 0.85, 0.35, 0.95)
                    } else {
                        Color::ICE
                    };
                    fb.draw_circle_2d(sx, sy, 6.0, c);
                    fb.draw_text(sx + 9.0, sy - 7.0, &node.name, 12.0, c);
                }
            }
            _ => {}
        }
    }
}

fn project_point(view: &Mat4, focal: f32, w: f32, h: f32, world_p: Vec3) -> Option<(f32, f32, f32)> {
    let vp = view.transform_point(world_p);
    let depth = -vp.z;
    if depth <= 0.15 {
        return None;
    }
    let sx = w * 0.5 + (vp.x / depth) * focal;
    let sy = h * 0.5 - (vp.y / depth) * focal;
    Some((sx, sy, depth))
}

fn draw_line_3d(fb: &mut FrameBuffer, view: &Mat4, focal: f32, a: Vec3, b: Vec3, c: Color) {
    let va = view.transform_point(a);
    let vb = view.transform_point(b);
    let near = 0.2;
    let (mut p0, mut p1) = (va, vb);
    if -p0.z < near && -p1.z < near {
        return;
    }
    if -p0.z < near {
        let t = (near - (-p0.z)) / ((-p1.z) - (-p0.z));
        p0 = p0.lerp(p1, t);
    } else if -p1.z < near {
        let t = (near - (-p1.z)) / ((-p0.z) - (-p1.z));
        p1 = p1.lerp(p0, t);
    }
    let w = fb.width as f32;
    let h = fb.height as f32;
    let x0 = w * 0.5 + (p0.x / -p0.z) * focal;
    let y0 = h * 0.5 - (p0.y / -p0.z) * focal;
    let x1 = w * 0.5 + (p1.x / -p1.z) * focal;
    let y1 = h * 0.5 - (p1.y / -p1.z) * focal;
    fb.draw_line_2d(x0, y0, x1, y1, c);
}

#[allow(clippy::too_many_arguments)]
fn rasterize_mesh(
    fb: &mut FrameBuffer,
    tris: &[[Vec3; 3]],
    model: &Mat4,
    cam: &Camera3DView,
    focal: f32,
    node: &SceneNode,
    lights: &[LightSample],
    proj: &Project,
    selected: bool,
) {
    let w = fb.width as f32;
    let h = fb.height as f32;

    for tri in tris {
        let w0 = model.transform_point(tri[0]);
        let w1 = model.transform_point(tri[1]);
        let w2 = model.transform_point(tri[2]);

        let e1 = w1.sub(w0);
        let e2 = w2.sub(w0);
        let normal = e1.cross(e2).normalized();
        let center = Vec3::new((w0.x + w1.x + w2.x) / 3.0, (w0.y + w1.y + w2.y) / 3.0, (w0.z + w1.z + w2.z) / 3.0);

        let v0 = cam.view.transform_point(w0);
        let v1 = cam.view.transform_point(w1);
        let v2 = cam.view.transform_point(w2);

        let z0 = -v0.z;
        let z1 = -v1.z;
        let z2 = -v2.z;
        if z0 <= 0.2 || z1 <= 0.2 || z2 <= 0.2 {
            continue;
        }

        let p0 = [w * 0.5 + (v0.x / z0) * focal, h * 0.5 - (v0.y / z0) * focal, z0];
        let p1 = [w * 0.5 + (v1.x / z1) * focal, h * 0.5 - (v1.y / z1) * focal, z1];
        let p2 = [w * 0.5 + (v2.x / z2) * focal, h * 0.5 - (v2.y / z2) * focal, z2];

        // Screen-space signed area (backface culling unless Plane or wireframe)
        let area = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p1[1] - p0[1]) * (p2[0] - p0[0]);
        if node.mesh != MeshShape::Plane && !node.wireframe && area >= 0.0 {
            continue;
        }
        if area.abs() < 0.05 {
            continue;
        }

        if node.wireframe {
            fb.draw_line_2d(p0[0], p0[1], p1[0], p1[1], node.color);
            fb.draw_line_2d(p1[0], p1[1], p2[0], p2[1], node.color);
            fb.draw_line_2d(p2[0], p2[1], p0[0], p0[1], node.color);
            continue;
        }

        // Compute flat face shading (ambient + directional/point + specular + emissive + fog)
        let shaded = if node.unlit {
            node.color
        } else {
            shade_surface(center, normal, cam.eye, node, lights, proj)
        };
        let rgb = [
            (shaded.r.clamp(0.0, 1.0) * 255.0) as u8,
            (shaded.g.clamp(0.0, 1.0) * 255.0) as u8,
            (shaded.b.clamp(0.0, 1.0) * 255.0) as u8,
        ];

        let min_x = p0[0].min(p1[0]).min(p2[0]).floor().max(0.0) as i32;
        let max_x = p0[0].max(p1[0]).max(p2[0]).ceil().min(w - 1.0) as i32;
        let min_y = p0[1].min(p1[1]).min(p2[1]).floor().max(0.0) as i32;
        let max_y = p0[1].max(p1[1]).max(p2[1]).ceil().min(h - 1.0) as i32;

        let inv_area = 1.0 / area;
        for y in min_y..=max_y {
            let py = y as f32 + 0.5;
            for x in min_x..=max_x {
                let px = x as f32 + 0.5;
                let w_0 = ((p1[0] - px) * (p2[1] - py) - (p1[1] - py) * (p2[0] - px)) * inv_area;
                let w_1 = ((p2[0] - px) * (p0[1] - py) - (p2[1] - py) * (p0[0] - px)) * inv_area;
                let w_2 = 1.0 - w_0 - w_1;
                if w_0 >= -1e-4 && w_1 >= -1e-4 && w_2 >= -1e-4 {
                    let inv_z = w_0 / z0 + w_1 / z1 + w_2 / z2;
                    if inv_z > 1e-6 {
                        let depth = 1.0 / inv_z;
                        fb.set_pixel_depth(x, y, depth, rgb);
                    }
                }
            }
        }

        if selected {
            let sel_col = Color::rgba(0.49, 0.83, 0.99, 0.65);
            fb.draw_line_2d(p0[0], p0[1], p1[0], p1[1], sel_col);
            fb.draw_line_2d(p1[0], p1[1], p2[0], p2[1], sel_col);
            fb.draw_line_2d(p2[0], p2[1], p0[0], p0[1], sel_col);
        }
    }
}

fn shade_surface(
    pos: Vec3,
    mut normal: Vec3,
    eye: Vec3,
    node: &SceneNode,
    lights: &[LightSample],
    proj: &Project,
) -> Color {
    let view_dir = eye.sub(pos).normalized();
    if normal.dot(view_dir) < 0.0 && node.mesh == MeshShape::Plane {
        normal = normal.scale(-1.0);
    }

    let amb = proj.world.ambient_strength;
    let mut r = node.color.r * proj.world.ambient_color.r * amb;
    let mut g = node.color.g * proj.world.ambient_color.g * amb;
    let mut b = node.color.b * proj.world.ambient_color.b * amb;

    let shininess = ((1.0 - node.roughness).clamp(0.05, 0.98) * 64.0).max(4.0);
    for l in lights {
        let (ldir, atten) = match l.kind {
            LightKind::Directional => (l.dir.scale(-1.0).normalized(), 1.0),
            LightKind::Point => {
                let dvec = l.pos.sub(pos);
                let dist = dvec.len().max(0.001);
                let att = (1.0 - (dist / l.range)).clamp(0.0, 1.0);
                (dvec.scale(1.0 / dist), att * att)
            }
        };
        let ndotl = normal.dot(ldir).max(0.0);
        let half_v = ldir.add(view_dir).normalized();
        let spec = normal.dot(half_v).max(0.0).powf(shininess) * (0.2 + node.metallic * 0.6) * atten;
        let diff = ndotl * l.intensity * atten;

        r += node.color.r * l.color.r * diff + l.color.r * spec * l.intensity;
        g += node.color.g * l.color.g * diff + l.color.g * spec * l.intensity;
        b += node.color.b * l.color.b * diff + l.color.b * spec * l.intensity;
    }

    if node.emissive > 0.0 {
        r += node.color.r * node.emissive;
        g += node.color.g * node.emissive;
        b += node.color.b * node.emissive;
    }

    let dist = eye.dist(pos);
    let fog = (1.0 - (-dist * proj.world.fog_density).exp()).clamp(0.0, 0.75);
    r = r * (1.0 - fog) + proj.world.fog_color.r * fog;
    g = g * (1.0 - fog) + proj.world.fog_color.g * fog;
    b = b * (1.0 - fog) + proj.world.fog_color.b * fog;

    Color::rgba(r, g, b, node.color.a)
}

fn render_2d_pass(proj: &Project, opts: &RenderOptions, fb: &mut FrameBuffer) {
    let w = fb.width as f32;
    let h = fb.height as f32;

    let (cam_x, cam_y, zoom) = if opts.view == RenderView::GameCamera {
        if let Some(c) = proj.nodes.iter().find(|n| n.visible && n.kind == NodeKind::Camera2D) {
            (c.position.x, c.position.y, c.zoom_2d.max(0.1))
        } else {
            (0.0, 0.0, 1.0)
        }
    } else if proj.mode == DimensionMode::Mode2D {
        (opts.editor_cam.pan_2d[0], opts.editor_cam.pan_2d[1], opts.editor_cam.zoom_2d.max(0.1))
    } else {
        (0.0, 0.0, 1.0)
    };

    if opts.show_grid && proj.world.show_grid && proj.mode == DimensionMode::Mode2D {
        let step = 48.0 * zoom;
        if step >= 12.0 {
            let ox = (w * 0.5 - cam_x * zoom).rem_euclid(step);
            let oy = (h * 0.5 - cam_y * zoom).rem_euclid(step);
            let col = Color::rgba(0.35, 0.48, 0.65, 0.14);
            let mut x = ox;
            while x < w {
                fb.draw_line_2d(x, 0.0, x, h, col);
                x += step;
            }
            let mut y = oy;
            while y < h {
                fb.draw_line_2d(0.0, y, w, y, col);
                y += step;
            }
        }
    }

    let to_screen = |wx: f32, wy: f32| -> (f32, f32) {
        (w * 0.5 + (wx - cam_x) * zoom, h * 0.5 + (wy - cam_y) * zoom)
    };

    for node in &proj.nodes {
        if !node.visible || !node.kind.is_2d() {
            continue;
        }
        let (sx, sy) = to_screen(node.position.x, node.position.y);
        match node.kind {
            NodeKind::Rect2D | NodeKind::Sprite2D => {
                let rw = node.scale.x.abs().max(2.0) * zoom;
                let rh = node.scale.y.abs().max(2.0) * zoom;
                fb.draw_rect_2d(sx, sy, rw, rh, node.corner_radius * zoom, node.color);
                if opts.show_gizmos && opts.selected_id == Some(node.id.as_str()) {
                    draw_rect_outline(fb, sx, sy, rw + 4.0, rh + 4.0, Color::FROST);
                }
            }
            NodeKind::Circle2D => {
                let rad = (node.scale.x.abs().max(4.0) * 0.5) * zoom;
                fb.draw_circle_2d(sx, sy, rad, node.color);
                if opts.show_gizmos && opts.selected_id == Some(node.id.as_str()) {
                    draw_rect_outline(fb, sx, sy, rad * 2.0 + 4.0, rad * 2.0 + 4.0, Color::FROST);
                }
            }
            NodeKind::Text2D => {
                fb.draw_text(sx, sy, &node.text, node.font_size * zoom, node.color);
            }
            NodeKind::Camera2D if opts.show_gizmos => {
                let vw = 320.0 * zoom;
                let vh = 180.0 * zoom;
                draw_rect_outline(fb, sx, sy, vw, vh, Color::ICE);
            }
            _ => {}
        }
    }
}

fn draw_rect_outline(fb: &mut FrameBuffer, cx: f32, cy: f32, w: f32, h: f32, c: Color) {
    let x0 = cx - w * 0.5;
    let x1 = cx + w * 0.5;
    let y0 = cy - h * 0.5;
    let y1 = cy + h * 0.5;
    fb.draw_line_2d(x0, y0, x1, y0, c);
    fb.draw_line_2d(x1, y0, x1, y1, c);
    fb.draw_line_2d(x1, y1, x0, y1, c);
    fb.draw_line_2d(x0, y1, x0, y0, c);
}

fn mesh_triangles(shape: MeshShape) -> Vec<[Vec3; 3]> {
    match shape {
        MeshShape::Plane => {
            let a = Vec3::new(-0.5, 0.0, -0.5);
            let b = Vec3::new(0.5, 0.0, -0.5);
            let c = Vec3::new(0.5, 0.0, 0.5);
            let d = Vec3::new(-0.5, 0.0, 0.5);
            vec![[a, c, b], [a, d, c]]
        }
        MeshShape::Box => box_tris(0.5),
        MeshShape::Cone => cone_tris(12),
        MeshShape::Cylinder => cylinder_tris(12),
        MeshShape::Sphere | MeshShape::Capsule => sphere_tris(10, 8),
        MeshShape::Torus => torus_tris(12, 8),
    }
}

fn box_tris(h: f32) -> Vec<[Vec3; 3]> {
    let p = [
        Vec3::new(-h, -h, -h),
        Vec3::new(h, -h, -h),
        Vec3::new(h, h, -h),
        Vec3::new(-h, h, -h),
        Vec3::new(-h, -h, h),
        Vec3::new(h, -h, h),
        Vec3::new(h, h, h),
        Vec3::new(-h, h, h),
    ];
    let quads = [
        [4, 5, 6, 7], // +z
        [1, 0, 3, 2], // -z
        [5, 1, 2, 6], // +x
        [0, 4, 7, 3], // -x
        [7, 6, 2, 3], // +y
        [0, 1, 5, 4], // -y
    ];
    let mut out = Vec::with_capacity(12);
    for q in quads {
        out.push([p[q[0]], p[q[1]], p[q[2]]]);
        out.push([p[q[0]], p[q[2]], p[q[3]]]);
    }
    out
}

fn cone_tris(seg: usize) -> Vec<[Vec3; 3]> {
    let mut out = Vec::new();
    let tip = Vec3::new(0.0, 0.5, 0.0);
    let base_c = Vec3::new(0.0, -0.5, 0.0);
    for i in 0..seg {
        let a0 = (i as f32 / seg as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / seg as f32) * std::f32::consts::TAU;
        let p0 = Vec3::new(0.5 * a0.cos(), -0.5, 0.5 * a0.sin());
        let p1 = Vec3::new(0.5 * a1.cos(), -0.5, 0.5 * a1.sin());
        out.push([p0, tip, p1]);
        out.push([p1, base_c, p0]);
    }
    out
}

fn cylinder_tris(seg: usize) -> Vec<[Vec3; 3]> {
    let mut out = Vec::new();
    let top_c = Vec3::new(0.0, 0.5, 0.0);
    let bot_c = Vec3::new(0.0, -0.5, 0.0);
    for i in 0..seg {
        let a0 = (i as f32 / seg as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / seg as f32) * std::f32::consts::TAU;
        let t0 = Vec3::new(0.5 * a0.cos(), 0.5, 0.5 * a0.sin());
        let t1 = Vec3::new(0.5 * a1.cos(), 0.5, 0.5 * a1.sin());
        let b0 = Vec3::new(0.5 * a0.cos(), -0.5, 0.5 * a0.sin());
        let b1 = Vec3::new(0.5 * a1.cos(), -0.5, 0.5 * a1.sin());
        out.push([b0, t0, t1]);
        out.push([b0, t1, b1]);
        out.push([t0, top_c, t1]);
        out.push([b1, bot_c, b0]);
    }
    out
}

fn sphere_tris(slices: usize, stacks: usize) -> Vec<[Vec3; 3]> {
    let mut out = Vec::new();
    for st in 0..stacks {
        let v0 = std::f32::consts::PI * (st as f32 / stacks as f32 - 0.5);
        let v1 = std::f32::consts::PI * ((st + 1) as f32 / stacks as f32 - 0.5);
        for sl in 0..slices {
            let u0 = std::f32::consts::TAU * (sl as f32 / slices as f32);
            let u1 = std::f32::consts::TAU * ((sl + 1) as f32 / slices as f32);
            let pt = |u: f32, v: f32| Vec3::new(0.5 * v.cos() * u.cos(), 0.5 * v.sin(), 0.5 * v.cos() * u.sin());
            let a = pt(u0, v0);
            let b = pt(u1, v0);
            let c = pt(u1, v1);
            let d = pt(u0, v1);
            out.push([a, c, b]);
            out.push([a, d, c]);
        }
    }
    out
}

fn torus_tris(major_seg: usize, minor_seg: usize) -> Vec<[Vec3; 3]> {
    let mut out = Vec::new();
    let r_maj = 0.36;
    let r_min = 0.14;
    let pt = |u: f32, v: f32| {
        let x = (r_maj + r_min * v.cos()) * u.cos();
        let y = r_min * v.sin();
        let z = (r_maj + r_min * v.cos()) * u.sin();
        Vec3::new(x, y, z)
    };
    for i in 0..major_seg {
        let u0 = std::f32::consts::TAU * i as f32 / major_seg as f32;
        let u1 = std::f32::consts::TAU * (i + 1) as f32 / major_seg as f32;
        for j in 0..minor_seg {
            let v0 = std::f32::consts::TAU * j as f32 / minor_seg as f32;
            let v1 = std::f32::consts::TAU * (j + 1) as f32 / minor_seg as f32;
            let a = pt(u0, v0);
            let b = pt(u1, v0);
            let c = pt(u1, v1);
            let d = pt(u0, v1);
            out.push([a, b, c]);
            out.push([a, c, d]);
        }
    }
    out
}

fn draw_bitmap_text(fb: &mut FrameBuffer, x: f32, y: f32, text: &str, scale: i32, c: Color) {
    let mut cx = x.round() as i32;
    let cy = y.round() as i32;
    for ch in text.chars() {
        let glyph = glyph_5x7(ch);
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            fb.blend_pixel(
                                cx + col * scale + sx,
                                cy + row as i32 * scale + sy,
                                c.r,
                                c.g,
                                c.b,
                                c.a,
                            );
                        }
                    }
                }
            }
        }
        cx += 6 * scale;
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        ' ' => [0; 7],
        _ => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
    }
}
