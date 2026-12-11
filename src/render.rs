//! Pure-Rust 2D & 3D rasterizer: near-plane clipping, 512x512 9-tap soft PCF shadow map,
//! ACES filmic tone mapping, 14 procedural/OBJ meshes, terrain heightmaps, bloom, particles, and picking.
use crate::math::{Color, Mat4, Vec3};
use crate::physics::{ray_aabb, ParticleInstance};
use crate::scene::{
    parse_obj_triangles, sample_terrain_height, DimensionMode, LightKind, MaterialPattern, MeshShape, NodeKind,
    Project, SceneNode,
};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use std::path::Path;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoMode {
    Select,
    Move,
    Rotate,
    Scale,
}

impl Default for GizmoMode {
    fn default() -> Self {
        Self::Move
    }
}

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
            yaw_deg: 28.0,
            pitch_deg: 22.0,
            distance: 14.5,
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
    pub gizmo_mode: GizmoMode,
    pub show_grid: bool,
    pub show_gizmos: bool,
    pub hud_lines: &'a [String],
    pub particles: &'a [ParticleInstance],
    pub time: f32,
}

pub struct FrameBuffer {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub triangles_drawn: usize,
    depth: Vec<f32>,
}

impl FrameBuffer {
    pub fn new(width: u32, height: u32) -> Self {
        let n = (width * height) as usize;
        Self {
            width,
            height,
            rgba: vec![0; n * 4],
            triangles_drawn: 0,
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
    fn add_glow_pixel(&mut self, x: i32, y: i32, r: f32, g: f32, b: f32, a: f32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = ((y as u32 * self.width + x as u32) * 4) as usize;
        self.rgba[idx] = (self.rgba[idx] as f32 + r * 255.0 * a).clamp(0.0, 255.0) as u8;
        self.rgba[idx + 1] = (self.rgba[idx + 1] as f32 + g * 255.0 * a).clamp(0.0, 255.0) as u8;
        self.rgba[idx + 2] = (self.rgba[idx + 2] as f32 + b * 255.0 * a).clamp(0.0, 255.0) as u8;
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

    pub fn draw_radial_glow(&mut self, cx: f32, cy: f32, radius: f32, c: Color, strength: f32) {
        let r = radius.max(2.0);
        let x0 = (cx - r).floor() as i32;
        let x1 = (cx + r).ceil() as i32;
        let y0 = (cy - r).floor() as i32;
        let y1 = (cy + r).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let d = (dx * dx + dy * dy).sqrt() / r;
                if d < 1.0 {
                    let falloff = (1.0 - d).powf(2.2) * strength;
                    self.add_glow_pixel(x, y, c.r, c.g, c.b, falloff);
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
                    let g = gid.with_scale_and_position(scale, ab_glyph::point(pen_x, baseline));
                    if let Some(q) = font.outline_glyph(g) {
                        let bounds = q.px_bounds();
                        q.draw(|gx, gy, cov| {
                            let px = bounds.min.x as i32 + gx as i32;
                            let py = bounds.min.y as i32 + gy as i32;
                            self.blend_pixel(px, py, color.r, color.g, color.b, color.a * cov);
                        });
                    }
                    pen_x += scaled.h_advance(gid);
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

#[inline]
fn aces_channel(x: f32) -> f32 {
    let x = x.max(0.0);
    ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0)
}

pub fn render_project(proj: &Project, opts: &RenderOptions) -> FrameBuffer {
    let w = opts.width.max(64);
    let h = opts.height.max(64);
    let mut fb = FrameBuffer::new(w, h);

    // 1. Atmospheric Sky Gradient + Starfield
    for y in 0..h {
        let t = (y as f32 / (h.max(2) - 1) as f32).powf(0.92);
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

    if proj.world.show_stars && proj.world.sky_top.r + proj.world.sky_top.g + proj.world.sky_top.b < 0.7 {
        let mut s = 0x1234_5678_9ABC_DEF0u64;
        for _ in 0..48 {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
            let sx = ((s >> 32) as u32 % w) as i32;
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
            let sy = ((s >> 32) as u32 % (h / 2).max(1)) as i32;
            let fade = 1.0 - (sy as f32 / (h as f32 * 0.55));
            let br = (0.28 + ((s & 255) as f32 / 255.0) * 0.42) * fade.max(0.0);
            fb.blend_pixel(sx, sy, 0.85, 0.93, 1.0, br);
        }
    }

    // 2. 3D Pass (try high-poly 4x MSAA GPU hardware pipeline first, automatic CPU fallback)
    let has_3d = proj.mode != DimensionMode::Mode2D
        || proj.nodes.iter().any(|n| matches!(n.kind, NodeKind::Mesh3D | NodeKind::Light3D | NodeKind::Camera3D));
    if has_3d {
        let mut gpu_done = false;
        #[cfg(feature = "gui")]
        if w >= 400 {
            if let Some(gpu_rgba) = crate::gpu::render_headless_gpu_rgba(
                proj,
                w,
                h,
                opts.view,
                opts.editor_cam,
                opts.show_grid,
                opts.time,
            ) {
                if gpu_rgba.len() == fb.rgba.len() {
                    fb.rgba = gpu_rgba;
                    gpu_done = true;
                }
            }
        }
        if !gpu_done {
            render_3d_pass(proj, opts, &mut fb);
        }
    }

    // 3. 2D Pass
    render_2d_pass(proj, opts, &mut fb);

    // 4. Compact Runtime HUD overlay
    if !opts.hud_lines.is_empty() {
        let mut hy = 14.0;
        for line in opts.hud_lines {
            let bw = (line.len() as f32 * 6.9 + 20.0).min(w as f32 - 28.0);
            fb.draw_rect_2d(14.0 + bw * 0.5, hy + 12.0, bw, 24.0, 6.0, Color::rgba(0.03, 0.06, 0.11, 0.80));
            fb.draw_text(24.0, hy + 4.0, line, 14.0, Color::SNOW);
            hy += 30.0;
        }
    }

    fb
}

/// Interactive viewport picking (supports both 3D raycast and 2D hit-test).
pub fn pick_node_at(proj: &Project, opts: &RenderOptions, px: f32, py: f32) -> Option<String> {
    let w = opts.width.max(64) as f32;
    let h = opts.height.max(64) as f32;

    if proj.mode == DimensionMode::Mode2D {
        let (cam_x, cam_y, zoom) = resolve_2d_camera(proj, opts);
        let wx = cam_x + (px - w * 0.5) / zoom;
        let wy = cam_y + (py - h * 0.5) / zoom;
        for n in proj.nodes.iter().rev() {
            if !proj.is_effectively_visible(&n.id) || !n.kind.is_2d() || n.kind == NodeKind::Camera2D {
                continue;
            }
            let wp = proj.world_position(&n.id);
            let hw = (n.scale.x.abs() * 0.5).max(12.0);
            let hh = (n.scale.y.abs() * 0.5).max(12.0);
            if (wx - wp.x).abs() <= hw && (wy - wp.y).abs() <= hh {
                return Some(n.id.clone());
            }
        }
        return None;
    }

    let cam = resolve_3d_camera(proj, opts);
    let focal = (h * 0.5) / (cam.fov_rad * 0.5).tan();
    let dir_cam = Vec3::new((px - w * 0.5) / focal, (h * 0.5 - py) / focal, -1.0).normalized();

    let inv_r = [
        [cam.view.m[0][0], cam.view.m[1][0], cam.view.m[2][0]],
        [cam.view.m[0][1], cam.view.m[1][1], cam.view.m[2][1]],
        [cam.view.m[0][2], cam.view.m[1][2], cam.view.m[2][2]],
    ];
    let dir_world = Vec3::new(
        inv_r[0][0] * dir_cam.x + inv_r[0][1] * dir_cam.y + inv_r[0][2] * dir_cam.z,
        inv_r[1][0] * dir_cam.x + inv_r[1][1] * dir_cam.y + inv_r[1][2] * dir_cam.z,
        inv_r[2][0] * dir_cam.x + inv_r[2][1] * dir_cam.y + inv_r[2][2] * dir_cam.z,
    )
    .normalized();

    let mut best_t = f32::INFINITY;
    let mut best_id = None;
    for n in &proj.nodes {
        if !proj.is_effectively_visible(&n.id) || n.kind != NodeKind::Mesh3D {
            continue;
        }
        let wp = proj.world_position(&n.id);
        let half = Vec3::new(
            (n.scale.x.abs() * 0.5).max(0.25),
            (n.scale.y.abs() * 0.5).max(0.25),
            (n.scale.z.abs() * 0.5).max(0.25),
        );
        if let Some(t) = ray_aabb(cam.eye, dir_world, wp.sub(half), wp.add(half)) {
            if t < best_t {
                best_t = t;
                best_id = Some(n.id.clone());
            }
        }
    }
    best_id
}

#[derive(Clone, Copy)]
struct TriVertex {
    pos: Vec3,
    normal: Vec3,
    uv: [f32; 2],
}

#[derive(Clone, Copy)]
struct ClipVert {
    world: Vec3,
    normal: Vec3,
    view: Vec3,
    uv: [f32; 2],
}

impl ClipVert {
    fn lerp(self, o: Self, t: f32) -> Self {
        Self {
            world: self.world.lerp(o.world, t),
            normal: self.normal.lerp(o.normal, t).normalized(),
            view: self.view.lerp(o.view, t),
            uv: [self.uv[0] + (o.uv[0] - self.uv[0]) * t, self.uv[1] + (o.uv[1] - self.uv[1]) * t],
        }
    }
}

/// Near-plane triangle clipper (`-view.z >= near`).
fn clip_tri_near(tri: [ClipVert; 3], near: f32) -> [Option<[ClipVert; 3]>; 2] {
    let mut inside = Vec::with_capacity(3);
    let mut outside = Vec::with_capacity(3);
    for v in tri {
        if -v.view.z >= near {
            inside.push(v);
        } else {
            outside.push(v);
        }
    }
    match inside.len() {
        3 => [Some(tri), None],
        0 => [None, None],
        1 => {
            let a = inside[0];
            let b = outside[0];
            let c = outside[1];
            let tb = (near - (-a.view.z)) / ((-b.view.z) - (-a.view.z));
            let tc = (near - (-a.view.z)) / ((-c.view.z) - (-a.view.z));
            [Some([a, a.lerp(b, tb), a.lerp(c, tc)]), None]
        }
        2 => {
            let a = inside[0];
            let b = inside[1];
            let c = outside[0];
            let ta = (near - (-a.view.z)) / ((-c.view.z) - (-a.view.z));
            let tb = (near - (-b.view.z)) / ((-c.view.z) - (-b.view.z));
            let ac = a.lerp(c, ta);
            let bc = b.lerp(c, tb);
            [Some([a, b, ac]), Some([b, bc, ac])]
        }
        _ => [None, None],
    }
}

struct Camera3DView {
    view: Mat4,
    eye: Vec3,
    fov_rad: f32,
}

fn resolve_3d_camera(proj: &Project, opts: &RenderOptions) -> Camera3DView {
    if opts.view == RenderView::GameCamera {
        if let Some(cam) = proj.nodes.iter().find(|n| proj.is_effectively_visible(&n.id) && n.kind == NodeKind::Camera3D) {
            let mat = proj.world_matrix(&cam.id);
            let eye = mat.transform_point(Vec3::ZERO);
            let rot = Mat4::rot_y(cam.rotation.y).mul(&Mat4::rot_x(cam.rotation.x));
            let forward = rot.transform_dir(Vec3::new(0.0, 0.0, -1.0)).normalized();
            return Camera3DView {
                view: Mat4::look_at(eye, eye.add(forward), Vec3::UP),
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

fn resolve_2d_camera(proj: &Project, opts: &RenderOptions) -> (f32, f32, f32) {
    if opts.view == RenderView::GameCamera {
        if let Some(c) = proj.nodes.iter().find(|n| proj.is_effectively_visible(&n.id) && n.kind == NodeKind::Camera2D) {
            let p = proj.world_position(&c.id);
            return (p.x, p.y, c.zoom_2d.max(0.1));
        }
        (0.0, 0.0, 1.0)
    } else if proj.mode == DimensionMode::Mode2D {
        (opts.editor_cam.pan_2d[0], opts.editor_cam.pan_2d[1], opts.editor_cam.zoom_2d.max(0.1))
    } else {
        (0.0, 0.0, 1.0)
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

struct ShadowMap {
    size: usize,
    extent: f32,
    light_view: Mat4,
    depth: Vec<f32>,
}

impl ShadowMap {
    fn build(proj: &Project, sun_dir: Vec3) -> Self {
        let size = 512usize;
        let extent = 18.0_f32;
        let eye = sun_dir.scale(-28.0);
        let light_view = Mat4::look_at(eye, Vec3::ZERO, Vec3::UP);
        let mut sm = Self {
            size,
            extent,
            light_view,
            depth: vec![f32::INFINITY; size * size],
        };

        for node in &proj.nodes {
            if !proj.is_effectively_visible(&node.id) || node.kind != NodeKind::Mesh3D || !node.cast_shadow {
                continue;
            }
            let model = proj.world_matrix(&node.id);
            let tris = node_triangles(node);
            for tri in &tris {
                let w0 = model.transform_point(tri[0].pos);
                let w1 = model.transform_point(tri[1].pos);
                let w2 = model.transform_point(tri[2].pos);
                let l0 = light_view.transform_point(w0);
                let l1 = light_view.transform_point(w1);
                let l2 = light_view.transform_point(w2);

                let s0 = sm.to_uv(l0);
                let s1 = sm.to_uv(l1);
                let s2 = sm.to_uv(l2);
                let area = (s1[0] - s0[0]) * (s2[1] - s0[1]) - (s1[1] - s0[1]) * (s2[0] - s0[0]);
                if area.abs() < 0.05 {
                    continue;
                }
                let min_x = s0[0].min(s1[0]).min(s2[0]).floor().max(0.0) as i32;
                let max_x = s0[0].max(s1[0]).max(s2[0]).ceil().min((size - 1) as f32) as i32;
                let min_y = s0[1].min(s1[1]).min(s2[1]).floor().max(0.0) as i32;
                let max_y = s0[1].max(s1[1]).max(s2[1]).ceil().min((size - 1) as f32) as i32;
                let inv_area = 1.0 / area;
                for y in min_y..=max_y {
                    let py = y as f32 + 0.5;
                    for x in min_x..=max_x {
                        let px = x as f32 + 0.5;
                        let w_0 = ((s1[0] - px) * (s2[1] - py) - (s1[1] - py) * (s2[0] - px)) * inv_area;
                        let w_1 = ((s2[0] - px) * (s0[1] - py) - (s2[1] - py) * (s0[0] - px)) * inv_area;
                        let w_2 = 1.0 - w_0 - w_1;
                        if (w_0 >= -1e-4 && w_1 >= -1e-4 && w_2 >= -1e-4) || (w_0 <= 1e-4 && w_1 <= 1e-4 && w_2 <= 1e-4) {
                            let z = w_0 * s0[2] + w_1 * s1[2] + w_2 * s2[2];
                            let idx = y as usize * size + x as usize;
                            if z < sm.depth[idx] {
                                sm.depth[idx] = z;
                            }
                        }
                    }
                }
            }
        }
        sm
    }

    #[inline]
    fn to_uv(&self, lp: Vec3) -> [f32; 3] {
        let half = self.size as f32 * 0.5;
        let scale = half / self.extent;
        [half + lp.x * scale, half - lp.y * scale, -lp.z]
    }

    #[inline]
    fn sample_shadow(&self, world_pos: Vec3) -> f32 {
        let lp = self.light_view.transform_point(world_pos);
        let uv = self.to_uv(lp);
        let z = uv[2];
        let x = uv[0].round() as i32;
        let y = uv[1].round() as i32;
        let max = self.size as i32 - 2;
        if x < 1 || y < 1 || x >= max || y >= max {
            return 1.0;
        }
        let bias = 0.20;
        let mut lit = 0.0_f32;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let d = self.depth[(y + dy) as usize * self.size + (x + dx) as usize];
                if z - bias <= d {
                    lit += 1.0 / 9.0;
                }
            }
        }
        0.42 + 0.58 * lit
    }
}

fn render_3d_pass(proj: &Project, opts: &RenderOptions, fb: &mut FrameBuffer) {
    let cam = resolve_3d_camera(proj, opts);
    let w = fb.width as f32;
    let h = fb.height as f32;
    let focal = (h * 0.5) / (cam.fov_rad * 0.5).tan();

    let mut lights: Vec<LightSample> = proj
        .nodes
        .iter()
        .filter(|n| proj.is_effectively_visible(&n.id) && n.kind == NodeKind::Light3D)
        .map(|n| {
            let rot = Mat4::rot_y(n.rotation.y).mul(&Mat4::rot_x(n.rotation.x));
            let dir = rot.transform_dir(Vec3::new(0.0, 0.0, -1.0)).normalized();
            LightSample {
                kind: n.light_kind,
                pos: proj.world_position(&n.id),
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
            pos: Vec3::new(6.0, 12.0, 6.0),
            dir: Vec3::new(-0.45, -0.82, -0.35).normalized(),
            color: Color::WHITE,
            intensity: 1.2,
            range: 25.0,
        });
    }

    // Atmospheric sun halo
    if let Some(sun) = lights.iter().find(|l| l.kind == LightKind::Directional) {
        let sky_pt = cam.eye.add(sun.dir.scale(-80.0));
        if let Some((sx, sy, _)) = project_point(&cam.view, focal, w, h, sky_pt) {
            fb.draw_radial_glow(sx, sy, 64.0, Color::rgba(0.85, 0.94, 1.0, 1.0), 0.30);
            fb.draw_circle_2d(sx, sy, 9.0, Color::rgba(0.96, 0.99, 1.0, 0.60));
        }
    }

    let shadow_map = if proj.world.shadows_enabled {
        lights
            .iter()
            .find(|l| l.kind == LightKind::Directional)
            .map(|sun| ShadowMap::build(proj, sun.dir))
    } else {
        None
    };

    // Crisp perspective grid
    if opts.show_grid && proj.world.show_grid && proj.mode != DimensionMode::Mode2D {
        let gy = proj.world.floor_y.unwrap_or(0.0);
        for i in -12..=12 {
            let f = i as f32 * 2.0;
            let col = if i == 0 {
                Color::rgba(0.22, 0.74, 0.97, 0.34)
            } else {
                Color::rgba(0.38, 0.50, 0.66, 0.14)
            };
            draw_line_3d(fb, &cam.view, focal, Vec3::new(f, gy, -24.0), Vec3::new(f, gy, 24.0), col);
            draw_line_3d(fb, &cam.view, focal, Vec3::new(-24.0, gy, f), Vec3::new(24.0, gy, f), col);
        }
    }

    // Meshes
    for node in &proj.nodes {
        if !proj.is_effectively_visible(&node.id) {
            continue;
        }
        match node.kind {
            NodeKind::Mesh3D => {
                let tris = node_triangles(node);
                let model = proj.world_matrix(&node.id);
                let is_sel = opts.selected_id == Some(node.id.as_str());
                rasterize_mesh(
                    fb,
                    &tris,
                    &model,
                    &cam,
                    focal,
                    node,
                    &lights,
                    shadow_map.as_ref(),
                    proj,
                    is_sel && opts.show_gizmos,
                );
            }
            NodeKind::Light3D | NodeKind::Camera3D if opts.show_gizmos => {
                let wp = proj.world_position(&node.id);
                if let Some((sx, sy, _)) = project_point(&cam.view, focal, w, h, wp) {
                    let c = if node.kind == NodeKind::Light3D {
                        Color::rgba(1.0, 0.85, 0.35, 0.95)
                    } else {
                        Color::ICE
                    };
                    fb.draw_circle_2d(sx, sy, 5.0, c);
                    fb.draw_text(sx + 8.0, sy - 7.0, &node.name, 11.5, c);
                }
            }
            _ => {}
        }
    }

    // Emissive bloom halos + point light glow + simulated 3D particles
    if proj.world.bloom_enabled {
        for node in &proj.nodes {
            if !proj.is_effectively_visible(&node.id) {
                continue;
            }
            let is_point_light = node.kind == NodeKind::Light3D && node.light_kind == LightKind::Point;
            if node.emissive < 0.25 && !is_point_light {
                continue;
            }
            let wp = proj.world_position(&node.id);
            if let Some((sx, sy, depth)) = project_point(&cam.view, focal, w, h, wp) {
                let rad = (120.0 / depth.max(1.5)).clamp(12.0, 56.0);
                let strg = if is_point_light { 0.35 } else { (node.emissive * 0.28).min(0.45) };
                fb.draw_radial_glow(sx, sy, rad, node.color, strg);
            }
        }
    }

    for p in opts.particles {
        if p.is_2d {
            continue;
        }
        let life_t = (1.0 - p.age / p.lifetime).clamp(0.0, 1.0);
        if let Some((sx, sy, depth)) = project_point(&cam.view, focal, w, h, p.pos) {
            let rad = ((p.size * focal) / depth.max(0.5)).clamp(1.5, 10.0) * (0.4 + 0.6 * life_t);
            fb.draw_circle_2d(sx, sy, rad, Color::rgba(p.color.r, p.color.g, p.color.b, life_t * 0.88));
        }
    }

    if opts.particles.is_empty() {
        for node in &proj.nodes {
            if !proj.is_effectively_visible(&node.id) || node.kind != NodeKind::Particles {
                continue;
            }
            let wp = proj.world_position(&node.id);
            for i in 0..14 {
                let phase = opts.time * 1.1 + i as f32 * 0.43;
                let ang = i as f32 * 2.39996 + opts.time * 0.5;
                let r = 0.2 + phase.fract() * node.scale.x.max(1.2);
                let p = Vec3::new(wp.x + ang.cos() * r, wp.y + phase.fract() * 1.8, wp.z + ang.sin() * r);
                if let Some((sx, sy, depth)) = project_point(&cam.view, focal, w, h, p) {
                    let rad = (14.0 / depth.max(0.6)).clamp(1.5, 6.0);
                    fb.draw_circle_2d(sx, sy, rad, Color::rgba(node.color.r, node.color.g, node.color.b, 0.78));
                }
            }
        }
    }

    // Crisp Transform Gizmo on selected 3D node
    if opts.show_gizmos {
        if let Some(sel_id) = opts.selected_id {
            if let Some(sel) = proj.find_node(sel_id) {
                if !sel.kind.is_2d() {
                    draw_3d_gizmo(fb, &cam.view, focal, proj.world_position(sel_id), opts.gizmo_mode);
                }
            }
        }
    }
}

fn draw_3d_gizmo(fb: &mut FrameBuffer, view: &Mat4, focal: f32, wp: Vec3, mode: GizmoMode) {
    let w = fb.width as f32;
    let h = fb.height as f32;
    let axes = [
        (Vec3::new(1.75, 0.0, 0.0), Color::rgba(0.96, 0.32, 0.34, 0.96)),
        (Vec3::new(0.0, 1.75, 0.0), Color::rgba(0.28, 0.88, 0.50, 0.96)),
        (Vec3::new(0.0, 0.0, 1.75), Color::rgba(0.30, 0.68, 1.0, 0.96)),
    ];
    for (dir, col) in axes {
        let end = wp.add(dir);
        draw_line_3d(fb, view, focal, wp, end, col);
        if let Some((ex, ey, _)) = project_point(view, focal, w, h, end) {
            match mode {
                GizmoMode::Scale => fb.draw_rect_2d(ex, ey, 7.0, 7.0, 1.5, col),
                GizmoMode::Rotate => fb.draw_circle_2d(ex, ey, 4.5, col),
                _ => fb.draw_circle_2d(ex, ey, 3.8, col),
            }
        }
    }
    if mode == GizmoMode::Rotate {
        let segs = 20;
        let rad = 1.4;
        for i in 0..segs {
            let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
            let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
            draw_line_3d(
                fb,
                view,
                focal,
                wp.add(Vec3::new(a0.cos() * rad, 0.0, a0.sin() * rad)),
                wp.add(Vec3::new(a1.cos() * rad, 0.0, a1.sin() * rad)),
                Color::rgba(0.28, 0.88, 0.50, 0.55),
            );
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
    tris: &[[TriVertex; 3]],
    model: &Mat4,
    cam: &Camera3DView,
    focal: f32,
    node: &SceneNode,
    lights: &[LightSample],
    shadow_map: Option<&ShadowMap>,
    proj: &Project,
    selected: bool,
) {
    let w = fb.width as f32;
    let h = fb.height as f32;
    let two_sided = matches!(node.mesh, MeshShape::Plane | MeshShape::Terrain | MeshShape::CustomObj);

    for tri in tris {
        let w0 = model.transform_point(tri[0].pos);
        let w1 = model.transform_point(tri[1].pos);
        let w2 = model.transform_point(tri[2].pos);
        let n0 = model.transform_dir(tri[0].normal).normalized();
        let n1 = model.transform_dir(tri[1].normal).normalized();
        let n2 = model.transform_dir(tri[2].normal).normalized();
        let cv = [
            ClipVert { world: w0, normal: n0, view: cam.view.transform_point(w0), uv: tri[0].uv },
            ClipVert { world: w1, normal: n1, view: cam.view.transform_point(w1), uv: tri[1].uv },
            ClipVert { world: w2, normal: n2, view: cam.view.transform_point(w2), uv: tri[2].uv },
        ];

        for clipped in clip_tri_near(cv, 0.22).into_iter().flatten() {
            let z0 = -clipped[0].view.z;
            let z1 = -clipped[1].view.z;
            let z2 = -clipped[2].view.z;

            let p0 = [w * 0.5 + (clipped[0].view.x / z0) * focal, h * 0.5 - (clipped[0].view.y / z0) * focal];
            let p1 = [w * 0.5 + (clipped[1].view.x / z1) * focal, h * 0.5 - (clipped[1].view.y / z1) * focal];
            let p2 = [w * 0.5 + (clipped[2].view.x / z2) * focal, h * 0.5 - (clipped[2].view.y / z2) * focal];

            let area = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p1[1] - p0[1]) * (p2[0] - p0[0]);
            if !two_sided && !node.wireframe && area >= 0.0 {
                continue;
            }
            if area.abs() < 0.05 {
                continue;
            }

            fb.triangles_drawn += 1;

            if node.wireframe {
                fb.draw_line_2d(p0[0], p0[1], p1[0], p1[1], node.color);
                fb.draw_line_2d(p1[0], p1[1], p2[0], p2[1], node.color);
                fb.draw_line_2d(p2[0], p2[1], p0[0], p0[1], node.color);
                continue;
            }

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
                            let pidx = (y as u32 * fb.width + x as u32) as usize;
                            if depth < fb.depth[pidx] {
                                let b0 = (w_0 / z0) * depth;
                                let b1 = (w_1 / z1) * depth;
                                let b2 = (w_2 / z2) * depth;
                                let wpos = Vec3::new(
                                    clipped[0].world.x * b0 + clipped[1].world.x * b1 + clipped[2].world.x * b2,
                                    clipped[0].world.y * b0 + clipped[1].world.y * b1 + clipped[2].world.y * b2,
                                    clipped[0].world.z * b0 + clipped[1].world.z * b1 + clipped[2].world.z * b2,
                                );
                                let wn = Vec3::new(
                                    clipped[0].normal.x * b0 + clipped[1].normal.x * b1 + clipped[2].normal.x * b2,
                                    clipped[0].normal.y * b0 + clipped[1].normal.y * b1 + clipped[2].normal.y * b2,
                                    clipped[0].normal.z * b0 + clipped[1].normal.z * b1 + clipped[2].normal.z * b2,
                                )
                                .normalized();
                                let uv = [
                                    clipped[0].uv[0] * b0 + clipped[1].uv[0] * b1 + clipped[2].uv[0] * b2,
                                    clipped[0].uv[1] * b0 + clipped[1].uv[1] * b1 + clipped[2].uv[1] * b2,
                                ];

                                let base = eval_material_color(node, wpos, uv);
                                let shaded = if node.unlit {
                                    base
                                } else {
                                    shade_surface(wpos, wn, cam.eye, base, node, lights, shadow_map, proj)
                                };
                                let (rr, gg, bb) = if proj.world.aces_tonemap {
                                    (aces_channel(shaded.r), aces_channel(shaded.g), aces_channel(shaded.b))
                                } else {
                                    (shaded.r.clamp(0.0, 1.0), shaded.g.clamp(0.0, 1.0), shaded.b.clamp(0.0, 1.0))
                                };
                                fb.set_pixel_depth(x, y, depth, [(rr * 255.0) as u8, (gg * 255.0) as u8, (bb * 255.0) as u8]);
                            }
                        }
                    }
                }
            }

            if selected {
                let sel_col = Color::rgba(0.49, 0.83, 0.99, 0.36);
                fb.draw_line_2d(p0[0], p0[1], p1[0], p1[1], sel_col);
                fb.draw_line_2d(p1[0], p1[1], p2[0], p2[1], sel_col);
                fb.draw_line_2d(p2[0], p2[1], p0[0], p0[1], sel_col);
            }
        }
    }
}

#[inline]
fn eval_material_color(node: &SceneNode, wpos: Vec3, _uv: [f32; 2]) -> Color {
    // Altitude snow/slate blending on Terrain
    if node.mesh == MeshShape::Terrain {
        let h_norm = ((wpos.y - node.position.y) / node.terrain_height.max(0.5) * 0.5 + 0.5).clamp(0.0, 1.0);
        let rock = Color::rgba(0.24, 0.31, 0.42, 1.0);
        let snow = node.color;
        return rock.lerp(snow, (h_norm * 1.35 - 0.15).clamp(0.0, 1.0));
    }

    let sec = node.secondary_color.unwrap_or_else(|| {
        Color::rgba(
            (node.color.r * 0.78).clamp(0.0, 1.0),
            (node.color.g * 0.84).clamp(0.0, 1.0),
            (node.color.b * 0.92).clamp(0.0, 1.0),
            node.color.a,
        )
    });
    match node.pattern {
        MaterialPattern::Solid => node.color,
        MaterialPattern::Checker => {
            let cx = (wpos.x * 0.5).floor() as i32;
            let cz = (wpos.z * 0.5).floor() as i32;
            if (cx + cz).rem_euclid(2) == 0 { node.color } else { sec }
        }
        MaterialPattern::Grid => {
            let fx = (wpos.x * 0.5).rem_euclid(1.0);
            let fz = (wpos.z * 0.5).rem_euclid(1.0);
            if fx < 0.045 || fz < 0.045 { sec } else { node.color }
        }
        MaterialPattern::Stripes => {
            if ((wpos.x + wpos.z) * 1.2).sin() > 0.0 { node.color } else { sec }
        }
        MaterialPattern::Frost => {
            let ripple = ((wpos.x * 1.3).sin() * (wpos.z * 1.3).cos() * 0.5 + 0.5).clamp(0.0, 1.0);
            node.color.lerp(sec, ripple * 0.45)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn shade_surface(
    pos: Vec3,
    mut normal: Vec3,
    eye: Vec3,
    base: Color,
    node: &SceneNode,
    lights: &[LightSample],
    shadow_map: Option<&ShadowMap>,
    proj: &Project,
) -> Color {
    let view_dir = eye.sub(pos).normalized();
    if normal.dot(view_dir) < 0.0 && matches!(node.mesh, MeshShape::Plane | MeshShape::Terrain) {
        normal = normal.scale(-1.0);
    }

    let amb = proj.world.ambient_strength;
    let hemi = 0.5 + 0.5 * normal.y;
    let mut r = base.r * proj.world.ambient_color.r * amb * (0.72 + 0.38 * hemi);
    let mut g = base.g * proj.world.ambient_color.g * amb * (0.72 + 0.38 * hemi);
    let mut b = base.b * proj.world.ambient_color.b * amb * (0.72 + 0.38 * hemi);

    let shininess = ((1.0 - node.roughness).clamp(0.05, 0.98) * 64.0).max(6.0);
    for (idx, l) in lights.iter().enumerate() {
        let (ldir, atten) = match l.kind {
            LightKind::Directional => {
                let sh = if idx == 0 {
                    shadow_map.map(|sm| sm.sample_shadow(pos)).unwrap_or(1.0)
                } else {
                    1.0
                };
                (l.dir.scale(-1.0).normalized(), sh)
            }
            LightKind::Point => {
                let dvec = l.pos.sub(pos);
                let dist = dvec.len().max(0.001);
                let att = (1.0 - (dist / l.range)).clamp(0.0, 1.0);
                (dvec.scale(1.0 / dist), att * att)
            }
        };
        let ndotl = normal.dot(ldir).max(0.0);
        let half_v = ldir.add(view_dir).normalized();
        let spec = normal.dot(half_v).max(0.0).powf(shininess) * (0.22 + node.metallic * 0.65) * atten;
        let diff = ndotl * l.intensity * atten;

        r += base.r * l.color.r * diff + l.color.r * spec * l.intensity;
        g += base.g * l.color.g * diff + l.color.g * spec * l.intensity;
        b += base.b * l.color.b * diff + l.color.b * spec * l.intensity;
    }

    let fresnel = (1.0 - normal.dot(view_dir).abs()).clamp(0.0, 1.0).powf(3.0) * 0.16;
    r += proj.world.ambient_color.r * fresnel;
    g += proj.world.ambient_color.g * fresnel;
    b += proj.world.ambient_color.b * fresnel;

    if node.emissive > 0.0 {
        r += base.r * node.emissive;
        g += base.g * node.emissive;
        b += base.b * node.emissive;
    }

    let dist = eye.dist(pos);
    let fog = (1.0 - (-dist * proj.world.fog_density).exp()).clamp(0.0, 0.70);
    r = r * (1.0 - fog) + proj.world.fog_color.r * fog;
    g = g * (1.0 - fog) + proj.world.fog_color.g * fog;
    b = b * (1.0 - fog) + proj.world.fog_color.b * fog;

    Color::rgba(r, g, b, base.a)
}

fn render_2d_pass(proj: &Project, opts: &RenderOptions, fb: &mut FrameBuffer) {
    let w = fb.width as f32;
    let h = fb.height as f32;
    let (cam_x, cam_y, zoom) = resolve_2d_camera(proj, opts);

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
        if !proj.is_effectively_visible(&node.id) || !node.kind.is_2d() {
            continue;
        }
        let wp = proj.world_position(&node.id);
        let (sx, sy) = to_screen(wp.x, wp.y);
        match node.kind {
            NodeKind::Rect2D | NodeKind::Sprite2D => {
                let rw = node.scale.x.abs().max(2.0) * zoom;
                let rh = node.scale.y.abs().max(2.0) * zoom;
                if proj.world.shadows_enabled && node.cast_shadow {
                    fb.draw_rect_2d(sx + 3.0, sy + 5.0, rw, rh, node.corner_radius * zoom, Color::rgba(0.0, 0.0, 0.0, 0.28));
                }
                fb.draw_rect_2d(sx, sy, rw, rh, node.corner_radius * zoom, node.color);
                if node.emissive > 0.2 && proj.world.bloom_enabled {
                    fb.draw_radial_glow(sx, sy, rw.max(rh) * 0.9, node.color, 0.25);
                }
                if opts.show_gizmos && opts.selected_id == Some(node.id.as_str()) {
                    draw_rect_outline(fb, sx, sy, rw + 4.0, rh + 4.0, Color::FROST);
                }
            }
            NodeKind::Circle2D => {
                let rad = (node.scale.x.abs().max(4.0) * 0.5) * zoom;
                if proj.world.shadows_enabled && node.cast_shadow {
                    fb.draw_circle_2d(sx + 2.5, sy + 4.0, rad, Color::rgba(0.0, 0.0, 0.0, 0.28));
                }
                fb.draw_circle_2d(sx, sy, rad, node.color);
                if node.emissive > 0.2 && proj.world.bloom_enabled {
                    fb.draw_radial_glow(sx, sy, rad * 2.2, node.color, 0.28);
                }
                if opts.show_gizmos && opts.selected_id == Some(node.id.as_str()) {
                    draw_rect_outline(fb, sx, sy, rad * 2.0 + 4.0, rad * 2.0 + 4.0, Color::FROST);
                }
            }
            NodeKind::Text2D => fb.draw_text(sx, sy, &node.text, node.font_size * zoom, node.color),
            NodeKind::Camera2D if opts.show_gizmos => draw_rect_outline(fb, sx, sy, 320.0 * zoom, 180.0 * zoom, Color::ICE),
            _ => {}
        }
    }

    for p in opts.particles {
        if !p.is_2d {
            continue;
        }
        let life_t = (1.0 - p.age / p.lifetime).clamp(0.0, 1.0);
        let (sx, sy) = to_screen(p.pos.x, p.pos.y);
        fb.draw_circle_2d(sx, sy, p.size * zoom * life_t, Color::rgba(p.color.r, p.color.g, p.color.b, life_t * 0.9));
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

fn node_triangles(node: &SceneNode) -> Vec<[TriVertex; 3]> {
    match node.mesh {
        MeshShape::Terrain => terrain_tris(node.terrain_subdiv.clamp(6, 36) as usize, node.terrain_seed, node.terrain_height, node.scale),
        MeshShape::CustomObj => {
            if let Some(ref src) = node.obj_data {
                let raw = parse_obj_triangles(src);
                if !raw.is_empty() {
                    return raw
                        .into_iter()
                        .map(|[a, b, c]| {
                            let n = b.sub(a).cross(c.sub(a)).normalized();
                            [
                                TriVertex { pos: a, normal: n, uv: [0.0, 0.0] },
                                TriVertex { pos: b, normal: n, uv: [1.0, 0.0] },
                                TriVertex { pos: c, normal: n, uv: [0.5, 1.0] },
                            ]
                        })
                        .collect();
                }
            }
            box_tris(0.5)
        }
        MeshShape::Plane => {
            let n = Vec3::UP;
            let a = TriVertex { pos: Vec3::new(-0.5, 0.0, -0.5), normal: n, uv: [0.0, 0.0] };
            let b = TriVertex { pos: Vec3::new(0.5, 0.0, -0.5), normal: n, uv: [1.0, 0.0] };
            let c = TriVertex { pos: Vec3::new(0.5, 0.0, 0.5), normal: n, uv: [1.0, 1.0] };
            let d = TriVertex { pos: Vec3::new(-0.5, 0.0, 0.5), normal: n, uv: [0.0, 1.0] };
            vec![[a, c, b], [a, d, c]]
        }
        MeshShape::Box => box_tris(0.5),
        MeshShape::Cone => cone_tris(16),
        MeshShape::Cylinder => cylinder_tris(16),
        MeshShape::Sphere => sphere_tris(14, 10),
        MeshShape::Capsule => capsule_tris(14, 8),
        MeshShape::Torus => torus_tris(16, 10),
        MeshShape::Wedge => wedge_tris(),
        MeshShape::Arch => arch_tris(),
        MeshShape::Stairs => stairs_tris(5),
        MeshShape::Tree => tree_tris(),
        MeshShape::Rock => rock_tris(),
    }
}

fn terrain_tris(subdiv: usize, seed: u64, amp: f32, scale: Vec3) -> Vec<[TriVertex; 3]> {
    let sx = scale.x.abs().max(1.0);
    let sz = scale.z.abs().max(1.0);
    let sy = scale.y.abs().max(0.1);
    let mut out = Vec::with_capacity(subdiv * subdiv * 2);
    let sample = |ix: usize, iz: usize| -> TriVertex {
        let u = ix as f32 / subdiv as f32;
        let v = iz as f32 / subdiv as f32;
        let lx = u - 0.5;
        let lz = v - 0.5;
        let wx = lx * sx;
        let wz = lz * sz;
        let h = sample_terrain_height(wx, wz, seed, amp);
        let eps = 0.25;
        let hx = sample_terrain_height(wx + eps, wz, seed, amp) - sample_terrain_height(wx - eps, wz, seed, amp);
        let hz = sample_terrain_height(wx, wz + eps, seed, amp) - sample_terrain_height(wx, wz - eps, seed, amp);
        let n = Vec3::new(-hx, 2.0 * eps, -hz).normalized();
        TriVertex { pos: Vec3::new(lx, h / sy, lz), normal: n, uv: [u, v] }
    };
    for iz in 0..subdiv {
        for ix in 0..subdiv {
            let a = sample(ix, iz);
            let b = sample(ix + 1, iz);
            let c = sample(ix + 1, iz + 1);
            let d = sample(ix, iz + 1);
            out.push([a, c, b]);
            out.push([a, d, c]);
        }
    }
    out
}

fn push_box_offset(out: &mut Vec<[TriVertex; 3]>, center: Vec3, half: Vec3) {
    let p = [
        Vec3::new(center.x - half.x, center.y - half.y, center.z - half.z),
        Vec3::new(center.x + half.x, center.y - half.y, center.z - half.z),
        Vec3::new(center.x + half.x, center.y + half.y, center.z - half.z),
        Vec3::new(center.x - half.x, center.y + half.y, center.z - half.z),
        Vec3::new(center.x - half.x, center.y - half.y, center.z + half.z),
        Vec3::new(center.x + half.x, center.y - half.y, center.z + half.z),
        Vec3::new(center.x + half.x, center.y + half.y, center.z + half.z),
        Vec3::new(center.x - half.x, center.y + half.y, center.z + half.z),
    ];
    let quads = [
        ([4, 5, 6, 7], Vec3::new(0.0, 0.0, 1.0)),
        ([1, 0, 3, 2], Vec3::new(0.0, 0.0, -1.0)),
        ([5, 1, 2, 6], Vec3::new(1.0, 0.0, 0.0)),
        ([0, 4, 7, 3], Vec3::new(-1.0, 0.0, 0.0)),
        ([7, 6, 2, 3], Vec3::new(0.0, 1.0, 0.0)),
        ([0, 1, 5, 4], Vec3::new(0.0, -1.0, 0.0)),
    ];
    for (q, n) in quads {
        let v0 = TriVertex { pos: p[q[0]], normal: n, uv: [0.0, 0.0] };
        let v1 = TriVertex { pos: p[q[1]], normal: n, uv: [1.0, 0.0] };
        let v2 = TriVertex { pos: p[q[2]], normal: n, uv: [1.0, 1.0] };
        let v3 = TriVertex { pos: p[q[3]], normal: n, uv: [0.0, 1.0] };
        out.push([v0, v1, v2]);
        out.push([v0, v2, v3]);
    }
}

fn box_tris(h: f32) -> Vec<[TriVertex; 3]> {
    let mut out = Vec::with_capacity(12);
    push_box_offset(&mut out, Vec3::ZERO, Vec3::new(h, h, h));
    out
}

fn wedge_tris() -> Vec<[TriVertex; 3]> {
    let h = 0.5;
    let blf = Vec3::new(-h, -h, h);
    let brf = Vec3::new(h, -h, h);
    let blb = Vec3::new(-h, -h, -h);
    let brb = Vec3::new(h, -h, -h);
    let tlb = Vec3::new(-h, h, -h);
    let trb = Vec3::new(h, h, -h);
    let tri = |a: Vec3, b: Vec3, c: Vec3| {
        let n = b.sub(a).cross(c.sub(a)).normalized();
        [
            TriVertex { pos: a, normal: n, uv: [0.0, 0.0] },
            TriVertex { pos: b, normal: n, uv: [1.0, 0.0] },
            TriVertex { pos: c, normal: n, uv: [0.5, 1.0] },
        ]
    };
    vec![
        tri(blf, brf, trb),
        tri(blf, trb, tlb),
        tri(brb, blb, tlb),
        tri(brb, tlb, trb),
        tri(blb, blf, tlb),
        tri(brf, brb, trb),
        tri(blb, brb, brf),
        tri(blb, brf, blf),
    ]
}

fn arch_tris() -> Vec<[TriVertex; 3]> {
    let mut out = Vec::new();
    push_box_offset(&mut out, Vec3::new(-0.36, 0.0, 0.0), Vec3::new(0.14, 0.5, 0.22));
    push_box_offset(&mut out, Vec3::new(0.36, 0.0, 0.0), Vec3::new(0.14, 0.5, 0.22));
    push_box_offset(&mut out, Vec3::new(0.0, 0.40, 0.0), Vec3::new(0.50, 0.12, 0.24));
    out
}

fn stairs_tris(steps: usize) -> Vec<[TriVertex; 3]> {
    let mut out = Vec::new();
    let step_h = 1.0 / steps as f32;
    let step_d = 1.0 / steps as f32;
    for i in 0..steps {
        let h = step_h * (i + 1) as f32;
        let z = 0.5 - step_d * (i as f32 + 0.5);
        push_box_offset(&mut out, Vec3::new(0.0, -0.5 + h * 0.5, z), Vec3::new(0.5, h * 0.5, step_d * 0.5));
    }
    out
}

fn tree_tris() -> Vec<[TriVertex; 3]> {
    let mut out = Vec::new();
    // Trunk
    push_box_offset(&mut out, Vec3::new(0.0, -0.35, 0.0), Vec3::new(0.08, 0.16, 0.08));
    // 3 stylized pine tiers
    for (y_base, y_top, rad) in [(-0.22, 0.18, 0.44), (0.02, 0.36, 0.34), (0.22, 0.52, 0.22)] {
        let seg = 8;
        let tip = Vec3::new(0.0, y_top, 0.0);
        for i in 0..seg {
            let a0 = (i as f32 / seg as f32) * std::f32::consts::TAU;
            let a1 = ((i + 1) as f32 / seg as f32) * std::f32::consts::TAU;
            let p0 = Vec3::new(rad * a0.cos(), y_base, rad * a0.sin());
            let p1 = Vec3::new(rad * a1.cos(), y_base, rad * a1.sin());
            let n = p1.sub(p0).cross(tip.sub(p0)).normalized().scale(-1.0);
            out.push([
                TriVertex { pos: p0, normal: n, uv: [0.0, 0.0] },
                TriVertex { pos: tip, normal: n, uv: [0.5, 1.0] },
                TriVertex { pos: p1, normal: n, uv: [1.0, 0.0] },
            ]);
        }
    }
    out
}

fn rock_tris() -> Vec<[TriVertex; 3]> {
    let base = sphere_tris(7, 5);
    base.into_iter()
        .map(|mut tri| {
            for v in &mut tri {
                let d = 0.85 + 0.28 * ((v.pos.x * 7.0).sin() * (v.pos.z * 5.0).cos());
                v.pos = Vec3::new(v.pos.x * d * 1.1, v.pos.y * d * 0.78, v.pos.z * d);
            }
            let n = tri[1].pos.sub(tri[0].pos).cross(tri[2].pos.sub(tri[0].pos)).normalized();
            for v in &mut tri {
                v.normal = n;
            }
            tri
        })
        .collect()
}

fn cone_tris(seg: usize) -> Vec<[TriVertex; 3]> {
    let mut out = Vec::new();
    let tip_p = Vec3::new(0.0, 0.5, 0.0);
    let base_c = TriVertex { pos: Vec3::new(0.0, -0.5, 0.0), normal: Vec3::new(0.0, -1.0, 0.0), uv: [0.5, 0.5] };
    for i in 0..seg {
        let a0 = (i as f32 / seg as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / seg as f32) * std::f32::consts::TAU;
        let p0 = Vec3::new(0.5 * a0.cos(), -0.5, 0.5 * a0.sin());
        let p1 = Vec3::new(0.5 * a1.cos(), -0.5, 0.5 * a1.sin());
        let n0 = Vec3::new(a0.cos(), 0.5, a0.sin()).normalized();
        let n1 = Vec3::new(a1.cos(), 0.5, a1.sin()).normalized();
        let nt = n0.add(n1).normalized();
        out.push([
            TriVertex { pos: p0, normal: n0, uv: [0.0, 0.0] },
            TriVertex { pos: tip_p, normal: nt, uv: [0.5, 1.0] },
            TriVertex { pos: p1, normal: n1, uv: [1.0, 0.0] },
        ]);
        out.push([
            TriVertex { pos: p1, normal: Vec3::new(0.0, -1.0, 0.0), uv: [1.0, 0.0] },
            base_c,
            TriVertex { pos: p0, normal: Vec3::new(0.0, -1.0, 0.0), uv: [0.0, 0.0] },
        ]);
    }
    out
}

fn cylinder_tris(seg: usize) -> Vec<[TriVertex; 3]> {
    let mut out = Vec::new();
    let top_c = TriVertex { pos: Vec3::new(0.0, 0.5, 0.0), normal: Vec3::UP, uv: [0.5, 0.5] };
    let bot_c = TriVertex { pos: Vec3::new(0.0, -0.5, 0.0), normal: Vec3::new(0.0, -1.0, 0.0), uv: [0.5, 0.5] };
    for i in 0..seg {
        let a0 = (i as f32 / seg as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / seg as f32) * std::f32::consts::TAU;
        let n0 = Vec3::new(a0.cos(), 0.0, a0.sin());
        let n1 = Vec3::new(a1.cos(), 0.0, a1.sin());
        let t0 = Vec3::new(0.5 * a0.cos(), 0.5, 0.5 * a0.sin());
        let t1 = Vec3::new(0.5 * a1.cos(), 0.5, 0.5 * a1.sin());
        let b0 = Vec3::new(0.5 * a0.cos(), -0.5, 0.5 * a0.sin());
        let b1 = Vec3::new(0.5 * a1.cos(), -0.5, 0.5 * a1.sin());
        out.push([
            TriVertex { pos: b0, normal: n0, uv: [0.0, 0.0] },
            TriVertex { pos: t0, normal: n0, uv: [0.0, 1.0] },
            TriVertex { pos: t1, normal: n1, uv: [1.0, 1.0] },
        ]);
        out.push([
            TriVertex { pos: b0, normal: n0, uv: [0.0, 0.0] },
            TriVertex { pos: t1, normal: n1, uv: [1.0, 1.0] },
            TriVertex { pos: b1, normal: n1, uv: [1.0, 0.0] },
        ]);
        out.push([
            TriVertex { pos: t0, normal: Vec3::UP, uv: [0.0, 0.0] },
            top_c,
            TriVertex { pos: t1, normal: Vec3::UP, uv: [1.0, 0.0] },
        ]);
        out.push([
            TriVertex { pos: b1, normal: Vec3::new(0.0, -1.0, 0.0), uv: [1.0, 0.0] },
            bot_c,
            TriVertex { pos: b0, normal: Vec3::new(0.0, -1.0, 0.0), uv: [0.0, 0.0] },
        ]);
    }
    out
}

fn sphere_tris(slices: usize, stacks: usize) -> Vec<[TriVertex; 3]> {
    let mut out = Vec::new();
    for st in 0..stacks {
        let v0 = std::f32::consts::PI * (st as f32 / stacks as f32 - 0.5);
        let v1 = std::f32::consts::PI * ((st + 1) as f32 / stacks as f32 - 0.5);
        for sl in 0..slices {
            let u0 = std::f32::consts::TAU * (sl as f32 / slices as f32);
            let u1 = std::f32::consts::TAU * ((sl + 1) as f32 / slices as f32);
            let vtx = |u: f32, v: f32| {
                let n = Vec3::new(v.cos() * u.cos(), v.sin(), v.cos() * u.sin());
                TriVertex { pos: n.scale(0.5), normal: n, uv: [u / std::f32::consts::TAU, v / std::f32::consts::PI + 0.5] }
            };
            let a = vtx(u0, v0);
            let b = vtx(u1, v0);
            let c = vtx(u1, v1);
            let d = vtx(u0, v1);
            out.push([a, c, b]);
            out.push([a, d, c]);
        }
    }
    out
}

fn capsule_tris(slices: usize, stacks: usize) -> Vec<[TriVertex; 3]> {
    let mut out = Vec::new();
    for st in 0..stacks {
        let v0 = std::f32::consts::PI * (st as f32 / stacks as f32 - 0.5);
        let v1 = std::f32::consts::PI * ((st + 1) as f32 / stacks as f32 - 0.5);
        for sl in 0..slices {
            let u0 = std::f32::consts::TAU * (sl as f32 / slices as f32);
            let u1 = std::f32::consts::TAU * ((sl + 1) as f32 / slices as f32);
            let vtx = |u: f32, v: f32| {
                let n = Vec3::new(v.cos() * u.cos(), v.sin(), v.cos() * u.sin());
                let y_off = if n.y >= 0.0 { 0.18 } else { -0.18 };
                let p = Vec3::new(n.x * 0.36, n.y * 0.32 + y_off, n.z * 0.36);
                TriVertex { pos: p, normal: n, uv: [0.0, 0.0] }
            };
            let a = vtx(u0, v0);
            let b = vtx(u1, v0);
            let c = vtx(u1, v1);
            let d = vtx(u0, v1);
            out.push([a, c, b]);
            out.push([a, d, c]);
        }
    }
    out
}

fn torus_tris(major_seg: usize, minor_seg: usize) -> Vec<[TriVertex; 3]> {
    let mut out = Vec::new();
    let r_maj = 0.36;
    let r_min = 0.14;
    let vtx = |u: f32, v: f32| {
        let cx = r_maj * u.cos();
        let cz = r_maj * u.sin();
        let p = Vec3::new((r_maj + r_min * v.cos()) * u.cos(), r_min * v.sin(), (r_maj + r_min * v.cos()) * u.sin());
        let n = p.sub(Vec3::new(cx, 0.0, cz)).normalized();
        TriVertex { pos: p, normal: n, uv: [0.0, 0.0] }
    };
    for i in 0..major_seg {
        let u0 = std::f32::consts::TAU * i as f32 / major_seg as f32;
        let u1 = std::f32::consts::TAU * (i + 1) as f32 / major_seg as f32;
        for j in 0..minor_seg {
            let v0 = std::f32::consts::TAU * j as f32 / minor_seg as f32;
            let v1 = std::f32::consts::TAU * (j + 1) as f32 / minor_seg as f32;
            let a = vtx(u0, v0);
            let b = vtx(u1, v0);
            let c = vtx(u1, v1);
            let d = vtx(u0, v1);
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
