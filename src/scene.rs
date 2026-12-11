//! Unified 2D & 3D scene graph, materials, hierarchical transforms, and project schema (`winter.toml`).
use crate::math::{parse_color, parse_vec3, Color, Mat4, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DimensionMode {
    Mode2D,
    Mode3D,
    Hybrid,
}

impl Default for DimensionMode {
    fn default() -> Self {
        Self::Mode3D
    }
}

impl DimensionMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mode2D => "2D",
            Self::Mode3D => "3D",
            Self::Hybrid => "2D+3D",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeKind {
    Node3D,
    Mesh3D,
    Light3D,
    Camera3D,
    Node2D,
    Rect2D,
    Circle2D,
    Text2D,
    Sprite2D,
    Camera2D,
    Particles,
    AudioSource,
}

impl Default for NodeKind {
    fn default() -> Self {
        Self::Mesh3D
    }
}

impl NodeKind {
    pub const ALL: [NodeKind; 12] = [
        Self::Mesh3D,
        Self::Light3D,
        Self::Camera3D,
        Self::Node3D,
        Self::Rect2D,
        Self::Circle2D,
        Self::Text2D,
        Self::Sprite2D,
        Self::Camera2D,
        Self::Node2D,
        Self::Particles,
        Self::AudioSource,
    ];

    pub fn from_str_flex(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "node3d" | "node_3d" => Some(Self::Node3D),
            "mesh3d" | "mesh_3d" | "meshinstance3d" | "box" | "sphere" => Some(Self::Mesh3D),
            "light3d" | "light_3d" | "directionallight3d" | "omnilight3d" | "light" => Some(Self::Light3D),
            "camera3d" | "camera_3d" | "cam3d" => Some(Self::Camera3D),
            "node2d" | "node_2d" => Some(Self::Node2D),
            "rect2d" | "rect_2d" | "colorrect" | "rect" => Some(Self::Rect2D),
            "circle2d" | "circle_2d" | "circle" => Some(Self::Circle2D),
            "text2d" | "text_2d" | "label" | "text" => Some(Self::Text2D),
            "sprite2d" | "sprite_2d" | "sprite" => Some(Self::Sprite2D),
            "camera2d" | "camera_2d" | "cam2d" => Some(Self::Camera2D),
            "particles" | "gpuparticles3d" | "cpuparticles2d" => Some(Self::Particles),
            "audiosource" | "audio_source" | "audiostreamplayer" => Some(Self::AudioSource),
            _ => None,
        }
    }

    pub fn is_2d(self) -> bool {
        matches!(
            self,
            Self::Node2D | Self::Rect2D | Self::Circle2D | Self::Text2D | Self::Sprite2D | Self::Camera2D
        )
    }

    pub fn short_tag(self) -> &'static str {
        match self {
            Self::Node3D => "3D",
            Self::Mesh3D => "MESH",
            Self::Light3D => "LIT",
            Self::Camera3D => "CAM3",
            Self::Node2D => "2D",
            Self::Rect2D => "RECT",
            Self::Circle2D => "CIRC",
            Self::Text2D => "TEXT",
            Self::Sprite2D => "SPR",
            Self::Camera2D => "CAM2",
            Self::Particles => "FX",
            Self::AudioSource => "SFX",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeshShape {
    Box,
    Sphere,
    Plane,
    Cylinder,
    Capsule,
    Cone,
    Torus,
}

impl Default for MeshShape {
    fn default() -> Self {
        Self::Box
    }
}

impl MeshShape {
    pub const ALL: [MeshShape; 7] = [
        Self::Box,
        Self::Sphere,
        Self::Plane,
        Self::Cylinder,
        Self::Capsule,
        Self::Cone,
        Self::Torus,
    ];

    pub fn from_str_flex(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "box" | "boxmesh" | "cube" => Some(Self::Box),
            "sphere" | "spheremesh" | "ball" => Some(Self::Sphere),
            "plane" | "planemesh" | "quad" | "floor" => Some(Self::Plane),
            "cylinder" | "cylindermesh" => Some(Self::Cylinder),
            "capsule" | "capsulemesh" => Some(Self::Capsule),
            "cone" | "conemesh" | "pyramid" => Some(Self::Cone),
            "torus" | "torusmesh" | "ring" => Some(Self::Torus),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialPattern {
    Solid,
    Checker,
    Grid,
    Stripes,
    Frost,
}

impl Default for MaterialPattern {
    fn default() -> Self {
        Self::Solid
    }
}

impl MaterialPattern {
    pub const ALL: [MaterialPattern; 5] = [
        Self::Solid,
        Self::Checker,
        Self::Grid,
        Self::Stripes,
        Self::Frost,
    ];

    pub fn from_str_flex(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "solid" | "none" => Some(Self::Solid),
            "checker" | "checkers" | "tile" => Some(Self::Checker),
            "grid" => Some(Self::Grid),
            "stripes" | "stripe" => Some(Self::Stripes),
            "frost" | "ice" => Some(Self::Frost),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightKind {
    Directional,
    Point,
}

impl Default for LightKind {
    fn default() -> Self {
        Self::Directional
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PhysicsConfig {
    pub enabled: bool,
    pub is_static: bool,
    pub gravity_scale: f32,
    pub mass: f32,
    pub restitution: f32,
    pub friction: f32,
    pub velocity: Vec3,
    pub collider_size: Vec3,
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            is_static: false,
            gravity_scale: 1.0,
            mass: 1.0,
            restitution: 0.1,
            friction: 0.85,
            velocity: Vec3::ZERO,
            collider_size: Vec3::ONE,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneNode {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
    pub kind: NodeKind,
    pub visible: bool,
    pub locked: bool,
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
    pub mesh: MeshShape,
    pub color: Color,
    pub secondary_color: Option<Color>,
    pub pattern: MaterialPattern,
    pub cast_shadow: bool,
    pub emissive: f32,
    pub metallic: f32,
    pub roughness: f32,
    pub wireframe: bool,
    pub unlit: bool,
    pub text: String,
    pub font_size: f32,
    pub corner_radius: f32,
    pub light_kind: LightKind,
    pub light_intensity: f32,
    pub light_range: f32,
    pub fov_deg: f32,
    pub zoom_2d: f32,
    pub particle_rate: f32,
    pub particle_speed: f32,
    pub sfx_preset: String,
    pub script: Option<String>,
    pub tags: Vec<String>,
    pub physics: PhysicsConfig,
    pub meta: BTreeMap<String, String>,
}

impl Default for SceneNode {
    fn default() -> Self {
        Self {
            id: "node".into(),
            name: "Node".into(),
            parent: None,
            kind: NodeKind::Mesh3D,
            visible: true,
            locked: false,
            position: Vec3::ZERO,
            rotation: Vec3::ZERO,
            scale: Vec3::ONE,
            mesh: MeshShape::Box,
            color: Color::ICE,
            secondary_color: None,
            pattern: MaterialPattern::Solid,
            cast_shadow: true,
            emissive: 0.0,
            metallic: 0.15,
            roughness: 0.45,
            wireframe: false,
            unlit: false,
            text: String::new(),
            font_size: 22.0,
            corner_radius: 6.0,
            light_kind: LightKind::Directional,
            light_intensity: 1.25,
            light_range: 18.0,
            fov_deg: 55.0,
            zoom_2d: 1.0,
            particle_rate: 16.0,
            particle_speed: 1.6,
            sfx_preset: "coin".into(),
            script: None,
            tags: Vec::new(),
            physics: PhysicsConfig::default(),
            meta: BTreeMap::new(),
        }
    }
}

impl SceneNode {
    pub fn new(name: impl Into<String>, kind: NodeKind) -> Self {
        let n = name.into();
        let id = slugify(&n);
        let mut node = Self {
            id,
            name: n,
            kind,
            ..Default::default()
        };
        match kind {
            NodeKind::Rect2D => {
                node.scale = Vec3::new(80.0, 48.0, 1.0);
            }
            NodeKind::Circle2D => {
                node.scale = Vec3::new(40.0, 40.0, 1.0);
            }
            NodeKind::Text2D => {
                node.text = "Winter Engine".into();
                node.color = Color::SNOW;
            }
            NodeKind::Camera3D => {
                node.position = Vec3::new(0.0, 5.0, 11.0);
                node.rotation = Vec3::new(-18.0, 0.0, 0.0);
            }
            NodeKind::Light3D => {
                node.position = Vec3::new(6.0, 10.0, 6.0);
                node.rotation = Vec3::new(-45.0, 35.0, 0.0);
                node.color = Color::WHITE;
            }
            NodeKind::Particles => {
                node.color = Color::FROST;
                node.emissive = 0.6;
            }
            _ => {}
        }
        node
    }

    pub fn set_prop(&mut self, prop: &str, value: &Value) -> Result<(), String> {
        match prop {
            "name" => {
                self.name = value.as_str().ok_or("name must be string")?.to_string();
            }
            "parent" => {
                self.parent = value.as_str().map(|s| s.to_string()).filter(|s| !s.is_empty());
            }
            "kind" => {
                let s = value.as_str().ok_or("kind must be string")?;
                self.kind = NodeKind::from_str_flex(s).ok_or_else(|| format!("unknown node kind: {s}"))?;
            }
            "visible" => {
                self.visible = value.as_bool().ok_or("visible must be bool")?;
            }
            "locked" => {
                self.locked = value.as_bool().ok_or("locked must be bool")?;
            }
            "position" | "pos" => {
                self.position = parse_vec3(value).ok_or("invalid Vector3 for position")?;
            }
            "rotation" | "rot" => {
                self.rotation = parse_vec3(value).ok_or("invalid Vector3 for rotation")?;
            }
            "scale" => {
                self.scale = parse_vec3(value).ok_or("invalid Vector3 for scale")?;
            }
            "mesh" | "shape" => {
                let s = value.as_str().ok_or("mesh must be string")?;
                self.mesh = MeshShape::from_str_flex(s).ok_or_else(|| format!("unknown mesh shape: {s}"))?;
            }
            "color" | "albedo" => {
                self.color = parse_color(value).ok_or("invalid color")?;
            }
            "secondary_color" => {
                self.secondary_color = Some(parse_color(value).ok_or("invalid secondary_color")?);
            }
            "pattern" => {
                let s = value.as_str().ok_or("pattern must be string")?;
                self.pattern = MaterialPattern::from_str_flex(s).ok_or_else(|| format!("unknown pattern: {s}"))?;
            }
            "cast_shadow" => {
                self.cast_shadow = value.as_bool().ok_or("cast_shadow must be bool")?;
            }
            "emissive" => {
                self.emissive = value.as_f64().ok_or("emissive must be number")? as f32;
            }
            "metallic" => {
                self.metallic = value.as_f64().ok_or("metallic must be number")? as f32;
            }
            "roughness" => {
                self.roughness = value.as_f64().ok_or("roughness must be number")? as f32;
            }
            "wireframe" => {
                self.wireframe = value.as_bool().ok_or("wireframe must be bool")?;
            }
            "unlit" => {
                self.unlit = value.as_bool().ok_or("unlit must be bool")?;
            }
            "text" => {
                self.text = value.as_str().ok_or("text must be string")?.to_string();
            }
            "font_size" => {
                self.font_size = value.as_f64().ok_or("font_size must be number")? as f32;
            }
            "corner_radius" => {
                self.corner_radius = value.as_f64().ok_or("corner_radius must be number")? as f32;
            }
            "light_kind" => {
                let s = value.as_str().ok_or("light_kind must be string")?;
                self.light_kind = match s.to_ascii_lowercase().as_str() {
                    "point" | "omni" => LightKind::Point,
                    _ => LightKind::Directional,
                };
            }
            "light_intensity" | "intensity" => {
                self.light_intensity = value.as_f64().ok_or("light_intensity must be number")? as f32;
            }
            "light_range" | "range" => {
                self.light_range = value.as_f64().ok_or("light_range must be number")? as f32;
            }
            "fov" | "fov_deg" => {
                self.fov_deg = value.as_f64().ok_or("fov_deg must be number")? as f32;
            }
            "zoom" | "zoom_2d" => {
                self.zoom_2d = value.as_f64().ok_or("zoom_2d must be number")? as f32;
            }
            "particle_rate" => {
                self.particle_rate = value.as_f64().ok_or("particle_rate must be number")? as f32;
            }
            "particle_speed" => {
                self.particle_speed = value.as_f64().ok_or("particle_speed must be number")? as f32;
            }
            "script" => {
                self.script = value.as_str().map(|s| s.to_string()).filter(|s| !s.is_empty());
            }
            "sfx_preset" => {
                self.sfx_preset = value.as_str().ok_or("sfx_preset must be string")?.to_string();
            }
            "physics.enabled" => {
                self.physics.enabled = value.as_bool().ok_or("physics.enabled must be bool")?;
            }
            "physics.is_static" => {
                self.physics.is_static = value.as_bool().ok_or("physics.is_static must be bool")?;
            }
            "physics.gravity_scale" => {
                self.physics.gravity_scale = value.as_f64().ok_or("physics.gravity_scale must be number")? as f32;
            }
            "physics.restitution" => {
                self.physics.restitution = value.as_f64().ok_or("physics.restitution must be number")? as f32;
            }
            "physics.velocity" => {
                self.physics.velocity = parse_vec3(value).ok_or("invalid Vector3 for velocity")?;
            }
            "physics.collider_size" => {
                self.physics.collider_size = parse_vec3(value).ok_or("invalid Vector3 for collider_size")?;
            }
            "tags" => {
                let arr = value.as_array().ok_or("tags must be array of strings")?;
                self.tags = arr.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
            }
            _ => {
                self.meta.insert(prop.to_string(), value.to_string().trim_matches('"').to_string());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldSettings {
    pub sky_top: Color,
    pub sky_bottom: Color,
    pub ambient_color: Color,
    pub ambient_strength: f32,
    pub fog_color: Color,
    pub fog_density: f32,
    pub shadows_enabled: bool,
    pub bloom_enabled: bool,
    pub show_grid: bool,
    pub gravity: f32,
    pub floor_y: Option<f32>,
    pub width: u32,
    pub height: u32,
}

impl Default for WorldSettings {
    fn default() -> Self {
        Self {
            sky_top: Color::rgba(0.03, 0.06, 0.12, 1.0),
            sky_bottom: Color::rgba(0.11, 0.19, 0.31, 1.0),
            ambient_color: Color::rgba(0.62, 0.80, 1.0, 1.0),
            ambient_strength: 0.30,
            fog_color: Color::rgba(0.10, 0.17, 0.28, 1.0),
            fog_density: 0.012,
            shadows_enabled: true,
            bloom_enabled: true,
            show_grid: true,
            gravity: -22.0,
            floor_y: Some(0.0),
            width: 960,
            height: 540,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub name: String,
    pub version: String,
    pub mode: DimensionMode,
    pub world: WorldSettings,
    pub nodes: Vec<SceneNode>,
    #[serde(default)]
    pub scripts: BTreeMap<String, String>,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            name: "winter-game".into(),
            version: "0.2.0".into(),
            mode: DimensionMode::Mode3D,
            world: WorldSettings::default(),
            nodes: Vec::new(),
            scripts: BTreeMap::new(),
        }
    }
}

impl Project {
    pub fn load_from_dir(dir: &Path) -> Result<Self, String> {
        let toml_path = dir.join("winter.toml");
        if !toml_path.exists() {
            return Err(format!("No winter.toml found in {}", dir.display()));
        }
        let raw = std::fs::read_to_string(&toml_path).map_err(|e| format!("{}: {e}", toml_path.display()))?;
        let mut proj: Project = toml::from_str(&raw).map_err(|e| format!("{}: {e}", toml_path.display()))?;

        let scripts_dir = dir.join("scripts");
        if scripts_dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&scripts_dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.extension().and_then(|e| e.to_str()) == Some("ws") {
                        if let Some(stem) = p.file_name().and_then(|n| n.to_str()) {
                            let key = format!("scripts/{stem}");
                            if let Ok(code) = std::fs::read_to_string(&p) {
                                proj.scripts.insert(key, code);
                            }
                        }
                    }
                }
            }
        }
        Ok(proj)
    }

    pub fn save_to_dir(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let scripts_dir = dir.join("scripts");
        if !self.scripts.is_empty() {
            std::fs::create_dir_all(&scripts_dir).map_err(|e| format!("{}: {e}", scripts_dir.display()))?;
            for (path_key, code) in &self.scripts {
                let rel = path_key.trim_start_matches("scripts/");
                let target = scripts_dir.join(rel);
                std::fs::write(&target, code).map_err(|e| format!("{}: {e}", target.display()))?;
            }
        }
        let mut clone = self.clone();
        clone.scripts.clear();
        let toml_str = toml::to_string_pretty(&clone).map_err(|e| e.to_string())?;
        let toml_path = dir.join("winter.toml");
        std::fs::write(&toml_path, toml_str).map_err(|e| format!("{}: {e}", toml_path.display()))?;
        Ok(())
    }

    pub fn find_node(&self, id_or_name: &str) -> Option<&SceneNode> {
        self.nodes
            .iter()
            .find(|n| n.id == id_or_name || n.name.eq_ignore_ascii_case(id_or_name))
    }

    pub fn find_node_mut(&mut self, id_or_name: &str) -> Option<&mut SceneNode> {
        let key = id_or_name.to_string();
        if let Some(idx) = self.nodes.iter().position(|n| n.id == key) {
            return self.nodes.get_mut(idx);
        }
        if let Some(idx) = self.nodes.iter().position(|n| n.name.eq_ignore_ascii_case(&key)) {
            return self.nodes.get_mut(idx);
        }
        None
    }

    /// Compute full hierarchical world transform matrix (including parent chain, cycle-safe).
    pub fn world_matrix(&self, id: &str) -> Mat4 {
        let mut chain = Vec::new();
        let mut visited = HashSet::new();
        let mut cur_id = Some(id.to_string());
        while let Some(cid) = cur_id {
            if !visited.insert(cid.clone()) {
                break;
            }
            if let Some(n) = self.find_node(&cid) {
                chain.push(n);
                cur_id = n.parent.clone();
            } else {
                break;
            }
        }
        let mut mat = Mat4::identity();
        for n in chain.into_iter().rev() {
            mat = mat.mul(&Mat4::trs(n.position, n.rotation, n.scale));
        }
        mat
    }

    /// Compute world-space position (ignoring scale of self, inheriting parent TRS).
    pub fn world_position(&self, id: &str) -> Vec3 {
        let Some(node) = self.find_node(id) else {
            return Vec3::ZERO;
        };
        if let Some(ref pid) = node.parent {
            self.world_matrix(pid).transform_point(node.position)
        } else {
            node.position
        }
    }

    /// Check effective visibility across parent chain.
    pub fn is_effectively_visible(&self, id: &str) -> bool {
        let mut visited = HashSet::new();
        let mut cur = Some(id.to_string());
        while let Some(cid) = cur {
            if !visited.insert(cid.clone()) {
                break;
            }
            let Some(n) = self.find_node(&cid) else {
                return false;
            };
            if !n.visible {
                return false;
            }
            cur = n.parent.clone();
        }
        true
    }

    pub fn unique_id(&self, base: &str) -> String {
        let slug = slugify(base);
        if self.nodes.iter().all(|n| n.id != slug) {
            return slug;
        }
        for i in 2..10000 {
            let candidate = format!("{slug}_{i}");
            if self.nodes.iter().all(|n| n.id != candidate) {
                return candidate;
            }
        }
        format!("{slug}_x")
    }
}

pub fn slugify(s: &str) -> String {
    let mut out = String::new();
    let mut prev_us = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_us = false;
        } else if !prev_us && !out.is_empty() {
            out.push('_');
            prev_us = true;
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "node".into()
    } else {
        out
    }
}
