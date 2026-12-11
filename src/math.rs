//! Pure-Rust 2D/3D math primitives, transforms, and Summer-compatible variant parsing.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };
    pub const ONE: Self = Self { x: 1.0, y: 1.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y)
    }

    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }

    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s)
    }

    pub fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    pub fn dist(self, o: Self) -> f32 {
        self.sub(o).len()
    }

    pub fn normalized(self) -> Self {
        let l = self.len();
        if l > 1e-6 {
            self.scale(1.0 / l)
        } else {
            Self::ZERO
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0, z: 0.0 };
    pub const ONE: Self = Self { x: 1.0, y: 1.0, z: 1.0 };
    pub const UP: Self = Self { x: 0.0, y: 1.0, z: 0.0 };

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }

    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    pub fn mul_comp(self, o: Self) -> Self {
        Self::new(self.x * o.x, self.y * o.y, self.z * o.z)
    }

    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }

    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn dist(self, o: Self) -> f32 {
        self.sub(o).len()
    }

    pub fn normalized(self) -> Self {
        let l = self.len();
        if l > 1e-6 {
            self.scale(1.0 / l)
        } else {
            Self::ZERO
        }
    }

    pub fn lerp(self, o: Self, t: f32) -> Self {
        Self::new(
            self.x + (o.x - self.x) * t,
            self.y + (o.y - self.y) * t,
            self.z + (o.z - self.z) * t,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Default for Color {
    fn default() -> Self {
        Self::WHITE
    }
}

impl Color {
    pub const WHITE: Self = Self::rgba(1.0, 1.0, 1.0, 1.0);
    pub const BLACK: Self = Self::rgba(0.0, 0.0, 0.0, 1.0);
    pub const ICE: Self = Self::rgba(0.22, 0.74, 0.97, 1.0);
    pub const FROST: Self = Self::rgba(0.49, 0.83, 0.99, 1.0);
    pub const SNOW: Self = Self::rgba(0.92, 0.96, 1.0, 1.0);

    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub fn lerp(self, o: Self, t: f32) -> Self {
        Self::rgba(
            self.r + (o.r - self.r) * t,
            self.g + (o.g - self.g) * t,
            self.b + (o.b - self.b) * t,
            self.a + (o.a - self.a) * t,
        )
    }

    pub fn from_u8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self::rgba(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0)
    }

    pub fn to_u8(self) -> [u8; 4] {
        [
            (self.r.clamp(0.0, 1.0) * 255.0) as u8,
            (self.g.clamp(0.0, 1.0) * 255.0) as u8,
            (self.b.clamp(0.0, 1.0) * 255.0) as u8,
            (self.a.clamp(0.0, 1.0) * 255.0) as u8,
        ]
    }

    pub fn to_hex(self) -> String {
        let [r, g, b, a] = self.to_u8();
        if a == 255 {
            format!("#{r:02x}{g:02x}{b:02x}")
        } else {
            format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
        }
    }

    pub fn parse_str(s: &str) -> Option<Self> {
        let s = s.trim();
        if let Some(hex) = s.strip_prefix('#') {
            if hex.len() == 6 {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                return Some(Self::from_u8(r, g, b, 255));
            } else if hex.len() == 8 {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
                return Some(Self::from_u8(r, g, b, a));
            }
        }
        let inner = s
            .strip_prefix("Color(")
            .and_then(|v| v.strip_suffix(')'))
            .or_else(|| s.strip_prefix("rgba(").and_then(|v| v.strip_suffix(')')))?;
        let nums: Vec<f32> = inner
            .split(',')
            .filter_map(|p| p.trim().parse::<f32>().ok())
            .collect();
        match nums.as_slice() {
            [r, g, b] => Some(Self::rgba(*r, *g, *b, 1.0)),
            [r, g, b, a] => Some(Self::rgba(*r, *g, *b, *a)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Mat4 {
    pub m: [[f32; 4]; 4],
}

impl Mat4 {
    pub fn identity() -> Self {
        Self {
            m: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn mul(&self, o: &Self) -> Self {
        let mut out = [[0.0; 4]; 4];
        for r in 0..4 {
            for c in 0..4 {
                out[r][c] = (0..4).map(|k| self.m[r][k] * o.m[k][c]).sum();
            }
        }
        Self { m: out }
    }

    pub fn mul_vec4(&self, v: [f32; 4]) -> [f32; 4] {
        [
            self.m[0][0] * v[0] + self.m[0][1] * v[1] + self.m[0][2] * v[2] + self.m[0][3] * v[3],
            self.m[1][0] * v[0] + self.m[1][1] * v[1] + self.m[1][2] * v[2] + self.m[1][3] * v[3],
            self.m[2][0] * v[0] + self.m[2][1] * v[1] + self.m[2][2] * v[2] + self.m[2][3] * v[3],
            self.m[3][0] * v[0] + self.m[3][1] * v[1] + self.m[3][2] * v[2] + self.m[3][3] * v[3],
        ]
    }

    pub fn transform_point(&self, p: Vec3) -> Vec3 {
        let v = self.mul_vec4([p.x, p.y, p.z, 1.0]);
        Vec3::new(v[0], v[1], v[2])
    }

    pub fn transform_dir(&self, d: Vec3) -> Vec3 {
        let v = self.mul_vec4([d.x, d.y, d.z, 0.0]);
        Vec3::new(v[0], v[1], v[2])
    }

    pub fn translation(t: Vec3) -> Self {
        let mut s = Self::identity();
        s.m[0][3] = t.x;
        s.m[1][3] = t.y;
        s.m[2][3] = t.z;
        s
    }

    pub fn scale(s: Vec3) -> Self {
        let mut out = Self::identity();
        out.m[0][0] = s.x;
        out.m[1][1] = s.y;
        out.m[2][2] = s.z;
        out
    }

    pub fn rot_x(deg: f32) -> Self {
        let r = deg.to_radians();
        let (s, c) = r.sin_cos();
        Self {
            m: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, c, -s, 0.0],
                [0.0, s, c, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn rot_y(deg: f32) -> Self {
        let r = deg.to_radians();
        let (s, c) = r.sin_cos();
        Self {
            m: [
                [c, 0.0, s, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [-s, 0.0, c, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn rot_z(deg: f32) -> Self {
        let r = deg.to_radians();
        let (s, c) = r.sin_cos();
        Self {
            m: [
                [c, -s, 0.0, 0.0],
                [s, c, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn trs(pos: Vec3, rot_deg: Vec3, scale: Vec3) -> Self {
        let t = Self::translation(pos);
        let ry = Self::rot_y(rot_deg.y);
        let rx = Self::rot_x(rot_deg.x);
        let rz = Self::rot_z(rot_deg.z);
        let sc = Self::scale(scale);
        t.mul(&ry).mul(&rx).mul(&rz).mul(&sc)
    }

    pub fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Self {
        let f = target.sub(eye).normalized();
        let r = f.cross(up).normalized();
        let u = r.cross(f);
        Self {
            m: [
                [r.x, r.y, r.z, -r.dot(eye)],
                [u.x, u.y, u.z, -u.dot(eye)],
                [-f.x, -f.y, -f.z, f.dot(eye)],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }
}

/// Parse a `Vec3` from either JSON `[x, y, z]`, `{x, y, z}`, or `"Vector3(x, y, z)"`.
pub fn parse_vec3(v: &Value) -> Option<Vec3> {
    if let Some(s) = v.as_str() {
        let inner = s
            .trim()
            .strip_prefix("Vector3(")
            .or_else(|| s.trim().strip_prefix("vec3("))
            .or_else(|| s.trim().strip_prefix("Vector2("))
            .and_then(|x| x.strip_suffix(')'))?;
        let parts: Vec<f32> = inner.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        if parts.len() == 3 {
            return Some(Vec3::new(parts[0], parts[1], parts[2]));
        }
        if parts.len() == 2 {
            return Some(Vec3::new(parts[0], parts[1], 0.0));
        }
    }
    if let Some(arr) = v.as_array() {
        if arr.len() >= 3 {
            return Some(Vec3::new(
                arr[0].as_f64()? as f32,
                arr[1].as_f64()? as f32,
                arr[2].as_f64()? as f32,
            ));
        }
        if arr.len() == 2 {
            return Some(Vec3::new(arr[0].as_f64()? as f32, arr[1].as_f64()? as f32, 0.0));
        }
    }
    if let Some(obj) = v.as_object() {
        let x = obj.get("x").and_then(|v| v.as_f64())? as f32;
        let y = obj.get("y").and_then(|v| v.as_f64())? as f32;
        let z = obj.get("z").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        return Some(Vec3::new(x, y, z));
    }
    None
}

/// Parse a `Color` from JSON `"#rrggbb"`, `"Color(r,g,b,a)"`, `[r,g,b(,a)]`, or `{r,g,b,a}`.
pub fn parse_color(v: &Value) -> Option<Color> {
    if let Some(s) = v.as_str() {
        return Color::parse_str(s);
    }
    if let Some(arr) = v.as_array() {
        if arr.len() >= 3 {
            let r = arr[0].as_f64()? as f32;
            let g = arr[1].as_f64()? as f32;
            let b = arr[2].as_f64()? as f32;
            let a = arr.get(3).and_then(|x| x.as_f64()).unwrap_or(1.0) as f32;
            return Some(Color::rgba(r, g, b, a));
        }
    }
    if let Some(obj) = v.as_object() {
        let r = obj.get("r").and_then(|x| x.as_f64())? as f32;
        let g = obj.get("g").and_then(|x| x.as_f64())? as f32;
        let b = obj.get("b").and_then(|x| x.as_f64())? as f32;
        let a = obj.get("a").and_then(|x| x.as_f64()).unwrap_or(1.0) as f32;
        return Some(Color::rgba(r, g, b, a));
    }
    None
}
