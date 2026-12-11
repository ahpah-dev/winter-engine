//! Deterministic 2D & 3D runtime world: physics, collisions, input, and WinterScript host.
use crate::math::{Color, Vec3};
use crate::scene::{DimensionMode, NodeKind, Project, SceneNode};
use crate::script::{call_fn, compile_script, init_vm, EngineHost, Program, ScriptDiagnostic, Val, VmState};
use crate::sfx;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub struct ConsoleEntry {
    pub level: String,
    pub time: f32,
    pub message: String,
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
    pub play_audio: bool,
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
            play_audio: false,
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
            if let Err(e) = init_vm(&prog, &mut vm, &mut host) {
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

    pub fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0.001, 0.05);
        self.ensure_ready();
        self.hud_lines.clear();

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

        // 2. Integrate physics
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
                if let Some(fy) = floor_y {
                    let half_h = (node.scale.y.abs() * node.physics.collider_size.y) * 0.5;
                    if node.position.y - half_h < fy {
                        node.position.y = fy + half_h;
                        if node.physics.velocity.y < 0.0 {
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
        }

        // 3. Resolve static-dynamic AABB overlaps & fire on_collide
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

    fn node_bounds(n: &SceneNode, is_2d: bool) -> (Vec3, Vec3) {
        if is_2d || n.kind.is_2d() {
            let hx = (n.scale.x.abs() * 0.5).max(4.0);
            let hy = (n.scale.y.abs() * 0.5).max(4.0);
            (
                Vec3::new(n.position.x, n.position.y, 0.0),
                Vec3::new(hx, hy, 10.0),
            )
        } else {
            let half = Vec3::new(
                (n.scale.x.abs() * n.physics.collider_size.x * 0.5).max(0.1),
                (n.scale.y.abs() * n.physics.collider_size.y * 0.5).max(0.1),
                (n.scale.z.abs() * n.physics.collider_size.z * 0.5).max(0.1),
            );
            (n.position, half)
        }
    }

    fn detect_collisions(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let is_2d = self.project.mode == DimensionMode::Mode2D;
        let nodes = &self.project.nodes;
        for i in 0..nodes.len() {
            let a = &nodes[i];
            if !a.visible || !a.physics.enabled {
                continue;
            }
            let (ca, ha) = Self::node_bounds(a, is_2d);
            for b in nodes.iter().skip(i + 1) {
                if !b.visible || !b.physics.enabled {
                    continue;
                }
                if a.physics.is_static && b.physics.is_static {
                    continue;
                }
                let (cb, hb) = Self::node_bounds(b, is_2d);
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
        // Skip trigger-style nodes tagged "trigger" or "collectible"
        if self.project.nodes[ia].tags.iter().any(|t| t == "trigger" || t == "collectible")
            || self.project.nodes[ib].tags.iter().any(|t| t == "trigger" || t == "collectible")
        {
            return;
        }
        let (ca, ha) = Self::node_bounds(&self.project.nodes[ia], is_2d);
        let (cb, hb) = Self::node_bounds(&self.project.nodes[ib], is_2d);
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
            if push.y > 0.0 && self.project.nodes[ia].physics.velocity.y < 0.0 {
                self.project.nodes[ia].physics.velocity.y = 0.0;
            }
        } else if a_static && !b_static {
            self.project.nodes[ib].position = self.project.nodes[ib].position.sub(push);
            if push.y < 0.0 && self.project.nodes[ib].physics.velocity.y < 0.0 {
                self.project.nodes[ib].physics.velocity.y = 0.0;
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

    fn next_rand(&mut self) -> f64 {
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.rng >> 11) as f64) / ((1u64 << 53) as f64)
    }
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
            "abs" => Ok(Val::Num(args.first().map(|v| v.as_num()).unwrap_or(0.0).abs())),
            "sqrt" => Ok(Val::Num(args.first().map(|v| v.as_num()).unwrap_or(0.0).max(0.0).sqrt())),
            "floor" => Ok(Val::Num(args.first().map(|v| v.as_num()).unwrap_or(0.0).floor())),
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
            "dist" => {
                let a = args.first().map(|v| v.as_vec3()).unwrap_or(Vec3::ZERO);
                let b = args.get(1).map(|v| v.as_vec3()).unwrap_or(Vec3::ZERO);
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
                Some(Val::Str(s)) => s.len() as f64,
                _ => 0.0,
            })),
            "time" => Ok(Val::Num(self.rt.time as f64)),
            "self_id" => Ok(Val::Str(self_id)),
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
            "get_vel" => {
                let id = args.first().map(Val::display_str).unwrap_or_else(|| self_id.clone());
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
            "set_color" => {
                let id = args.first().map(Val::display_str).unwrap_or_default();
                if let Some(Val::Color(c)) = args.get(1) {
                    if let Some(n) = self.rt.project.find_node_mut(&id) {
                        n.color = *c;
                    }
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
            "spawn" => {
                let kind_s = args.first().map(Val::display_str).unwrap_or_else(|| "Mesh3D".into());
                let raw_name = args.get(1).map(Val::display_str).unwrap_or_else(|| "spawned".into());
                let pos = args.get(2).map(Val::as_vec3).unwrap_or(Vec3::ZERO);
                let kind = NodeKind::from_str_flex(&kind_s).unwrap_or(NodeKind::Mesh3D);
                let id = self.rt.project.unique_id(&raw_name);
                let mut node = SceneNode::new(&raw_name, kind);
                node.id = id.clone();
                node.position = pos;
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
