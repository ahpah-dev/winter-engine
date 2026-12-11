//! Upgraded deterministic 2D & 3D runtime world: grounded character physics, dynamic-dynamic collisions,
//! terrain height collisions, spatial queries, particles, camera shake, multi-scene switching, and WinterScript 2.0 host.
use crate::math::{Color, Vec3};
use crate::scene::{sample_terrain_height, DimensionMode, MeshShape, NodeKind, Project, SceneNode};
use crate::script::{call_fn, compile_script, init_vm, EngineHost, Program, ScriptDiagnostic, Val, VmState};
use crate::sfx;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub struct ConsoleEntry {
    pub level: String,
    pub time: f32,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct ParticleInstance {
    pub pos: Vec3,
    pub vel: Vec3,
    pub color: Color,
    pub size: f32,
    pub age: f32,
    pub lifetime: f32,
    pub is_2d: bool,
}

#[derive(Clone, Debug, Default)]
pub struct InputState {
    pub down: HashSet<String>,
    pub prev_down: HashSet<String>,
}

impl InputState {
    pub fn press(&mut self, key: &str) {
        self.down.insert(normalize_key(key));
    }

    pub fn release(&mut self, key: &str) {
        self.down.remove(&normalize_key(key));
    }

    pub fn is_down(&self, key: &str) -> bool {
        self.down.contains(&normalize_key(key))
    }

    pub fn is_just_pressed(&self, key: &str) -> bool {
        let k = normalize_key(key);
        self.down.contains(&k) && !self.prev_down.contains(&k)
    }

    pub fn end_frame(&mut self) {
        self.prev_down = self.down.clone();
    }
}

pub fn normalize_key(k: &str) -> String {
    match k.trim().to_ascii_lowercase().as_str() {
        " " | "space" | "spacebar" => "space".into(),
        "up" | "arrowup" | "ui_up" => "up".into(),
        "down" | "arrowdown" | "ui_down" => "down".into(),
        "left" | "arrowleft" | "ui_left" => "left".into(),
        "right" | "arrowright" | "ui_right" => "right".into(),
        "enter" | "return" => "enter".into(),
        "esc" | "escape" => "escape".into(),
        "shift" | "lshift" | "rshift" => "shift".into(),
        other => other.to_string(),
    }
}

pub struct WorldRuntime {
    pub project: Project,
    pub time: f32,
    pub frame: u64,
    pub input: InputState,
    pub vars: HashMap<String, Val>,
    pub hud_lines: Vec<String>,
    pub console: Vec<ConsoleEntry>,
    pub errors: Vec<String>,
    pub sfx_events: Vec<String>,
    pub particles: Vec<ParticleInstance>,
    pub grounded: HashSet<String>,
    pub shake_intensity: f32,
    pub shake_time_left: f32,
    pub play_audio: bool,
    pending_scene_switch: Option<String>,
    compiled: HashMap<String, Program>,
    vms: HashMap<String, VmState>,
    rng: u64,
    ready_done: bool,
}

impl WorldRuntime {
    pub fn new(project: Project) -> Self {
        let mut rt = Self {
            project,
            time: 0.0,
            frame: 0,
            input: InputState::default(),
            vars: HashMap::new(),
            hud_lines: Vec::new(),
            console: Vec::new(),
            errors: Vec::new(),
            sfx_events: Vec::new(),
            particles: Vec::new(),
            grounded: HashSet::new(),
            shake_intensity: 0.0,
            shake_time_left: 0.0,
            play_audio: false,
            pending_scene_switch: None,
            compiled: HashMap::new(),
            vms: HashMap::new(),
            rng: 0x517C_C1B7_2722_0A95,
            ready_done: false,
        };
        rt.compile_all_scripts();
        rt
    }

    pub fn compile_all_scripts(&mut self) {
        self.compiled.clear();
        let mut errs = Vec::new();
        for (name, src) in &self.project.scripts {
            match compile_script(src) {
                Ok(prog) => {
                    self.compiled.insert(name.clone(), prog);
                }
                Err(d) => {
                    errs.push(format!("{name}:{}:{}: {}", d.line, d.col, d.message));
                }
            }
        }
        for msg in errs {
            self.errors.push(msg.clone());
            self.log("error", msg);
        }
    }

    pub fn validate_scripts(project: &Project) -> Vec<(String, ScriptDiagnostic)> {
        let mut diags = Vec::new();
        for (name, src) in &project.scripts {
            if let Err(d) = compile_script(src) {
                diags.push((name.clone(), d));
            }
        }
        diags
    }

    pub fn log(&mut self, level: &str, msg: impl Into<String>) {
        let message = msg.into();
        if self.console.len() > 250 {
            self.console.remove(0);
        }
        self.console.push(ConsoleEntry {
            level: level.to_string(),
            time: self.time,
            message,
        });
    }

    pub fn ensure_ready(&mut self) {
        if self.ready_done {
            return;
        }
        self.ready_done = true;
        let targets: Vec<(String, String, std::collections::BTreeMap<String, f64>)> = self
            .project
            .nodes
            .iter()
            .filter_map(|n| n.script.as_ref().map(|s| (n.id.clone(), s.clone(), n.script_vars.clone())))
            .collect();
        for (node_id, script_key, overrides) in targets {
            let Some(prog) = self.compiled.get(&script_key).cloned() else {
                continue;
            };
            let mut vm = self.vms.remove(&node_id).unwrap_or_else(VmState::new);
            let mut host = RuntimeHost { rt: self, self_id: node_id.clone() };
            if let Err(e) = init_vm(&prog, &mut vm, &overrides, &mut host) {
                host.rt.record_err(&node_id, &e);
            }
            if let Err(e) = call_fn(&prog, "on_ready", Vec::new(), &mut vm, &mut host) {
                host.rt.record_err(&node_id, &e);
            }
            self.vms.insert(node_id, vm);
        }
    }

    fn record_err(&mut self, node_id: &str, err: &str) {
        let msg = format!("[{node_id}] {err}");
        self.errors.push(msg.clone());
        self.log("error", msg);
    }

    pub fn emit_burst(&mut self, pos: Vec3, color: Color, count: usize, speed: f32, is_2d: bool) {
        let cap = 420usize;
        for _ in 0..count.min(48) {
            if self.particles.len() >= cap {
                self.particles.remove(0);
            }
            let a = (self.next_rand() as f32) * std::f32::consts::TAU;
            let b = (self.next_rand() as f32) * 2.0 - 1.0;
            let spd = speed * (0.4 + 0.8 * self.next_rand() as f32);
            let vel = if is_2d {
                Vec3::new(a.cos() * spd * 45.0, a.sin() * spd * 45.0, 0.0)
            } else {
                Vec3::new(a.cos() * spd, b.abs() * spd * 1.4 + 0.5, a.sin() * spd)
            };
            let life = 0.45 + 0.45 * self.next_rand() as f32;
            self.particles.push(ParticleInstance {
                pos,
                vel,
                color,
                size: if is_2d { 5.5 } else { 0.18 },
                age: 0.0,
                lifetime: life,
                is_2d,
            });
        }
    }

    pub fn camera_shake_offset(&self) -> Vec3 {
        if self.shake_time_left <= 0.0 || self.shake_intensity <= 0.001 {
            return Vec3::ZERO;
        }
        let s = self.shake_intensity * (self.shake_time_left.min(0.4) / 0.4);
        Vec3::new(
            (self.time * 57.0).sin() * s,
            (self.time * 73.0).cos() * s,
            (self.time * 41.0).sin() * s * 0.5,
        )
    }

    pub fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0.001, 0.05);
        self.ensure_ready();
        self.hud_lines.clear();

        if self.shake_time_left > 0.0 {
            self.shake_time_left = (self.shake_time_left - dt).max(0.0);
        }

        // 1. Run on_update(dt) on scripted nodes
        let targets: Vec<(String, String)> = self
            .project
            .nodes
            .iter()
            .filter_map(|n| n.script.as_ref().map(|s| (n.id.clone(), s.clone())))
            .collect();
        for (node_id, script_key) in targets {
            let Some(prog) = self.compiled.get(&script_key).cloned() else {
                continue;
            };
            let mut vm = self.vms.remove(&node_id).unwrap_or_else(VmState::new);
            let mut host = RuntimeHost { rt: self, self_id: node_id.clone() };
            if let Err(e) = call_fn(&prog, "on_update", vec![Val::Num(dt as f64)], &mut vm, &mut host) {
                host.rt.record_err(&node_id, &e);
            }
            self.vms.insert(node_id, vm);
        }

        // Apply deferred scene switch requested by script
        if let Some(next_scene) = self.pending_scene_switch.take() {
            if let Err(e) = self.project.switch_scene(&next_scene) {
                self.log("error", format!("load_scene failed: {e}"));
            } else {
                self.vms.clear();
                self.particles.clear();
                self.grounded.clear();
                self.ready_done = false;
                self.ensure_ready();
                self.log("info", format!("Switched to scene `{next_scene}`"));
            }
        }

        // 2. Step continuous particle emitters & existing particles
        let emitters: Vec<(Vec3, Color, f32, f32, bool)> = self
            .project
            .nodes
            .iter()
            .filter(|n| n.visible && n.kind == NodeKind::Particles)
            .map(|n| {
                let wp = self.project.world_position(&n.id);
                (wp, n.color, n.particle_rate, n.particle_speed, self.project.mode == DimensionMode::Mode2D)
            })
            .collect();
        for (pos, col, rate, spd, is_2d) in emitters {
            let spawn_p = (rate * dt).clamp(0.0, 2.0);
            if self.next_rand() < spawn_p as f64 {
                self.emit_burst(pos, col, 1, spd, is_2d);
            }
        }

        let g = self.project.world.gravity;
        for p in &mut self.particles {
            p.age += dt;
            if !p.is_2d {
                p.vel.y += g * 0.25 * dt;
            }
            p.pos = p.pos.add(p.vel.scale(dt));
        }
        self.particles.retain(|p| p.age < p.lifetime);

        // 3. Collect terrain nodes for ground height queries
        let terrains: Vec<(Vec3, Vec3, u64, f32)> = self
            .project
            .nodes
            .iter()
            .filter(|n| n.visible && n.kind == NodeKind::Mesh3D && n.mesh == MeshShape::Terrain)
            .map(|n| (n.position, n.scale, n.terrain_seed, n.terrain_height))
            .collect();

        // 4. Integrate physics & floor/terrain ground tracking
        self.grounded.clear();
        let gravity = self.project.world.gravity;
        let floor_y = self.project.world.floor_y;
        let is_2d = self.project.mode == DimensionMode::Mode2D;
        for node in &mut self.project.nodes {
            if !node.physics.enabled || node.physics.is_static {
                continue;
            }
            if is_2d || node.kind.is_2d() {
                node.physics.velocity.y += -gravity * node.physics.gravity_scale * dt;
                node.position.x += node.physics.velocity.x * dt;
                node.position.y += node.physics.velocity.y * dt;
            } else {
                node.physics.velocity.y += gravity * node.physics.gravity_scale * dt;
                node.position.x += node.physics.velocity.x * dt;
                node.position.y += node.physics.velocity.y * dt;
                node.position.z += node.physics.velocity.z * dt;

                let half_h = (node.scale.y.abs() * node.physics.collider_size.y) * 0.5;
                let mut ground_y = floor_y.unwrap_or(f32::NEG_INFINITY);
                for &(tpos, tscale, seed, amp) in &terrains {
                    let hx = tscale.x.abs() * 0.5;
                    let hz = tscale.z.abs() * 0.5;
                    if (node.position.x - tpos.x).abs() <= hx && (node.position.z - tpos.z).abs() <= hz {
                        let ty = tpos.y + sample_terrain_height(node.position.x - tpos.x, node.position.z - tpos.z, seed, amp);
                        ground_y = ground_y.max(ty);
                    }
                }
                if ground_y.is_finite() && node.position.y - half_h <= ground_y + 0.02 {
                    node.position.y = ground_y + half_h;
                    if node.physics.velocity.y <= 0.0 {
                        self.grounded.insert(node.id.clone());
                        node.physics.velocity.y = -node.physics.velocity.y * node.physics.restitution;
                        if node.physics.velocity.y.abs() < 0.35 {
                            node.physics.velocity.y = 0.0;
                        }
                    }
                    node.physics.velocity.x *= node.physics.friction;
                    node.physics.velocity.z *= node.physics.friction;
                }
            }
        }

        // 5. Resolve static-dynamic AND dynamic-dynamic AABB overlaps & fire on_collide
        let pairs = self.detect_collisions();
        for (a_id, b_id) in pairs {
            self.resolve_pair(&a_id, &b_id);
            self.fire_collide(&a_id, &b_id);
            self.fire_collide(&b_id, &a_id);
        }

        self.time += dt;
        self.frame += 1;
        self.input.end_frame();
    }

    fn node_bounds(proj: &Project, n: &SceneNode, is_2d: bool) -> (Vec3, Vec3) {
        let wp = proj.world_position(&n.id);
        if is_2d || n.kind.is_2d() {
            let hx = (n.scale.x.abs() * 0.5).max(4.0);
            let hy = (n.scale.y.abs() * 0.5).max(4.0);
            (Vec3::new(wp.x, wp.y, 0.0), Vec3::new(hx, hy, 10.0))
        } else {
            let half = Vec3::new(
                (n.scale.x.abs() * n.physics.collider_size.x * 0.5).max(0.1),
                (n.scale.y.abs() * n.physics.collider_size.y * 0.5).max(0.1),
                (n.scale.z.abs() * n.physics.collider_size.z * 0.5).max(0.1),
            );
            (wp, half)
        }
    }

    fn detect_collisions(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let is_2d = self.project.mode == DimensionMode::Mode2D;
        let nodes = &self.project.nodes;
        for i in 0..nodes.len() {
            let a = &nodes[i];
            if !a.visible || !a.physics.enabled || a.mesh == MeshShape::Terrain {
                continue;
            }
            let (ca, ha) = Self::node_bounds(&self.project, a, is_2d);
            for b in nodes.iter().skip(i + 1) {
                if !b.visible || !b.physics.enabled || b.mesh == MeshShape::Terrain {
                    continue;
                }
                if a.physics.is_static && b.physics.is_static {
                    continue;
                }
                let (cb, hb) = Self::node_bounds(&self.project, b, is_2d);
                if (ca.x - cb.x).abs() < (ha.x + hb.x)
                    && (ca.y - cb.y).abs() < (ha.y + hb.y)
                    && (ca.z - cb.z).abs() < (ha.z + hb.z)
                {
                    out.push((a.id.clone(), b.id.clone()));
                }
            }
        }
        out
    }

    fn resolve_pair(&mut self, a_id: &str, b_id: &str) {
        let is_2d = self.project.mode == DimensionMode::Mode2D;
        let Some(ia) = self.project.nodes.iter().position(|n| n.id == a_id) else { return };
        let Some(ib) = self.project.nodes.iter().position(|n| n.id == b_id) else { return };
        let a_static = self.project.nodes[ia].physics.is_static;
        let b_static = self.project.nodes[ib].physics.is_static;
        if self.project.nodes[ia].tags.iter().any(|t| t == "trigger" || t == "collectible")
            || self.project.nodes[ib].tags.iter().any(|t| t == "trigger" || t == "collectible")
        {
            return;
        }
        let (ca, ha) = Self::node_bounds(&self.project, &self.project.nodes[ia], is_2d);
        let (cb, hb) = Self::node_bounds(&self.project, &self.project.nodes[ib], is_2d);
        let ox = (ha.x + hb.x) - (ca.x - cb.x).abs();
        let oy = (ha.y + hb.y) - (ca.y - cb.y).abs();
        let oz = if is_2d { f32::MAX } else { (ha.z + hb.z) - (ca.z - cb.z).abs() };
        if ox <= 0.0 || oy <= 0.0 || oz <= 0.0 {
            return;
        }

        let mut push = Vec3::ZERO;
        if oy <= ox && oy <= oz {
            push.y = if ca.y >= cb.y { oy } else { -oy };
        } else if ox <= oz {
            push.x = if ca.x >= cb.x { ox } else { -ox };
        } else {
            push.z = if ca.z >= cb.z { oz } else { -oz };
        }

        if !a_static && b_static {
            self.project.nodes[ia].position = self.project.nodes[ia].position.add(push);
            if push.y > 0.0 && self.project.nodes[ia].physics.velocity.y <= 0.0 {
                self.project.nodes[ia].physics.velocity.y = 0.0;
                self.grounded.insert(a_id.to_string());
            }
        } else if a_static && !b_static {
            self.project.nodes[ib].position = self.project.nodes[ib].position.sub(push);
            if push.y < 0.0 && self.project.nodes[ib].physics.velocity.y <= 0.0 {
                self.project.nodes[ib].physics.velocity.y = 0.0;
                self.grounded.insert(b_id.to_string());
            }
        } else if !a_static && !b_static {
            // Dynamic vs Dynamic mass-weighted impulse separation
            let ma = self.project.nodes[ia].physics.mass.max(0.1);
            let mb = self.project.nodes[ib].physics.mass.max(0.1);
            let total = ma + mb;
            self.project.nodes[ia].position = self.project.nodes[ia].position.add(push.scale(mb / total));
            self.project.nodes[ib].position = self.project.nodes[ib].position.sub(push.scale(ma / total));
            let n = push.normalized();
            let rv = self.project.nodes[ia].physics.velocity.sub(self.project.nodes[ib].physics.velocity);
            let vn = rv.dot(n);
            if vn < 0.0 {
                let e = self.project.nodes[ia].physics.restitution.max(self.project.nodes[ib].physics.restitution);
                let j = -(1.0 + e) * vn / (1.0 / ma + 1.0 / mb);
                self.project.nodes[ia].physics.velocity = self.project.nodes[ia].physics.velocity.add(n.scale(j / ma));
                self.project.nodes[ib].physics.velocity = self.project.nodes[ib].physics.velocity.sub(n.scale(j / mb));
            }
        }
    }

    fn fire_collide(&mut self, node_id: &str, other_id: &str) {
        let Some(script_key) = self
            .project
            .find_node(node_id)
            .and_then(|n| n.script.clone())
        else {
            return;
        };
        let Some(prog) = self.compiled.get(&script_key).cloned() else {
            return;
        };
        let mut vm = self.vms.remove(node_id).unwrap_or_else(VmState::new);
        let mut host = RuntimeHost { rt: self, self_id: node_id.to_string() };
        if let Err(e) = call_fn(&prog, "on_collide", vec![Val::Str(other_id.to_string())], &mut vm, &mut host) {
            host.rt.record_err(node_id, &e);
        }
        self.vms.insert(node_id.to_string(), vm);
    }

    pub fn raycast(&self, origin: Vec3, dir: Vec3, max_dist: f32, ignore_id: Option<&str>) -> Option<String> {
        let d = dir.normalized();
        if d.len() < 1e-5 {
            return None;
        }
        let is_2d = self.project.mode == DimensionMode::Mode2D;
        let mut best_t = max_dist;
        let mut hit_id = None;
        for n in &self.project.nodes {
            if !n.visible || Some(n.id.as_str()) == ignore_id || !matches!(n.kind, NodeKind::Mesh3D | NodeKind::Rect2D | NodeKind::Circle2D) {
                continue;
            }
            let (center, half) = Self::node_bounds(&self.project, n, is_2d);
            let bmin = center.sub(half);
            let bmax = center.add(half);
            if let Some(t) = ray_aabb(origin, d, bmin, bmax) {
                if t >= 0.0 && t < best_t {
                    best_t = t;
                    hit_id = Some(n.id.clone());
                }
            }
        }
        hit_id
    }

    fn next_rand(&mut self) -> f64 {
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.rng >> 11) as f64) / ((1u64 << 53) as f64)
    }
}

pub fn ray_aabb(orig: Vec3, dir: Vec3, bmin: Vec3, bmax: Vec3) -> Option<f32> {
    let mut tmin = 0.0_f32;
    let mut tmax = f32::INFINITY;
    for axis in 0..3 {
        let (o, d, lo, hi) = match axis {
            0 => (orig.x, dir.x, bmin.x, bmax.x),
            1 => (orig.y, dir.y, bmin.y, bmax.y),
            _ => (orig.z, dir.z, bmin.z, bmax.z),
        };
        if d.abs() < 1e-6 {
            if o < lo || o > hi {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (lo - o) * inv;
            let mut t2 = (hi - o) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

struct RuntimeHost<'a> {
    rt: &'a mut WorldRuntime,
    self_id: String,
}

impl<'a> EngineHost for RuntimeHost<'a> {
    fn self_id(&self) -> &str {
        &self.self_id
    }

    fn call_builtin(&mut self, name: &str, args: Vec<Val>) -> Result<Val, String> {
        let self_id = self.self_id.clone();
        match name {
            "vec2" => Ok(Val::Vec3(Vec3::new(
                args.first().map(|v| v.as_num() as f32).unwrap_or(0.0),
                args.get(1).map(|v| v.as_num() as f32).unwrap_or(0.0),
                0.0,
            ))),
            "vec3" => Ok(Val::Vec3(Vec3::new(
                args.first().map(|v| v.as_num() as f32).unwrap_or(0.0),
                args.get(1).map(|v| v.as_num() as f32).unwrap_or(0.0),
                args.get(2).map(|v| v.as_num() as f32).unwrap_or(0.0),
            ))),
            "color" => Ok(Val::Color(Color::rgba(
                args.first().map(|v| v.as_num() as f32).unwrap_or(1.0),
                args.get(1).map(|v| v.as_num() as f32).unwrap_or(1.0),
                args.get(2).map(|v| v.as_num() as f32).unwrap_or(1.0),
                args.get(3).map(|v| v.as_num() as f32).unwrap_or(1.0),
            ))),
            "sin" => Ok(Val::Num(args.first().map(|v| v.as_num()).unwrap_or(0.0).sin())),
            "cos" => Ok(Val::Num(args.first().map(|v| v.as_num()).unwrap_or(0.0).cos())),
            "tan" => Ok(Val::Num(args.first().map(|v| v.as_num()).unwrap_or(0.0).tan())),
            "atan2" => Ok(Val::Num(
                args.first().map(|v| v.as_num()).unwrap_or(0.0).atan2(args.get(1).map(|v| v.as_num()).unwrap_or(1.0)),
            )),
            "pow" => Ok(Val::Num(
                args.first().map(|v| v.as_num()).unwrap_or(0.0).powf(args.get(1).map(|v| v.as_num()).unwrap_or(1.0)),
            )),
            "abs" => Ok(Val::Num(args.first().map(|v| v.as_num()).unwrap_or(0.0).abs())),
            "sign" => {
                let x = args.first().map(|v| v.as_num()).unwrap_or(0.0);
                Ok(Val::Num(if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 }))
            }
            "sqrt" => Ok(Val::Num(args.first().map(|v| v.as_num()).unwrap_or(0.0).max(0.0).sqrt())),
            "floor" => Ok(Val::Num(args.first().map(|v| v.as_num()).unwrap_or(0.0).floor())),
            "ceil" => Ok(Val::Num(args.first().map(|v| v.as_num()).unwrap_or(0.0).ceil())),
            "round" => Ok(Val::Num(args.first().map(|v| v.as_num()).unwrap_or(0.0).round())),
            "min" => Ok(Val::Num(
                args.first().map(|v| v.as_num()).unwrap_or(0.0).min(args.get(1).map(|v| v.as_num()).unwrap_or(0.0)),
            )),
            "max" => Ok(Val::Num(
                args.first().map(|v| v.as_num()).unwrap_or(0.0).max(args.get(1).map(|v| v.as_num()).unwrap_or(0.0)),
            )),
            "clamp" => {
                let x = args.first().map(|v| v.as_num()).unwrap_or(0.0);
                let lo = args.get(1).map(|v| v.as_num()).unwrap_or(0.0);
                let hi = args.get(2).map(|v| v.as_num()).unwrap_or(1.0);
                Ok(Val::Num(x.clamp(lo, hi)))
            }
            "lerp" => {
                let a = args.first().map(|v| v.as_num()).unwrap_or(0.0);
                let b = args.get(1).map(|v| v.as_num()).unwrap_or(0.0);
                let t = args.get(2).map(|v| v.as_num()).unwrap_or(0.0);
                Ok(Val::Num(a + (b - a) * t))
            }
            "vec3_lerp" => {
                let a = args.first().map(Val::as_vec3).unwrap_or(Vec3::ZERO);
                let b = args.get(1).map(Val::as_vec3).unwrap_or(Vec3::ZERO);
                let t = args.get(2).map(|v| v.as_num() as f32).unwrap_or(0.0);
                Ok(Val::Vec3(a.lerp(b, t)))
            }
            "smoothstep" => {
                let a = args.first().map(|v| v.as_num()).unwrap_or(0.0);
                let b = args.get(1).map(|v| v.as_num()).unwrap_or(1.0);
                let x = args.get(2).map(|v| v.as_num()).unwrap_or(0.0);
                let t = ((x - a) / (b - a).max(1e-6)).clamp(0.0, 1.0);
                Ok(Val::Num(t * t * (3.0 - 2.0 * t)))
            }
            "move_toward" => {
                let cur = args.first().map(|v| v.as_num()).unwrap_or(0.0);
                let target = args.get(1).map(|v| v.as_num()).unwrap_or(0.0);
                let delta = args.get(2).map(|v| v.as_num()).unwrap_or(0.0).abs();
                let diff = target - cur;
                Ok(Val::Num(if diff.abs() <= delta { target } else { cur + diff.signum() * delta }))
            }
            "dist" => {
                let a = args.first().map(Val::as_vec3).unwrap_or(Vec3::ZERO);
                let b = args.get(1).map(Val::as_vec3).unwrap_or(Vec3::ZERO);
                Ok(Val::Num(a.dist(b) as f64))
            }
            "rand" => Ok(Val::Num(self.rt.next_rand())),
            "rand_range" => {
                let lo = args.first().map(|v| v.as_num()).unwrap_or(0.0);
                let hi = args.get(1).map(|v| v.as_num()).unwrap_or(1.0);
                Ok(Val::Num(lo + (hi - lo) * self.rt.next_rand()))
            }
            "str" => Ok(Val::Str(args.first().map(Val::display_str).unwrap_or_default())),
            "len" => Ok(Val::Num(match args.first() {
                Some(Val::List(l)) => l.len() as f64,
                Some(Val::Map(m)) => m.len() as f64,
                Some(Val::Str(s)) => s.len() as f64,
                _ => 0.0,
            })),
            "time" => Ok(Val::Num(self.rt.time as f64)),
            "self_id" => Ok(Val::Str(self_id)),
            "is_on_floor" => {
                let id = args.first().map(Val::display_str).unwrap_or(self_id);
                Ok(Val::Bool(self.rt.grounded.contains(&id)))
            }
            "self_pos" => {
                let p = self.rt.project.find_node(&self_id).map(|n| n.position).unwrap_or(Vec3::ZERO);
                Ok(Val::Vec3(p))
            }
            "set_self_pos" => {
                let v = args.first().map(Val::as_vec3).unwrap_or(Vec3::ZERO);
                if let Some(n) = self.rt.project.find_node_mut(&self_id) {
                    n.position = v;
                }
                Ok(Val::Nil)
            }
            "get_pos" => {
                let id = args.first().map(Val::display_str).unwrap_or_default();
                let p = self.rt.project.find_node(&id).map(|n| n.position).unwrap_or(Vec3::ZERO);
                Ok(Val::Vec3(p))
            }
            "set_pos" => {
                let id = args.first().map(Val::display_str).unwrap_or_default();
                let v = args.get(1).map(Val::as_vec3).unwrap_or(Vec3::ZERO);
                if let Some(n) = self.rt.project.find_node_mut(&id) {
                    n.position = v;
                }
                Ok(Val::Nil)
            }
            "get_rot" => {
                let id = args.first().map(Val::display_str).unwrap_or_default();
                let p = self.rt.project.find_node(&id).map(|n| n.rotation).unwrap_or(Vec3::ZERO);
                Ok(Val::Vec3(p))
            }
            "set_rot" => {
                let id = args.first().map(Val::display_str).unwrap_or_default();
                let v = args.get(1).map(Val::as_vec3).unwrap_or(Vec3::ZERO);
                if let Some(n) = self.rt.project.find_node_mut(&id) {
                    n.rotation = v;
                }
                Ok(Val::Nil)
            }
            "get_scale" => {
                let id = args.first().map(Val::display_str).unwrap_or_default();
                let p = self.rt.project.find_node(&id).map(|n| n.scale).unwrap_or(Vec3::ONE);
                Ok(Val::Vec3(p))
            }
            "set_scale" => {
                let id = args.first().map(Val::display_str).unwrap_or_default();
                let v = args.get(1).map(Val::as_vec3).unwrap_or(Vec3::ONE);
                if let Some(n) = self.rt.project.find_node_mut(&id) {
                    n.scale = v;
                }
                Ok(Val::Nil)
            }
            "get_vel" => {
                let id = args.first().map(Val::display_str).unwrap_or(self_id);
                let v = self.rt.project.find_node(&id).map(|n| n.physics.velocity).unwrap_or(Vec3::ZERO);
                Ok(Val::Vec3(v))
            }
            "set_vel" => {
                let (id, v) = if args.len() == 1 {
                    (self_id, args[0].as_vec3())
                } else {
                    (args[0].display_str(), args[1].as_vec3())
                };
                if let Some(n) = self.rt.project.find_node_mut(&id) {
                    n.physics.velocity = v;
                }
                Ok(Val::Nil)
            }
            "move_and_slide" => {
                let (id, vel, dt) = if args.len() >= 3 {
                    (args[0].display_str(), args[1].as_vec3(), args[2].as_num() as f32)
                } else {
                    (
                        self_id,
                        args.first().map(Val::as_vec3).unwrap_or(Vec3::ZERO),
                        args.get(1).map(|v| v.as_num() as f32).unwrap_or(1.0 / 60.0),
                    )
                };
                if let Some(n) = self.rt.project.find_node_mut(&id) {
                    n.position = n.position.add(vel.scale(dt));
                }
                Ok(Val::Nil)
            }
            "cam_follow" => {
                let cam_id = args.first().map(Val::display_str).unwrap_or_else(|| "main_camera".into());
                let target_id = args.get(1).map(Val::display_str).unwrap_or_else(|| "player".into());
                let offset = args.get(2).map(Val::as_vec3).unwrap_or(Vec3::new(0.0, 4.5, 9.5));
                let smooth = args.get(3).map(|v| v.as_num() as f32).unwrap_or(0.18).clamp(0.02, 1.0);
                let target_p = self.rt.project.world_position(&target_id).add(offset);
                let shake = self.rt.camera_shake_offset();
                if let Some(cam) = self.rt.project.find_node_mut(&cam_id) {
                    cam.position = cam.position.lerp(target_p.add(shake), smooth);
                }
                Ok(Val::Nil)
            }
            "look_at" => {
                let id = args.first().map(Val::display_str).unwrap_or(self_id);
                let target = args.get(1).map(Val::as_vec3).unwrap_or(Vec3::ZERO);
                let pos = self.rt.project.world_position(&id);
                let dir = target.sub(pos);
                let yaw = dir.x.atan2(-dir.z).to_degrees();
                let horiz = (dir.x * dir.x + dir.z * dir.z).sqrt().max(1e-5);
                let pitch = dir.y.atan2(horiz).to_degrees();
                if let Some(n) = self.rt.project.find_node_mut(&id) {
                    n.rotation.y = yaw;
                    n.rotation.x = pitch;
                }
                Ok(Val::Nil)
            }
            "shake" => {
                self.rt.shake_intensity = args.first().map(|v| v.as_num() as f32).unwrap_or(0.35);
                self.rt.shake_time_left = args.get(1).map(|v| v.as_num() as f32).unwrap_or(0.25);
                Ok(Val::Nil)
            }
            "emit_particles" => {
                let pos = args.first().map(Val::as_vec3).unwrap_or(Vec3::ZERO);
                let col = match args.get(1) {
                    Some(Val::Color(c)) => *c,
                    _ => Color::FROST,
                };
                let count = args.get(2).map(|v| v.as_num() as usize).unwrap_or(14);
                let speed = args.get(3).map(|v| v.as_num() as f32).unwrap_or(3.2);
                let is_2d = self.rt.project.mode == DimensionMode::Mode2D;
                self.rt.emit_burst(pos, col, count, speed, is_2d);
                Ok(Val::Nil)
            }
            "raycast" => {
                let orig = args.first().map(Val::as_vec3).unwrap_or(Vec3::ZERO);
                let dir = args.get(1).map(Val::as_vec3).unwrap_or(Vec3::new(0.0, 0.0, -1.0));
                let max_d = args.get(2).map(|v| v.as_num() as f32).unwrap_or(40.0);
                match self.rt.raycast(orig, dir, max_d, Some(&self_id)) {
                    Some(hit) => Ok(Val::Str(hit)),
                    None => Ok(Val::Nil),
                }
            }
            "find_by_tag" => {
                let tag = args.first().map(Val::display_str).unwrap_or_default();
                let list = self
                    .rt
                    .project
                    .nodes
                    .iter()
                    .filter(|n| n.visible && n.tags.iter().any(|t| t == &tag))
                    .map(|n| Val::Str(n.id.clone()))
                    .collect();
                Ok(Val::List(list))
            }
            "nearest_with_tag" => {
                let pos = args.first().map(Val::as_vec3).unwrap_or(Vec3::ZERO);
                let tag = args.get(1).map(Val::display_str).unwrap_or_default();
                let best = self
                    .rt
                    .project
                    .nodes
                    .iter()
                    .filter(|n| n.visible && n.tags.iter().any(|t| t == &tag))
                    .min_by(|a, b| {
                        let da = self.rt.project.world_position(&a.id).dist(pos);
                        let db = self.rt.project.world_position(&b.id).dist(pos);
                        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .map(|n| Val::Str(n.id.clone()))
                    .unwrap_or(Val::Nil);
                Ok(best)
            }
            "overlap_sphere" => {
                let pos = args.first().map(Val::as_vec3).unwrap_or(Vec3::ZERO);
                let rad = args.get(1).map(|v| v.as_num() as f32).unwrap_or(2.0);
                let tag = args.get(2).map(Val::display_str).unwrap_or_default();
                let list = self
                    .rt
                    .project
                    .nodes
                    .iter()
                    .filter(|n| {
                        n.visible
                            && (tag.is_empty() || n.tags.iter().any(|t| t == &tag))
                            && self.rt.project.world_position(&n.id).dist(pos) <= rad
                    })
                    .map(|n| Val::Str(n.id.clone()))
                    .collect();
                Ok(Val::List(list))
            }
            "load_scene" => {
                let name = args.first().map(Val::display_str).unwrap_or_else(|| "main".into());
                self.rt.pending_scene_switch = Some(name);
                Ok(Val::Nil)
            }
            "set_color" => {
                let id = args.first().map(Val::display_str).unwrap_or_default();
                if let Some(Val::Color(c)) = args.get(1) {
                    if let Some(n) = self.rt.project.find_node_mut(&id) {
                        n.color = *c;
                    }
                }
                Ok(Val::Nil)
            }
            "set_emissive" => {
                let id = args.first().map(Val::display_str).unwrap_or_default();
                let em = args.get(1).map(|v| v.as_num() as f32).unwrap_or(0.0);
                if let Some(n) = self.rt.project.find_node_mut(&id) {
                    n.emissive = em;
                }
                Ok(Val::Nil)
            }
            "set_text" => {
                let id = args.first().map(Val::display_str).unwrap_or_default();
                let txt = args.get(1).map(Val::display_str).unwrap_or_default();
                if let Some(n) = self.rt.project.find_node_mut(&id) {
                    n.text = txt;
                }
                Ok(Val::Nil)
            }
            "set_visible" => {
                let id = args.first().map(Val::display_str).unwrap_or_default();
                let vis = args.get(1).map(Val::as_bool).unwrap_or(true);
                if let Some(n) = self.rt.project.find_node_mut(&id) {
                    n.visible = vis;
                }
                Ok(Val::Nil)
            }
            "exists" => {
                let id = args.first().map(Val::display_str).unwrap_or_default();
                Ok(Val::Bool(self.rt.project.find_node(&id).is_some()))
            }
            "has_tag" => {
                let id = args.first().map(Val::display_str).unwrap_or_default();
                let tag = args.get(1).map(Val::display_str).unwrap_or_default();
                let has = self
                    .rt
                    .project
                    .find_node(&id)
                    .map(|n| n.tags.iter().any(|t| t == &tag))
                    .unwrap_or(false);
                Ok(Val::Bool(has))
            }
            "spawn" | "spawn_ex" => {
                let kind_s = args.first().map(Val::display_str).unwrap_or_else(|| "Mesh3D".into());
                let raw_name = args.get(1).map(Val::display_str).unwrap_or_else(|| "spawned".into());
                let pos = args.get(2).map(Val::as_vec3).unwrap_or(Vec3::ZERO);
                let kind = NodeKind::from_str_flex(&kind_s).unwrap_or(NodeKind::Mesh3D);
                let id = self.rt.project.unique_id(&raw_name);
                let mut node = SceneNode::new(&raw_name, kind);
                node.id = id.clone();
                node.position = pos;
                if let Some(Val::Color(c)) = args.get(3) {
                    node.color = *c;
                }
                if let Some(s) = args.get(4) {
                    node.scale = s.as_vec3();
                } else if kind == NodeKind::Mesh3D {
                    node.mesh = MeshShape::Sphere;
                    node.scale = Vec3::new(0.45, 0.45, 0.45);
                    node.physics.enabled = true;
                    node.physics.gravity_scale = 0.25;
                }
                self.rt.project.nodes.push(node);
                Ok(Val::Str(id))
            }
            "destroy" => {
                let id = args.first().map(Val::display_str).unwrap_or_default();
                self.rt.project.nodes.retain(|n| n.id != id && !n.name.eq_ignore_ascii_case(&id));
                Ok(Val::Nil)
            }
            "is_key_down" => {
                let k = args.first().map(Val::display_str).unwrap_or_default();
                Ok(Val::Bool(self.rt.input.is_down(&k)))
            }
            "is_key_just_pressed" => {
                let k = args.first().map(Val::display_str).unwrap_or_default();
                Ok(Val::Bool(self.rt.input.is_just_pressed(&k)))
            }
            "axis" => {
                let neg = args.first().map(Val::display_str).unwrap_or_default();
                let pos = args.get(1).map(Val::display_str).unwrap_or_default();
                let v = (if self.rt.input.is_down(&pos) { 1.0 } else { 0.0 })
                    - (if self.rt.input.is_down(&neg) { 1.0 } else { 0.0 });
                Ok(Val::Num(v))
            }
            "get_var" => {
                let k = args.first().map(Val::display_str).unwrap_or_default();
                Ok(self.rt.vars.get(&k).cloned().unwrap_or(Val::Nil))
            }
            "set_var" => {
                let k = args.first().map(Val::display_str).unwrap_or_default();
                let v = args.get(1).cloned().unwrap_or(Val::Nil);
                self.rt.vars.insert(k, v);
                Ok(Val::Nil)
            }
            "hud" => {
                let line = args.first().map(Val::display_str).unwrap_or_default();
                self.rt.hud_lines.push(line);
                Ok(Val::Nil)
            }
            "log" | "print" => {
                let msg = args.iter().map(Val::display_str).collect::<Vec<_>>().join(" ");
                self.rt.log("info", msg);
                Ok(Val::Nil)
            }
            "play_sfx" => {
                let preset = args.first().map(Val::display_str).unwrap_or_else(|| "coin".into());
                self.rt.sfx_events.push(preset.clone());
                if self.rt.play_audio {
                    sfx::play_async(&preset);
                }
                Ok(Val::Nil)
            }
            _ => Err(format!("unknown WinterScript function `{name}`")),
        }
    }
}
