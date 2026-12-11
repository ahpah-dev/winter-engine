//! Rebuilt professional minimalist Winter Studio workspace (pure-Rust egui).
use crate::connect::{self, AgentKind};
use crate::export;
use crate::gpu::{build_frame_packet, WinterGpuCallback};
use crate::ipc::{self, ConsoleEntryDto, IpcRequest, IpcResponse, StudioIpcHandle};
use crate::math::{Color, Mat4, Vec3};
use crate::memory;
use crate::modeling;
use crate::physics::WorldRuntime;
use crate::render::{encode_base64, pick_node_at, render_project, EditorCamera, GizmoMode, RenderOptions, RenderView};
use crate::scene::{DimensionMode, LightKind, MaterialPattern, MeshShape, NodeKind, Project, SceneNode};
use crate::script::{compile_script, extract_exports};
use crate::sfx::{self, SFX_PRESETS};
use crate::studio::icons::{self, Icon};
use crate::studio::modeler::{ModelerAction, ModelerState};
use crate::studio::painter::{PainterAction, PainterState};
use crate::studio::theme;
use crate::templates::{self, TEMPLATES};
use eframe::egui::{self, pos2, vec2, Color32, ColorImage, CornerRadius, Key, RichText, Sense, Stroke, TextureHandle, TextureOptions};
use eframe::egui_wgpu;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Workspace {
    Scene,
    Model3D,
    Draw2D,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RightTab {
    Inspector,
    Script,
    Memory,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BottomTab {
    Console,
    Prefabs,
    Scenes,
    AgentFeed,
}

const FEATURED_AGENTS: [AgentKind; 6] = [
    AgentKind::ClaudeCode,
    AgentKind::Codex,
    AgentKind::Cursor,
    AgentKind::Antigravity,
    AgentKind::VsCode,
    AgentKind::Windsurf,
];

pub struct WinterStudio {
    project_dir: PathBuf,
    workspace: Workspace,
    modeler: ModelerState,
    painter: PainterState,
    sprite_textures: HashMap<String, TextureHandle>,
    app_start: Instant,
    edited_project: Project,
    undo_stack: Vec<Project>,
    redo_stack: Vec<Project>,
    runtime: Option<WorldRuntime>,
    playing: bool,
    paused: bool,
    selected_id: Option<String>,
    gizmo_mode: GizmoMode,
    search_query: String,
    right_tab: RightTab,
    bottom_tab: BottomTab,
    bottom_open: bool,
    active_script_key: String,
    memory_soul: String,
    memory_plan: String,
    new_scene_name: String,
    editor_cam: EditorCamera,
    view_mode: RenderView,
    show_grid: bool,
    show_gizmos: bool,
    show_agents_modal: bool,
    show_all_agents: bool,
    show_palette: bool,
    palette_query: String,
    agents_status: String,
    agent_feed: Vec<String>,
    toast: Option<(String, Instant)>,
    viewport_tex: Option<TextureHandle>,
    gpu_enabled: bool,
    last_tris: usize,
    last_fps: f32,
    last_frame_time: Instant,
    ipc_handle: Option<StudioIpcHandle>,
}

impl WinterStudio {
    pub fn new(project_dir: PathBuf, gpu_enabled: bool) -> Self {
        let edited_project = if project_dir.join("winter.toml").exists() {
            Project::load_from_dir(&project_dir).unwrap_or_else(|_| templates::build_template("3d-platformer", None).0)
        } else {
            let (p, soul) = templates::build_template("3d-platformer", None);
            let _ = p.save_to_dir(&project_dir);
            let _ = memory::init_memory(&project_dir, &p.name, "3d-platformer", p.mode.label(), &soul);
            p
        };

        let selected_id = edited_project
            .nodes
            .iter()
            .find(|n| n.id == "player")
            .or_else(|| edited_project.nodes.first())
            .map(|n| n.id.clone());
        let active_script_key = edited_project
            .scripts
            .keys()
            .next()
            .cloned()
            .unwrap_or_else(|| "scripts/main.ws".into());
        let mem = memory::read_memory(&project_dir);
        let ipc_handle = ipc::start_studio_server(&project_dir).ok();

        Self {
            project_dir,
            workspace: Workspace::Scene,
            modeler: ModelerState::default(),
            painter: PainterState::default(),
            sprite_textures: HashMap::new(),
            app_start: Instant::now(),
            edited_project,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            runtime: None,
            playing: false,
            paused: false,
            selected_id,
            gizmo_mode: GizmoMode::Move,
            search_query: String::new(),
            right_tab: RightTab::Inspector,
            bottom_tab: BottomTab::Prefabs,
            bottom_open: false,
            active_script_key,
            memory_soul: mem.game_soul,
            memory_plan: mem.build_plan,
            new_scene_name: String::new(),
            editor_cam: EditorCamera::default(),
            view_mode: RenderView::Editor,
            show_grid: true,
            show_gizmos: true,
            show_agents_modal: false,
            show_all_agents: false,
            show_palette: false,
            palette_query: String::new(),
            agents_status: String::new(),
            agent_feed: Vec::new(),
            toast: None,
            viewport_tex: None,
            gpu_enabled,
            last_tris: 0,
            last_fps: 60.0,
            last_frame_time: Instant::now(),
            ipc_handle,
        }
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= 40 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.edited_project.clone());
        self.redo_stack.clear();
    }

    fn undo(&mut self) {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.edited_project.clone());
            self.edited_project = prev;
            self.set_toast("Undo");
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.edited_project.clone());
            self.edited_project = next;
            self.set_toast("Redo");
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn current_project(&self) -> &Project {
        self.runtime.as_ref().map(|r| &r.project).unwrap_or(&self.edited_project)
    }

    fn start_play(&mut self) {
        let mut rt = WorldRuntime::new(self.edited_project.clone());
        rt.play_audio = true;
        rt.ensure_ready();
        self.runtime = Some(rt);
        self.playing = true;
        self.paused = false;
        self.view_mode = RenderView::GameCamera;
        self.set_toast("Playing");
    }

    fn stop_play(&mut self) {
        self.runtime = None;
        self.playing = false;
        self.paused = false;
        self.view_mode = RenderView::Editor;
        self.set_toast("Stopped");
    }

    fn save_disk(&mut self) {
        match self.edited_project.save_to_dir(&self.project_dir) {
            Ok(()) => self.set_toast("Saved winter.toml"),
            Err(e) => self.set_toast(format!("Save error: {e}")),
        }
    }

    fn export_web(&mut self) {
        let out = self.project_dir.join("dist").join("index.html");
        match export::write_web_export(&self.edited_project, &out) {
            Ok(()) => self.set_toast(format!("Exported {}", out.display())),
            Err(e) => self.set_toast(format!("Export error: {e}")),
        }
    }

    fn import_3d_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("3D Models", &["obj", "stl", "glb", "gltf"])
            .pick_file()
        {
            match self.workspace {
                Workspace::Model3D => match self.modeler.import_from_path(&path) {
                    Ok(m) => self.set_toast(m),
                    Err(e) => self.set_toast(format!("Import error: {e}")),
                },
                _ => match modeling::import_3d_file(&path) {
                    Ok(mesh) => {
                        self.push_undo();
                        let mut node = SceneNode::new(mesh.name.clone(), NodeKind::Mesh3D);
                        node.mesh = MeshShape::CustomObj;
                        node.obj_data = Some(mesh.to_obj_string());
                        node.position = Vec3::new(0.0, 1.0, 0.0);
                        node.scale = Vec3::new(1.5, 1.5, 1.5);
                        node.color = Color::SNOW;
                        node.id = self.edited_project.unique_id(&node.name);
                        let id = node.id.clone();
                        self.edited_project.nodes.push(node);
                        self.selected_id = Some(id);
                        self.workspace = Workspace::Scene;
                        self.set_toast(format!(
                            "Imported 3D `{}` ({} tris)",
                            mesh.name,
                            mesh.tris.len()
                        ));
                    }
                    Err(e) => self.set_toast(format!("3D import error: {e}")),
                },
            }
        }
    }

    fn import_2d_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"])
            .pick_file()
        {
            match self.workspace {
                Workspace::Draw2D => match self.painter.import_image(&path) {
                    Ok(m) => self.set_toast(m),
                    Err(e) => self.set_toast(format!("Image import error: {e}")),
                },
                _ => self.import_image_into_scene(&path),
            }
        }
    }

    fn import_image_into_scene(&mut self, path: &Path) {
        let img = match image::open(path) {
            Ok(i) => i.to_rgba8(),
            Err(e) => {
                self.set_toast(format!("Image import error: {e}"));
                return;
            }
        };
        let (w, h) = img.dimensions();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Sprite")
            .to_string();
        let safe: String = stem
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
            .collect();
        let rel = format!("assets/sprites/{safe}.png");
        let dst = self.project_dir.join(&rel);
        if let Some(p) = dst.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        if let Err(e) = img.save(&dst) {
            self.set_toast(format!("Save sprite error: {e}"));
            return;
        }
        self.sprite_textures.remove(&rel);
        self.push_undo();
        let mut node = SceneNode::new(stem.clone(), NodeKind::Sprite2D);
        node.image_path = Some(rel);
        node.color = Color::WHITE;
        let max_dim = w.max(h).max(1) as f32;
        let s = (220.0 / max_dim).min(1.0);
        node.scale = Vec3::new((w as f32 * s).max(24.0), (h as f32 * s).max(24.0), 1.0);
        node.id = self.edited_project.unique_id(&node.name);
        let id = node.id.clone();
        self.edited_project.nodes.push(node);
        self.selected_id = Some(id);
        self.workspace = Workspace::Scene;
        self.set_toast(format!("Imported Sprite2D `{stem}` ({w}×{h})"));
    }

    fn ensure_sprite_textures(&mut self, ctx: &egui::Context) {
        let paths: Vec<String> = self
            .current_project()
            .nodes
            .iter()
            .filter_map(|n| n.image_path.clone())
            .collect();
        for rel in paths {
            if self.sprite_textures.contains_key(&rel) {
                continue;
            }
            let full = if Path::new(&rel).is_absolute() {
                PathBuf::from(&rel)
            } else {
                self.project_dir.join(&rel)
            };
            if let Ok(dyn_img) = image::open(&full) {
                let rgba = dyn_img.to_rgba8();
                let (w, h) = rgba.dimensions();
                let cimg = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
                let tex = ctx.load_texture(format!("sprite:{rel}"), cimg, TextureOptions::LINEAR);
                self.sprite_textures.insert(rel, tex);
            }
        }
    }

    fn focus_selected(&mut self) {
        if let Some(ref id) = self.selected_id {
            let wp = self.current_project().world_position(id);
            if self.current_project().mode == DimensionMode::Mode2D {
                self.editor_cam.pan_2d = [wp.x, wp.y];
            } else {
                self.editor_cam.target = wp;
                self.editor_cam.distance = 8.5;
            }
            self.set_toast("Focused camera");
        }
    }

    fn spawn_prefab(&mut self, kind_name: &str) {
        self.push_undo();
        let mut node = match kind_name {
            "terrain" => {
                let mut n = SceneNode::new("AlpineTerrain", NodeKind::Mesh3D);
                n.mesh = MeshShape::Terrain;
                n.scale = Vec3::new(24.0, 1.0, 24.0);
                n.color = Color::SNOW;
                n.terrain_height = 2.4;
                n.cast_shadow = false;
                n.physics.enabled = true;
                n.physics.is_static = true;
                n
            }
            "tree" => {
                let mut n = SceneNode::new("PineTree", NodeKind::Mesh3D);
                n.mesh = MeshShape::Tree;
                n.position = Vec3::new(0.0, 1.4, 0.0);
                n.scale = Vec3::new(2.0, 2.8, 2.0);
                n.color = Color::rgba(0.18, 0.46, 0.42, 1.0);
                n
            }
            "ramp" => {
                let mut n = SceneNode::new("IceRamp", NodeKind::Mesh3D);
                n.mesh = MeshShape::Wedge;
                n.position = Vec3::new(0.0, 0.5, 0.0);
                n.scale = Vec3::new(2.2, 1.0, 2.8);
                n.color = Color::ICE;
                n.physics.enabled = true;
                n.physics.is_static = true;
                n
            }
            "arch" => {
                let mut n = SceneNode::new("FrostArch", NodeKind::Mesh3D);
                n.mesh = MeshShape::Arch;
                n.position = Vec3::new(0.0, 1.6, 0.0);
                n.scale = Vec3::new(3.6, 3.2, 1.4);
                n.color = Color::rgba(0.55, 0.72, 0.88, 1.0);
                n
            }
            "stairs" => {
                let mut n = SceneNode::new("Stairs", NodeKind::Mesh3D);
                n.mesh = MeshShape::Stairs;
                n.position = Vec3::new(0.0, 0.8, 0.0);
                n.scale = Vec3::new(2.4, 1.6, 2.8);
                n.color = Color::rgba(0.45, 0.62, 0.80, 1.0);
                n.physics.enabled = true;
                n.physics.is_static = true;
                n
            }
            "rock" => {
                let mut n = SceneNode::new("Boulder", NodeKind::Mesh3D);
                n.mesh = MeshShape::Rock;
                n.position = Vec3::new(0.0, 0.6, 0.0);
                n.scale = Vec3::new(1.8, 1.2, 1.8);
                n.color = Color::rgba(0.42, 0.48, 0.58, 1.0);
                n
            }
            "point_light" => {
                let mut n = SceneNode::new("PointLight", NodeKind::Light3D);
                n.light_kind = LightKind::Point;
                n.position = Vec3::new(0.0, 2.6, 0.0);
                n.color = Color::FROST;
                n.light_intensity = 1.6;
                n.light_range = 12.0;
                n
            }
            "particles" => {
                let mut n = SceneNode::new("FrostFX", NodeKind::Particles);
                n.position = Vec3::new(0.0, 2.0, 0.0);
                n.color = Color::FROST;
                n
            }
            "rect2d" => SceneNode::new("Rect2D", NodeKind::Rect2D),
            "circle2d" => SceneNode::new("Circle2D", NodeKind::Circle2D),
            "text2d" => SceneNode::new("Label", NodeKind::Text2D),
            _ => {
                let mut n = SceneNode::new("Cube", NodeKind::Mesh3D);
                n.position = Vec3::new(0.0, 0.5, 0.0);
                n
            }
        };
        node.id = self.edited_project.unique_id(&node.name);
        let id = node.id.clone();
        self.edited_project.nodes.push(node);
        self.selected_id = Some(id);
        self.set_toast(format!("Added {kind_name}"));
    }

    fn poll_ipc(&mut self) {
        let mut pending = Vec::new();
        if let Some(ref handle) = self.ipc_handle {
            while let Ok(item) = handle.rx.try_recv() {
                pending.push(item);
            }
        }
        for (req, reply) in pending {
            let resp = self.handle_ipc(req);
            let _ = reply.send(resp);
        }
    }

    fn handle_ipc(&mut self, req: IpcRequest) -> IpcResponse {
        match req {
            IpcRequest::Ping => IpcResponse {
                ok: true,
                message: "pong".into(),
                project: None,
                project_dir: Some(self.project_dir.display().to_string()),
                playing: self.playing,
                sim_time: self.runtime.as_ref().map(|r| r.time).unwrap_or(0.0),
                console: Vec::new(),
                png_base64: None,
                out_path: None,
            },
            IpcRequest::GetState => {
                let console = self
                    .runtime
                    .as_ref()
                    .map(|r| r.console.iter().map(ConsoleEntryDto::from).collect())
                    .unwrap_or_default();
                IpcResponse {
                    ok: true,
                    message: "ok".into(),
                    project: Some(self.edited_project.clone()),
                    project_dir: Some(self.project_dir.display().to_string()),
                    playing: self.playing,
                    sim_time: self.runtime.as_ref().map(|r| r.time).unwrap_or(0.0),
                    console,
                    png_base64: None,
                    out_path: None,
                }
            }
            IpcRequest::SetProject { project, note } => {
                self.push_undo();
                self.edited_project = project;
                if self.playing {
                    self.start_play();
                }
                self.agent_feed.push(note.clone());
                self.set_toast(format!("Agent: {note}"));
                IpcResponse {
                    ok: true,
                    message: note,
                    project: None,
                    project_dir: Some(self.project_dir.display().to_string()),
                    playing: self.playing,
                    sim_time: 0.0,
                    console: Vec::new(),
                    png_base64: None,
                    out_path: None,
                }
            }
            IpcRequest::Play => {
                self.start_play();
                self.agent_feed.push("Play started".into());
                IpcResponse {
                    ok: true,
                    message: "Playing".into(),
                    project: None,
                    project_dir: None,
                    playing: true,
                    sim_time: 0.0,
                    console: Vec::new(),
                    png_base64: None,
                    out_path: None,
                }
            }
            IpcRequest::Stop => {
                self.stop_play();
                self.agent_feed.push("Play stopped".into());
                IpcResponse {
                    ok: true,
                    message: "Stopped".into(),
                    project: None,
                    project_dir: None,
                    playing: false,
                    sim_time: 0.0,
                    console: Vec::new(),
                    png_base64: None,
                    out_path: None,
                }
            }
            IpcRequest::Step { steps, dt } => {
                if self.runtime.is_none() {
                    self.runtime = Some(WorldRuntime::new(self.edited_project.clone()));
                }
                if let Some(ref mut rt) = self.runtime {
                    for _ in 0..steps.min(600) {
                        rt.step(dt);
                    }
                }
                let sim_time = self.runtime.as_ref().map(|r| r.time).unwrap_or(0.0);
                IpcResponse {
                    ok: true,
                    message: format!("Stepped {steps} frames"),
                    project: None,
                    project_dir: None,
                    playing: self.playing,
                    sim_time,
                    console: Vec::new(),
                    png_base64: None,
                    out_path: None,
                }
            }
            IpcRequest::ClearConsole => {
                if let Some(ref mut rt) = self.runtime {
                    rt.console.clear();
                    rt.errors.clear();
                }
                IpcResponse {
                    ok: true,
                    message: "Console cleared".into(),
                    project: None,
                    project_dir: None,
                    playing: self.playing,
                    sim_time: 0.0,
                    console: Vec::new(),
                    png_base64: None,
                    out_path: None,
                }
            }
            IpcRequest::Screenshot { target, out_path } => {
                let view = if target == "game" { RenderView::GameCamera } else { RenderView::Editor };
                let hud: Vec<String> = self.runtime.as_ref().map(|r| r.hud_lines.clone()).unwrap_or_default();
                let parts = self.runtime.as_ref().map(|r| r.particles.as_slice()).unwrap_or(&[]);
                let time = self.runtime.as_ref().map(|r| r.time).unwrap_or(0.0);
                let fb = render_project(
                    self.current_project(),
                    &RenderOptions {
                        width: 800,
                        height: 450,
                        view,
                        editor_cam: self.editor_cam,
                        selected_id: self.selected_id.as_deref(),
                        gizmo_mode: self.gizmo_mode,
                        show_grid: target != "game" && self.show_grid,
                        show_gizmos: target == "viewport",
                        hud_lines: &hud,
                        particles: parts,
                        time,
                    },
                );
                let path = out_path
                    .map(PathBuf::from)
                    .unwrap_or_else(|| self.project_dir.join(".winter").join(format!("shot-{target}.png")));
                let _ = fb.save_png(&path);
                let b64 = fb.to_png_bytes().ok().map(|b| encode_base64(&b));
                IpcResponse {
                    ok: true,
                    message: format!("Captured {target} screenshot"),
                    project: None,
                    project_dir: None,
                    playing: self.playing,
                    sim_time: time,
                    console: Vec::new(),
                    png_base64: b64,
                    out_path: Some(path.display().to_string()),
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        ctx.input(|i| {
            if i.modifiers.command && i.key_pressed(Key::K) {
                self.show_palette = !self.show_palette;
                self.palette_query.clear();
            }
            if i.modifiers.command && i.key_pressed(Key::S) {
                self.save_disk();
            }
            if i.key_pressed(Key::F5) {
                if self.playing { self.stop_play(); } else { self.start_play(); }
            }
            if i.key_pressed(Key::Escape) {
                if self.show_palette {
                    self.show_palette = false;
                } else if self.show_agents_modal {
                    self.show_agents_modal = false;
                } else if self.playing {
                    self.stop_play();
                }
            }
            if !self.playing {
                if i.modifiers.command && i.key_pressed(Key::Z) {
                    if i.modifiers.shift {
                        match self.workspace {
                            Workspace::Scene => self.redo(),
                            Workspace::Model3D => { if self.modeler.redo() { self.set_toast("Redo 3D"); } }
                            Workspace::Draw2D => { if self.painter.doc.redo() { self.set_toast("Redo 2D"); } }
                        }
                    } else {
                        match self.workspace {
                            Workspace::Scene => self.undo(),
                            Workspace::Model3D => { if self.modeler.undo() { self.set_toast("Undo 3D"); } }
                            Workspace::Draw2D => { if self.painter.doc.undo() { self.set_toast("Undo 2D"); } }
                        }
                    }
                } else if i.modifiers.command && i.key_pressed(Key::Y) {
                    match self.workspace {
                        Workspace::Scene => self.redo(),
                        Workspace::Model3D => { if self.modeler.redo() { self.set_toast("Redo 3D"); } }
                        Workspace::Draw2D => { if self.painter.doc.redo() { self.set_toast("Redo 2D"); } }
                    }
                } else if self.workspace == Workspace::Scene {
                    if i.modifiers.command && i.key_pressed(Key::D) {
                        if let Some(ref id) = self.selected_id.clone() {
                            self.push_undo();
                            if let Ok(copy) = self.edited_project.duplicate_node(id) {
                                self.selected_id = Some(copy.id);
                                self.set_toast("Duplicated node");
                            }
                        }
                    } else if i.key_pressed(Key::Delete) {
                        if let Some(id) = self.selected_id.clone() {
                            self.push_undo();
                            self.edited_project.nodes.retain(|n| n.id != id);
                            self.selected_id = self.edited_project.nodes.first().map(|n| n.id.clone());
                            self.set_toast("Deleted node");
                        }
                    } else if i.key_pressed(Key::Q) {
                        self.gizmo_mode = GizmoMode::Select;
                    } else if i.key_pressed(Key::W) {
                        self.gizmo_mode = GizmoMode::Move;
                    } else if i.key_pressed(Key::E) {
                        self.gizmo_mode = GizmoMode::Rotate;
                    } else if i.key_pressed(Key::R) {
                        self.gizmo_mode = GizmoMode::Scale;
                    } else if i.key_pressed(Key::F) {
                        self.focus_selected();
                    }
                }
            }
        });
    }

    fn sync_play_input(&mut self, ctx: &egui::Context) {
        let Some(ref mut rt) = self.runtime else { return };
        let key_map = [
            (Key::W, "w"),
            (Key::A, "a"),
            (Key::S, "s"),
            (Key::D, "d"),
            (Key::ArrowUp, "up"),
            (Key::ArrowDown, "down"),
            (Key::ArrowLeft, "left"),
            (Key::ArrowRight, "right"),
            (Key::Space, "space"),
            (Key::Enter, "enter"),
        ];
        ctx.input(|i| {
            for (ek, name) in key_map {
                if i.key_down(ek) {
                    rt.input.press(name);
                } else {
                    rt.input.release(name);
                }
            }
        });
    }
}

impl eframe::App for WinterStudio {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_ipc();
        self.handle_shortcuts(&ctx);

        let now = Instant::now();
        let dt = now.duration_since(self.last_frame_time).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame_time = now;
        self.last_fps = self.last_fps * 0.9 + (1.0 / dt) * 0.1;

        if self.playing && !self.paused {
            self.sync_play_input(&ctx);
            if let Some(ref mut rt) = self.runtime {
                rt.step(dt);
            }
            ctx.request_repaint();
        } else if self.ipc_handle.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }

        // 1. Minimalist 46px Studio Header
        egui::Panel::top("top_bar")
            .exact_size(46.0)
            .frame(egui::Frame::NONE.fill(theme::BG1).inner_margin(egui::Margin::symmetric(14, 7)).stroke(Stroke::new(1.0, theme::BORDER)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    // Brand emblem + title
                    let (brect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    icons::paint(ui.painter(), brect.center(), 15.0, Icon::Brand, theme::FROST);
                    ui.label(RichText::new("Winter").strong().size(14.5).color(theme::TEXT));
                    ui.label(RichText::new("/").color(theme::MUTED2));
                    ui.label(RichText::new(&self.edited_project.name).color(theme::MUTED).size(12.5));

                    ui.add_space(4.0);

                    // Primary 3-Workspace Switcher
                    theme::seg_group(ui, |ui| {
                        for (ws, lbl) in [
                            (Workspace::Scene, "Scene"),
                            (Workspace::Model3D, "Model 3D"),
                            (Workspace::Draw2D, "Draw 2D"),
                        ] {
                            if theme::seg_tab(ui, lbl, self.workspace == ws) {
                                if self.playing && ws != Workspace::Scene {
                                    self.stop_play();
                                }
                                self.workspace = ws;
                            }
                        }
                    });

                    // Unified Import Menu (3D & 2D)
                    ui.menu_button(RichText::new("Import").color(theme::FROST).size(12.0), |ui| {
                        if ui.button("Import 3D Model (.obj, .stl, .glb, .gltf)...").clicked() {
                            ui.close();
                            self.import_3d_dialog();
                        }
                        if ui.button("Import 2D Image (.png, .jpg, .bmp, .webp)...").clicked() {
                            ui.close();
                            self.import_2d_dialog();
                        }
                    });

                    if self.workspace == Workspace::Scene {
                        // Dimension toggle
                        theme::seg_group(ui, |ui| {
                            for (m, lbl) in [(DimensionMode::Mode3D, "3D"), (DimensionMode::Mode2D, "2D"), (DimensionMode::Hybrid, "2D+3D")] {
                                if theme::seg_tab(ui, lbl, self.edited_project.mode == m) && !self.playing {
                                    self.push_undo();
                                    self.edited_project.mode = m;
                                }
                            }
                        });

                        ui.menu_button(RichText::new("Templates").color(theme::MUTED).size(12.0), |ui| {
                            for tpl in TEMPLATES {
                                if ui.button(format!("{}  ({})", tpl.title, tpl.mode.label())).clicked() {
                                    self.push_undo();
                                    let (p, soul) = templates::build_template(tpl.id, Some(&self.edited_project.name));
                                    self.edited_project = p;
                                    self.stop_play();
                                    self.selected_id = self.edited_project.nodes.first().map(|n| n.id.clone());
                                    self.active_script_key = self.edited_project.scripts.keys().next().cloned().unwrap_or_default();
                                    let _ = self.edited_project.save_to_dir(&self.project_dir);
                                    let _ = memory::write_memory_file(&self.project_dir, "soul", &soul);
                                    self.memory_soul = soul;
                                    self.set_toast(format!("Loaded {}", tpl.title));
                                    ui.close();
                                }
                            }
                        });

                        ui.add_space(6.0);

                        // Transport + View Mode + Undo/Redo
                        theme::seg_group(ui, |ui| {
                            if !self.playing {
                                if theme::icon_btn(ui, Icon::Play, false, Some(theme::OK_GREEN), "Play (F5)").clicked() {
                                    self.start_play();
                                }
                            } else {
                                if theme::icon_btn(ui, if self.paused { Icon::Play } else { Icon::Pause }, self.paused, Some(theme::WARN), "Pause / Resume").clicked() {
                                    self.paused = !self.paused;
                                }
                                if theme::icon_btn(ui, Icon::Stop, false, Some(theme::DANGER), "Stop (Esc)").clicked() {
                                    self.stop_play();
                                }
                                if self.paused && theme::icon_btn(ui, Icon::Step, false, None, "Step 1 Frame").clicked() {
                                    if let Some(ref mut rt) = self.runtime {
                                        rt.step(1.0 / 60.0);
                                    }
                                }
                            }
                        });

                        theme::seg_group(ui, |ui| {
                            if theme::seg_tab(ui, "Editor", self.view_mode == RenderView::Editor) {
                                self.view_mode = RenderView::Editor;
                            }
                            if theme::seg_tab(ui, "Game", self.view_mode == RenderView::GameCamera) {
                                self.view_mode = RenderView::GameCamera;
                            }
                        });

                        if !self.playing {
                            if theme::icon_btn(ui, Icon::Undo, false, if self.undo_stack.is_empty() { Some(theme::MUTED2) } else { None }, "Undo (Ctrl+Z)").clicked() {
                                self.undo();
                            }
                            if theme::icon_btn(ui, Icon::Redo, false, if self.redo_stack.is_empty() { Some(theme::MUTED2) } else { None }, "Redo (Ctrl+Y)").clicked() {
                                self.redo();
                            }
                        }
                    } else if self.workspace == Workspace::Model3D {
                        if theme::icon_btn(ui, Icon::Undo, false, if !self.modeler.can_undo() { Some(theme::MUTED2) } else { None }, "Undo 3D (Ctrl+Z)").clicked() {
                            if self.modeler.undo() {
                                self.set_toast("Undo 3D");
                            }
                        }
                        if theme::icon_btn(ui, Icon::Redo, false, if !self.modeler.can_redo() { Some(theme::MUTED2) } else { None }, "Redo 3D (Ctrl+Y)").clicked() {
                            if self.modeler.redo() {
                                self.set_toast("Redo 3D");
                            }
                        }
                        theme::seg_group(ui, |ui| {
                            if theme::seg_tab(ui, "Smooth", self.modeler.mesh.smooth_shading) {
                                self.modeler.mesh.smooth_shading = true;
                                self.modeler.mesh.touch();
                            }
                            if theme::seg_tab(ui, "Flat", !self.modeler.mesh.smooth_shading) {
                                self.modeler.mesh.smooth_shading = false;
                                self.modeler.mesh.touch();
                            }
                        });
                    } else if self.workspace == Workspace::Draw2D {
                        if theme::icon_btn(ui, Icon::Undo, false, None, "Undo 2D (Ctrl+Z)").clicked() {
                            if self.painter.doc.undo() {
                                self.set_toast("Undo 2D");
                            }
                        }
                        if theme::icon_btn(ui, Icon::Redo, false, None, "Redo 2D (Ctrl+Y)").clicked() {
                            if self.painter.doc.redo() {
                                self.set_toast("Redo 2D");
                            }
                        }
                        ui.label(
                            RichText::new(format!("{}×{} px", self.painter.doc.width, self.painter.doc.height))
                                .monospace()
                                .color(theme::MUTED)
                                .size(11.5),
                        );
                    }

                    // Right CTA group: Export Web, Agents, Save, Command Palette
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::primary_btn(ui, "Export Web").on_hover_text("Export standalone playable HTML5 game to dist/index.html").clicked() {
                            self.export_web();
                        }

                        let connected_n = AgentKind::ALL.iter().filter(|&&k| connect::is_connected(k)).count();
                        let a_fill = if connected_n > 0 { theme::OK_FILL } else { theme::BG2 };
                        let a_txt = if connected_n > 0 { theme::OK_GREEN } else { theme::MUTED };
                        let agent_btn = egui::Button::new(RichText::new(format!("Agents ({connected_n})")).size(12.0).color(a_txt))
                            .fill(a_fill)
                            .stroke(Stroke::NONE)
                            .corner_radius(6.0);
                        if ui.add(agent_btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.show_agents_modal = !self.show_agents_modal;
                        }

                        if theme::icon_btn(ui, Icon::Save, false, None, "Save (Ctrl+S)").clicked() {
                            self.save_disk();
                        }
                        if theme::icon_btn(ui, Icon::Shot, false, None, "Capture PNG Screenshot").clicked() {
                            let hud: Vec<String> = self.runtime.as_ref().map(|r| r.hud_lines.clone()).unwrap_or_default();
                            let parts = self.runtime.as_ref().map(|r| r.particles.as_slice()).unwrap_or(&[]);
                            let t = self.runtime.as_ref().map(|r| r.time).unwrap_or(0.0);
                            let fb = render_project(
                                self.current_project(),
                                &RenderOptions {
                                    width: 1024,
                                    height: 576,
                                    view: self.view_mode,
                                    editor_cam: self.editor_cam,
                                    selected_id: self.selected_id.as_deref(),
                                    gizmo_mode: self.gizmo_mode,
                                    show_grid: self.show_grid,
                                    show_gizmos: !self.playing && self.show_gizmos,
                                    hud_lines: &hud,
                                    particles: parts,
                                    time: t,
                                },
                            );
                            let out = self.project_dir.join(".winter").join("studio-shot.png");
                            if fb.save_png(&out).is_ok() {
                                self.set_toast(format!("Saved {}", out.display()));
                            }
                        }
                        if theme::icon_btn(ui, Icon::Search, self.show_palette, None, "Command Palette (Ctrl+K)").clicked() {
                            self.show_palette = !self.show_palette;
                        }

                        if let Some((ref msg, when)) = self.toast {
                            if when.elapsed().as_secs_f32() < 3.0 {
                                ui.label(RichText::new(msg).color(theme::FROST).size(11.5));
                            }
                        }
                    });
                });
            });

        // Workspace Dispatch: Model 3D Studio / Draw 2D Studio / Scene Engine
        if self.workspace == Workspace::Model3D {
            let elapsed = self.app_start.elapsed().as_secs_f32();
            match self.modeler.ui(ui, &ctx, self.gpu_enabled, elapsed) {
                ModelerAction::None => {}
                ModelerAction::Toast(m) => self.set_toast(m),
                ModelerAction::SendToScene {
                    name,
                    target_node_id,
                    obj_data,
                    color,
                    metallic,
                    roughness,
                } => {
                    self.push_undo();
                    if let Some(tid) = target_node_id {
                        if let Some(n) = self.edited_project.find_node_mut(&tid) {
                            n.name = name.clone();
                            n.mesh = MeshShape::CustomObj;
                            n.obj_data = Some(obj_data);
                            n.color = color;
                            n.metallic = metallic;
                            n.roughness = roughness;
                            self.selected_id = Some(tid);
                            self.workspace = Workspace::Scene;
                            self.set_toast(format!("Updated `{name}` in Scene"));
                        }
                    } else {
                        let mut node = SceneNode::new(name.clone(), NodeKind::Mesh3D);
                        node.mesh = MeshShape::CustomObj;
                        node.obj_data = Some(obj_data);
                        node.position = Vec3::new(0.0, 1.0, 0.0);
                        node.scale = Vec3::new(1.4, 1.4, 1.4);
                        node.color = color;
                        node.metallic = metallic;
                        node.roughness = roughness;
                        node.id = self.edited_project.unique_id(&name);
                        let id = node.id.clone();
                        self.edited_project.nodes.push(node);
                        self.selected_id = Some(id);
                        self.workspace = Workspace::Scene;
                        self.set_toast(format!("Sent 3D model `{name}` to Scene"));
                    }
                }
            }
            if self.show_agents_modal {
                self.ui_agents_modal(&ctx);
            }
            if self.show_palette {
                self.ui_command_palette(&ctx);
            }
            return;
        }

        if self.workspace == Workspace::Draw2D {
            match self.painter.ui(ui, &ctx, &self.project_dir) {
                PainterAction::None => {}
                PainterAction::Toast(m) => self.set_toast(m),
                PainterAction::SendSpriteToScene {
                    name,
                    rel_path,
                    width,
                    height,
                } => {
                    self.sprite_textures.remove(&rel_path);
                    self.push_undo();
                    let mut node = SceneNode::new(name.clone(), NodeKind::Sprite2D);
                    node.image_path = Some(rel_path);
                    node.color = Color::WHITE;
                    let max_d = width.max(height).max(1) as f32;
                    let s = (220.0 / max_d).min(1.0);
                    node.scale = Vec3::new((width as f32 * s).max(24.0), (height as f32 * s).max(24.0), 1.0);
                    node.id = self.edited_project.unique_id(&name);
                    let id = node.id.clone();
                    self.edited_project.nodes.push(node);
                    self.selected_id = Some(id);
                    self.workspace = Workspace::Scene;
                    self.set_toast(format!("Sent Sprite2D `{name}` to Scene"));
                }
            }
            if self.show_agents_modal {
                self.ui_agents_modal(&ctx);
            }
            if self.show_palette {
                self.ui_command_palette(&ctx);
            }
            return;
        }

        self.ensure_sprite_textures(&ctx);

        // 2. Clean Tabbed Bottom Drawer
        let bottom_h = if self.bottom_open { 166.0 } else { 30.0 };
        egui::Panel::bottom("bottom_drawer")
            .exact_size(bottom_h)
            .frame(egui::Frame::NONE.fill(theme::BG1).inner_margin(egui::Margin::symmetric(12, 5)).stroke(Stroke::new(1.0, theme::BORDER)))
            .show(ui, |ui| {
                let err_count = self.runtime.as_ref().map(|r| r.errors.len()).unwrap_or(0);
                ui.horizontal(|ui| {
                    for (tab, lbl) in [
                        (BottomTab::Prefabs, "Prefabs & Audio"),
                        (BottomTab::Console, "Console"),
                        (BottomTab::Scenes, "Scenes"),
                        (BottomTab::AgentFeed, "Agent Feed"),
                    ] {
                        let active = self.bottom_open && self.bottom_tab == tab;
                        if theme::seg_tab(ui, lbl, active) {
                            if active {
                                self.bottom_open = false;
                            } else {
                                self.bottom_tab = tab;
                                self.bottom_open = true;
                            }
                        }
                    }
                    if err_count > 0 {
                        ui.label(RichText::new(format!("{err_count} err")).color(theme::DANGER).size(11.0));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(ref h) = self.ipc_handle {
                            ui.label(RichText::new(format!("MCP :{}", h.port)).monospace().color(theme::MUTED2).size(10.5));
                        }
                        ui.label(RichText::new(format!("Scene: {}", self.edited_project.active_scene)).color(theme::MUTED).size(11.0));
                    });
                });

                if self.bottom_open {
                    ui.separator();
                    match self.bottom_tab {
                        BottomTab::Prefabs => self.ui_prefabs_and_audio(ui),
                        BottomTab::Console => self.ui_console(ui),
                        BottomTab::Scenes => self.ui_scenes(ui),
                        BottomTab::AgentFeed => self.ui_agent_feed(ui),
                    }
                }
            });

        // 2b. Left 44px Pro Vertical Tool Rail (cohesive with Model 3D & Draw 2D)
        egui::Panel::left("scene_tool_rail")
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
                    if theme::icon_btn(ui, Icon::Select, self.gizmo_mode == GizmoMode::Select, None, "Select / Orbit (Q)").clicked() {
                        self.gizmo_mode = GizmoMode::Select;
                    }
                    if theme::icon_btn(ui, Icon::Move, self.gizmo_mode == GizmoMode::Move, None, "Move (W · Shift+Drag)").clicked() {
                        self.gizmo_mode = GizmoMode::Move;
                    }
                    if theme::icon_btn(ui, Icon::Rotate, self.gizmo_mode == GizmoMode::Rotate, None, "Rotate (E · Shift+Drag)").clicked() {
                        self.gizmo_mode = GizmoMode::Rotate;
                    }
                    if theme::icon_btn(ui, Icon::Scale, self.gizmo_mode == GizmoMode::Scale, None, "Scale (R · Shift+Drag)").clicked() {
                        self.gizmo_mode = GizmoMode::Scale;
                    }
                    ui.separator();
                    if theme::icon_btn(ui, Icon::Grid, self.show_grid, None, "Toggle Ground Grid").clicked() {
                        self.show_grid = !self.show_grid;
                    }
                    if theme::icon_btn(ui, Icon::Import, false, Some(theme::FROST), "Import 3D Model (.obj/.stl/.glb/.gltf)").clicked() {
                        self.import_3d_dialog();
                    }
                    ui.separator();
                    if theme::icon_btn(ui, Icon::Sculpt, false, None, "Open 3D Modeling Studio").clicked() {
                        if let Some(ref id) = self.selected_id {
                            if let Some(n) = self.edited_project.find_node(id) {
                                if n.kind == NodeKind::Mesh3D {
                                    self.modeler.load_from_scene_node(n);
                                }
                            }
                        }
                        self.workspace = Workspace::Model3D;
                    }
                    if theme::icon_btn(ui, Icon::Brush, false, None, "Open 2D Illustration Studio").clicked() {
                        self.workspace = Workspace::Draw2D;
                    }
                });
            });

        // 3. Zero-Jump Left Hierarchical Scene Outliner
        egui::Panel::left("scene_tree")
            .default_size(228.0)
            .min_size(190.0)
            .frame(egui::Frame::NONE.fill(theme::BG1).inner_margin(10.0).stroke(Stroke::new(1.0, theme::BORDER)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("SCENE").strong().size(10.5).color(theme::MUTED2));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.playing {
                            ui.menu_button(RichText::new("+ Add").size(11.5).color(theme::FROST), |ui| {
                                for (lbl, key) in [
                                    ("Cube (Mesh3D)", "cube"),
                                    ("Alpine Terrain", "terrain"),
                                    ("Pine Tree", "tree"),
                                    ("Ice Ramp", "ramp"),
                                    ("Frost Arch", "arch"),
                                    ("Stairs", "stairs"),
                                    ("Boulder", "rock"),
                                    ("Point Light", "point_light"),
                                    ("Particle Emitter", "particles"),
                                    ("Rect 2D", "rect2d"),
                                    ("Circle 2D", "circle2d"),
                                    ("Text 2D", "text2d"),
                                ] {
                                    if ui.button(lbl).clicked() {
                                        self.spawn_prefab(key);
                                        ui.close();
                                    }
                                }
                            });
                        }
                    });
                });
                ui.add_space(4.0);
                ui.add(egui::TextEdit::singleline(&mut self.search_query).hint_text("Filter...").desired_width(f32::INFINITY));
                ui.add_space(6.0);

                let q = self.search_query.to_ascii_lowercase();
                let ordered = build_tree_order(self.current_project(), &q);
                let mut remove_id: Option<String> = None;
                let mut toggle_vis: Option<String> = None;

                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (id, name, kind, vis, depth) in ordered {
                        let is_sel = self.selected_id.as_deref() == Some(id.as_str());
                        let row_w = ui.available_width();
                        let (row_rect, row_resp) = ui.allocate_exact_size(vec2(row_w, 24.0), Sense::click());
                        let hovered = row_resp.hovered() || ui.rect_contains_pointer(row_rect);

                        if is_sel {
                            ui.painter().rect_filled(row_rect, 5.0, theme::ICE_FILL);
                        } else if hovered {
                            ui.painter().rect_filled(row_rect, 5.0, theme::BG2);
                        }

                        let indent = 8.0 + depth as f32 * 13.0;
                        let icon_pos = pos2(row_rect.left() + indent + 6.0, row_rect.center().y);
                        let ic_col = if is_sel { theme::FROST } else if !vis { theme::MUTED2 } else { theme::MUTED };
                        icons::paint(ui.painter(), icon_pos, 12.0, icon_for_kind(kind), ic_col);

                        let txt_col = if !vis {
                            theme::MUTED2
                        } else if is_sel {
                            theme::TEXT
                        } else {
                            egui::Color32::from_rgb(208, 218, 232)
                        };
                        ui.painter().text(
                            pos2(row_rect.left() + indent + 18.0, row_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            &name,
                            egui::FontId::proportional(12.0),
                            txt_col,
                        );

                        if row_resp.clicked() {
                            self.selected_id = Some(id.clone());
                        }

                        // Fixed-height inline hover actions (zero layout jumping!)
                        if !self.playing && (hovered || is_sel) {
                            let del_r = egui::Rect::from_center_size(pos2(row_rect.right() - 12.0, row_rect.center().y), vec2(18.0, 18.0));
                            let eye_r = egui::Rect::from_center_size(pos2(row_rect.right() - 32.0, row_rect.center().y), vec2(18.0, 18.0));
                            let eye_resp = ui.interact(eye_r, ui.scope_id().with(("eye", &id)), Sense::click());
                            let del_resp = ui.interact(del_r, ui.scope_id().with(("del", &id)), Sense::click());
                            icons::paint(
                                ui.painter(),
                                eye_r.center(),
                                11.5,
                                if vis { Icon::Eye } else { Icon::EyeOff },
                                if eye_resp.hovered() { theme::TEXT } else { theme::MUTED2 },
                            );
                            icons::paint(
                                ui.painter(),
                                del_r.center(),
                                11.5,
                                Icon::Trash,
                                if del_resp.hovered() { theme::DANGER } else { theme::MUTED2 },
                            );
                            if eye_resp.clicked() {
                                toggle_vis = Some(id.clone());
                            }
                            if del_resp.clicked() {
                                remove_id = Some(id.clone());
                            }
                        }
                    }
                });

                if let Some(id) = toggle_vis {
                    self.push_undo();
                    if let Some(n) = self.edited_project.find_node_mut(&id) {
                        n.visible = !n.visible;
                    }
                }
                if let Some(id) = remove_id {
                    self.push_undo();
                    self.edited_project.nodes.retain(|n| n.id != id);
                    if self.selected_id.as_deref() == Some(id.as_str()) {
                        self.selected_id = self.edited_project.nodes.first().map(|n| n.id.clone());
                    }
                }
            });

        // 4. Clean Flat Right Inspector
        egui::Panel::right("right_panel")
            .default_size(304.0)
            .min_size(260.0)
            .frame(egui::Frame::NONE.fill(theme::BG1).inner_margin(12.0).stroke(Stroke::new(1.0, theme::BORDER)))
            .show(ui, |ui| {
                theme::seg_group(ui, |ui| {
                    if theme::seg_tab(ui, "Inspector", self.right_tab == RightTab::Inspector) {
                        self.right_tab = RightTab::Inspector;
                    }
                    if theme::seg_tab(ui, "Script", self.right_tab == RightTab::Script) {
                        self.right_tab = RightTab::Script;
                    }
                    if theme::seg_tab(ui, "Memory", self.right_tab == RightTab::Memory) {
                        self.right_tab = RightTab::Memory;
                    }
                });
                ui.add_space(6.0);

                match self.right_tab {
                    RightTab::Inspector => self.ui_inspector(ui),
                    RightTab::Script => self.ui_script_editor(ui),
                    RightTab::Memory => self.ui_memory_editor(ui),
                }
            });

        // 5. Center Interactive GPU Viewport (4x MSAA PBR + 2048x2048 PCF Shadows + Hardware 2D/Gizmos)
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BG_STAGE).inner_margin(0.0))
            .show(ui, |ui| {
                let vp_rect = ui.available_rect_before_wrap();
                let avail = vp_rect.size();
                let ppp = ctx.pixels_per_point();
                let phys_w = ((avail.x * ppp).round() as u32).clamp(64, 3840);
                let phys_h = ((avail.y * ppp).round() as u32).clamp(64, 2160);

                let hud: Vec<String> = self.runtime.as_ref().map(|r| r.hud_lines.clone()).unwrap_or_default();
                let parts = self.runtime.as_ref().map(|r| r.particles.as_slice()).unwrap_or(&[]);
                let time = self.runtime.as_ref().map(|r| r.time).unwrap_or(0.0);

                let resp = ui.allocate_rect(vp_rect, Sense::click_and_drag());

                let (vp_mat, _eye, _fov) = if self.gpu_enabled {
                    let (packet, vp_mat, eye, fov) = build_frame_packet(
                        self.current_project(),
                        phys_w,
                        phys_h,
                        self.view_mode,
                        self.editor_cam,
                        self.selected_id.as_deref(),
                        self.show_grid,
                        time,
                    );
                    self.last_tris = packet.triangles_estimate;
                    let cb = egui_wgpu::Callback::new_paint_callback(vp_rect, WinterGpuCallback { packet });
                    ui.painter().add(cb);
                    (vp_mat, eye, fov)
                } else {
                    let rw = (avail.x.clamp(320.0, 960.0) * 0.75) as u32;
                    let rh = (avail.y.clamp(220.0, 600.0) * 0.75) as u32;
                    let opts = RenderOptions {
                        width: rw,
                        height: rh,
                        view: self.view_mode,
                        editor_cam: self.editor_cam,
                        selected_id: self.selected_id.as_deref(),
                        gizmo_mode: self.gizmo_mode,
                        show_grid: self.show_grid,
                        show_gizmos: !self.playing && self.show_gizmos,
                        hud_lines: &hud,
                        particles: parts,
                        time,
                    };
                    let fb = render_project(self.current_project(), &opts);
                    self.last_tris = fb.triangles_drawn;
                    let img = ColorImage::from_rgba_unmultiplied([fb.width as usize, fb.height as usize], &fb.rgba);
                    let tex = self.viewport_tex.get_or_insert_with(|| {
                        ctx.load_texture("winter_viewport", img.clone(), TextureOptions::LINEAR)
                    });
                    tex.set(img, TextureOptions::LINEAR);
                    ui.painter().image(
                        tex.id(),
                        vp_rect,
                        egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    (Mat4::identity(), Vec3::ZERO, 55.0_f32.to_radians())
                };

                // Hardware-accelerated egui::Painter overlay for 2D nodes, textured sprites, emissive halos, particles, gizmos, & HUD
                if self.gpu_enabled {
                    let painter = ui.painter_at(vp_rect);
                    paint_gpu_overlays(
                        &painter,
                        vp_rect,
                        self.current_project(),
                        &vp_mat,
                        self.view_mode,
                        self.editor_cam,
                        self.selected_id.as_deref(),
                        self.gizmo_mode,
                        self.show_grid,
                        !self.playing && self.show_gizmos,
                        &hud,
                        parts,
                        &self.sprite_textures,
                        time,
                    );
                }

                if resp.clicked() && !self.playing {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let pick_opts = RenderOptions {
                            width: avail.x.max(64.0) as u32,
                            height: avail.y.max(64.0) as u32,
                            view: self.view_mode,
                            editor_cam: self.editor_cam,
                            selected_id: self.selected_id.as_deref(),
                            gizmo_mode: self.gizmo_mode,
                            show_grid: self.show_grid,
                            show_gizmos: true,
                            hud_lines: &[],
                            particles: &[],
                            time,
                        };
                        let px = pos.x - vp_rect.min.x;
                        let py = pos.y - vp_rect.min.y;
                        if let Some(hit_id) = pick_node_at(self.current_project(), &pick_opts, px, py) {
                            self.selected_id = Some(hit_id);
                        }
                    }
                }

                // Viewport Transform (Shift+Drag) or Orbit/Pan/Zoom
                if self.view_mode == RenderView::Editor {
                    let shift = ctx.input(|i| i.modifiers.shift);
                    if resp.dragged_by(egui::PointerButton::Primary) {
                        let d = resp.drag_delta();
                        if shift && !self.playing && self.gizmo_mode != GizmoMode::Select {
                            if let Some(sel_id) = self.selected_id.clone() {
                                let is_2d = self.edited_project.mode == DimensionMode::Mode2D;
                                let yaw = self.editor_cam.yaw_deg.to_radians();
                                if let Some(n) = self.edited_project.find_node_mut(&sel_id) {
                                    match self.gizmo_mode {
                                        GizmoMode::Move => {
                                            if is_2d || n.kind.is_2d() {
                                                n.position.x += d.x / self.editor_cam.zoom_2d;
                                                n.position.y += d.y / self.editor_cam.zoom_2d;
                                            } else {
                                                let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
                                                n.position = n.position.add(right.scale(d.x * 0.025));
                                                n.position.y -= d.y * 0.025;
                                            }
                                        }
                                        GizmoMode::Rotate => {
                                            n.rotation.y += d.x * 0.6;
                                            n.rotation.x += d.y * 0.6;
                                        }
                                        GizmoMode::Scale => {
                                            let f = (1.0 + (d.x - d.y) * 0.005).clamp(0.2, 5.0);
                                            n.scale = n.scale.scale(f);
                                        }
                                        GizmoMode::Select => {}
                                    }
                                }
                            }
                        } else if self.current_project().mode == DimensionMode::Mode2D {
                            self.editor_cam.pan_2d[0] -= d.x / self.editor_cam.zoom_2d;
                            self.editor_cam.pan_2d[1] -= d.y / self.editor_cam.zoom_2d;
                        } else {
                            self.editor_cam.yaw_deg -= d.x * 0.35;
                            self.editor_cam.pitch_deg = (self.editor_cam.pitch_deg + d.y * 0.35).clamp(-80.0, 85.0);
                        }
                    }
                    if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
                        let d = resp.drag_delta();
                        if self.current_project().mode == DimensionMode::Mode2D {
                            self.editor_cam.pan_2d[0] -= d.x / self.editor_cam.zoom_2d;
                            self.editor_cam.pan_2d[1] -= d.y / self.editor_cam.zoom_2d;
                        } else {
                            let yaw = self.editor_cam.yaw_deg.to_radians();
                            let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
                            self.editor_cam.target = self.editor_cam.target.add(right.scale(-d.x * 0.02));
                            self.editor_cam.target.y += d.y * 0.02;
                        }
                    }
                    if resp.hovered() {
                        let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
                        if scroll.abs() > 0.1 {
                            if self.current_project().mode == DimensionMode::Mode2D {
                                self.editor_cam.zoom_2d = (self.editor_cam.zoom_2d * (1.0 + scroll * 0.002)).clamp(0.2, 4.0);
                            } else {
                                self.editor_cam.distance = (self.editor_cam.distance * (1.0 - scroll * 0.002)).clamp(2.5, 65.0);
                            }
                        }
                    }
                }

                // Rect-Anchored Floating Toolbars (exact viewport bounds, never misaligned!)
                if !self.playing {
                    egui::Area::new(ui.scope_id().with("vp_tools_tl"))
                        .fixed_pos(vp_rect.left_top() + vec2(12.0, 12.0))
                        .show(&ctx, |ui| {
                            egui::Frame::new()
                                .fill(theme::glass())
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::same(3))
                                .stroke(Stroke::new(1.0, theme::BORDER_HI))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        if theme::icon_btn(ui, Icon::Select, self.gizmo_mode == GizmoMode::Select, None, "Orbit / Select (Q)").clicked() {
                                            self.gizmo_mode = GizmoMode::Select;
                                        }
                                        if theme::icon_btn(ui, Icon::Move, self.gizmo_mode == GizmoMode::Move, None, "Move (W · Shift+Drag)").clicked() {
                                            self.gizmo_mode = GizmoMode::Move;
                                        }
                                        if theme::icon_btn(ui, Icon::Rotate, self.gizmo_mode == GizmoMode::Rotate, None, "Rotate (E · Shift+Drag)").clicked() {
                                            self.gizmo_mode = GizmoMode::Rotate;
                                        }
                                        if theme::icon_btn(ui, Icon::Scale, self.gizmo_mode == GizmoMode::Scale, None, "Scale (R · Shift+Drag)").clicked() {
                                            self.gizmo_mode = GizmoMode::Scale;
                                        }
                                    });
                                });
                        });
                }

                egui::Area::new(ui.scope_id().with("vp_opts_tr"))
                    .fixed_pos(pos2((vp_rect.right() - 252.0).max(vp_rect.left() + 140.0), vp_rect.top() + 12.0))
                    .show(&ctx, |ui| {
                        egui::Frame::new()
                            .fill(theme::glass())
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(6, 3))
                            .stroke(Stroke::new(1.0, theme::BORDER_HI))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    if theme::seg_tab(ui, "Grid", self.show_grid) {
                                        self.show_grid = !self.show_grid;
                                    }
                                    if !self.playing {
                                        if theme::seg_tab(ui, "Shadows", self.edited_project.world.shadows_enabled) {
                                            self.edited_project.world.shadows_enabled = !self.edited_project.world.shadows_enabled;
                                        }
                                        if theme::seg_tab(ui, "Bloom", self.edited_project.world.bloom_enabled) {
                                            self.edited_project.world.bloom_enabled = !self.edited_project.world.bloom_enabled;
                                        }
                                        if theme::seg_tab(ui, "ACES", self.edited_project.world.aces_tonemap) {
                                            self.edited_project.world.aces_tonemap = !self.edited_project.world.aces_tonemap;
                                        }
                                    }
                                    if theme::seg_tab(ui, "Reset", false) {
                                        self.editor_cam = EditorCamera::default();
                                    }
                                });
                            });
                    });

                egui::Area::new(ui.scope_id().with("vp_info_bl"))
                    .fixed_pos(pos2(vp_rect.left() + 12.0, (vp_rect.bottom() - 32.0).max(vp_rect.top() + 50.0)))
                    .show(&ctx, |ui| {
                        egui::Frame::new()
                            .fill(theme::glass())
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(9, 4))
                            .stroke(Stroke::new(1.0, theme::BORDER))
                            .show(ui, |ui| {
                                let msg = if self.playing {
                                    format!("{:.0} FPS (GPU)  ·  WASD Move  ·  Space Action  ·  Esc Stop", self.last_fps)
                                } else {
                                    format!(
                                        "{}  ·  {}  ·  {} nodes  ·  {} tris  ·  Shift+Drag transforms  ·  Ctrl+K",
                                        if self.gpu_enabled { "GPU 4x MSAA" } else { "CPU" },
                                        self.current_project().mode.label(),
                                        self.current_project().nodes.len(),
                                        self.last_tris
                                    )
                                };
                                ui.label(RichText::new(msg).color(theme::MUTED).size(11.0));
                            });
                    });
            });

        if self.show_agents_modal {
            self.ui_agents_modal(&ctx);
        }
        if self.show_palette {
            self.ui_command_palette(&ctx);
        }
    }
}

fn icon_for_kind(k: NodeKind) -> Icon {
    match k {
        NodeKind::Mesh3D => Icon::Mesh3D,
        NodeKind::Light3D => Icon::Light,
        NodeKind::Camera3D | NodeKind::Camera2D => Icon::Camera,
        NodeKind::Rect2D | NodeKind::Sprite2D => Icon::Rect2D,
        NodeKind::Circle2D => Icon::Circle2D,
        NodeKind::Text2D => Icon::Text,
        NodeKind::Particles => Icon::Particles,
        NodeKind::AudioSource => Icon::Audio,
        NodeKind::Node3D | NodeKind::Node2D => Icon::Node,
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_gpu_overlays(
    p: &egui::Painter,
    vp_rect: egui::Rect,
    proj: &Project,
    vp_mat: &Mat4,
    view_mode: RenderView,
    editor_cam: EditorCamera,
    selected_id: Option<&str>,
    gizmo_mode: GizmoMode,
    show_grid: bool,
    show_gizmos: bool,
    hud_lines: &[String],
    particles: &[crate::physics::ParticleInstance],
    sprite_textures: &HashMap<String, TextureHandle>,
    time: f32,
) {
    let w = vp_rect.width();
    let h = vp_rect.height();

    let project_3d = |world: Vec3| -> Option<(egui::Pos2, f32)> {
        let clip = vp_mat.mul_vec4([world.x, world.y, world.z, 1.0]);
        if clip[3] <= 0.05 {
            return None;
        }
        let ndc_x = clip[0] / clip[3];
        let ndc_y = clip[1] / clip[3];
        let sx = vp_rect.left() + (ndc_x * 0.5 + 0.5) * w;
        let sy = vp_rect.top() + (0.5 - ndc_y * 0.5) * h;
        Some((pos2(sx, sy), clip[3]))
    };

    // 1. 3D Emissive Bloom Halos & Light/Camera Markers & Particles
    if proj.mode != DimensionMode::Mode2D {
        if proj.world.bloom_enabled {
            for n in &proj.nodes {
                if !proj.is_effectively_visible(&n.id) {
                    continue;
                }
                let is_pt = n.kind == NodeKind::Light3D && n.light_kind == LightKind::Point;
                if n.emissive < 0.25 && !is_pt {
                    continue;
                }
                if let Some((sp, depth)) = project_3d(proj.world_position(&n.id)) {
                    let [r, g, b, _] = n.color.to_u8();
                    let rad = (110.0 / depth.max(1.2)).clamp(10.0, 48.0);
                    p.circle_filled(sp, rad, Color32::from_rgba_unmultiplied(r, g, b, 28));
                    p.circle_filled(sp, rad * 0.55, Color32::from_rgba_unmultiplied(r, g, b, 46));
                }
            }
        }

        if show_gizmos {
            for n in &proj.nodes {
                if !proj.is_effectively_visible(&n.id) || !matches!(n.kind, NodeKind::Light3D | NodeKind::Camera3D) {
                    continue;
                }
                if let Some((sp, _)) = project_3d(proj.world_position(&n.id)) {
                    let col = if n.kind == NodeKind::Light3D { theme::WARN } else { theme::ICE };
                    p.circle_filled(sp, 4.5, col);
                    p.text(sp + vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, &n.name, egui::FontId::proportional(11.0), col);
                }
            }
        }

        for pt in particles {
            if pt.is_2d {
                continue;
            }
            let life = (1.0 - pt.age / pt.lifetime).clamp(0.0, 1.0);
            if let Some((sp, depth)) = project_3d(pt.pos) {
                let [r, g, b, _] = pt.color.to_u8();
                let rad = (18.0 / depth.max(0.6)).clamp(1.5, 8.0) * (0.4 + 0.6 * life);
                p.circle_filled(sp, rad, Color32::from_rgba_unmultiplied(r, g, b, (life * 220.0) as u8));
            }
        }

        if particles.is_empty() {
            for n in &proj.nodes {
                if !proj.is_effectively_visible(&n.id) || n.kind != NodeKind::Particles {
                    continue;
                }
                let wp = proj.world_position(&n.id);
                let [r, g, b, _] = n.color.to_u8();
                for i in 0..16 {
                    let phase = (time * 0.8 + i as f32 * 0.37).fract();
                    let ang = i as f32 * 2.39996 + time * 0.35;
                    let rad_ring = 0.25 + phase * n.scale.x.max(1.2);
                    let pos = Vec3::new(wp.x + ang.cos() * rad_ring, wp.y - phase * 2.4, wp.z + ang.sin() * rad_ring);
                    if let Some((sp, depth)) = project_3d(pos) {
                        let pr = (16.0 / depth.max(0.8)).clamp(1.2, 5.0);
                        p.circle_filled(sp, pr, Color32::from_rgba_unmultiplied(r, g, b, 175));
                    }
                }
            }
        }

        // Crisp Vector 3D Axis Gizmo
        if show_gizmos {
            if let Some(sel_id) = selected_id {
                if let Some(sel) = proj.find_node(sel_id) {
                    if !sel.kind.is_2d() {
                        let wp = proj.world_position(sel_id);
                        if let Some((orig, _)) = project_3d(wp) {
                            for (dir, col) in [
                                (Vec3::new(1.8, 0.0, 0.0), theme::AXIS_X),
                                (Vec3::new(0.0, 1.8, 0.0), theme::AXIS_Y),
                                (Vec3::new(0.0, 0.0, 1.8), theme::AXIS_Z),
                            ] {
                                if let Some((end, _)) = project_3d(wp.add(dir)) {
                                    p.line_segment([orig, end], Stroke::new(2.0, col));
                                    match gizmo_mode {
                                        GizmoMode::Scale => { p.rect_filled(egui::Rect::from_center_size(end, vec2(7.0, 7.0)), 1.5, col); }
                                        _ => { p.circle_filled(end, 4.0, col); }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Hardware-Accelerated 2D Layer
    let (cam_x, cam_y, zoom) = if view_mode == RenderView::GameCamera {
        if let Some(c) = proj.nodes.iter().find(|n| proj.is_effectively_visible(&n.id) && n.kind == NodeKind::Camera2D) {
            let wp = proj.world_position(&c.id);
            (wp.x, wp.y, c.zoom_2d.max(0.1))
        } else {
            (0.0, 0.0, 1.0)
        }
    } else if proj.mode == DimensionMode::Mode2D {
        (editor_cam.pan_2d[0], editor_cam.pan_2d[1], editor_cam.zoom_2d.max(0.1))
    } else {
        (0.0, 0.0, 1.0)
    };

    if show_grid && proj.world.show_grid && proj.mode == DimensionMode::Mode2D {
        let step = 48.0 * zoom;
        if step >= 12.0 {
            let ox = (w * 0.5 - cam_x * zoom).rem_euclid(step);
            let oy = (h * 0.5 - cam_y * zoom).rem_euclid(step);
            let col = Color32::from_rgba_unmultiplied(110, 140, 180, 32);
            let mut x = vp_rect.left() + ox;
            while x < vp_rect.right() {
                p.line_segment([pos2(x, vp_rect.top()), pos2(x, vp_rect.bottom())], Stroke::new(1.0, col));
                x += step;
            }
            let mut y = vp_rect.top() + oy;
            while y < vp_rect.bottom() {
                p.line_segment([pos2(vp_rect.left(), y), pos2(vp_rect.right(), y)], Stroke::new(1.0, col));
                y += step;
            }
        }
    }

    let to_2d = |wx: f32, wy: f32| pos2(vp_rect.center().x + (wx - cam_x) * zoom, vp_rect.center().y + (wy - cam_y) * zoom);
    for n in &proj.nodes {
        if !proj.is_effectively_visible(&n.id) || !n.kind.is_2d() {
            continue;
        }
        let wp = proj.world_position(&n.id);
        let sp = to_2d(wp.x, wp.y);
        let [r, g, b, a] = n.color.to_u8();
        let col = Color32::from_rgba_unmultiplied(r, g, b, a);
        let is_sel = show_gizmos && selected_id == Some(n.id.as_str());
        match n.kind {
            NodeKind::Rect2D | NodeKind::Sprite2D => {
                let sz = vec2(n.scale.x.abs().max(2.0) * zoom, n.scale.y.abs().max(2.0) * zoom);
                let rect = egui::Rect::from_center_size(sp, sz);
                if proj.world.shadows_enabled && n.cast_shadow {
                    p.rect_filled(rect.translate(vec2(3.0, 5.0)), n.corner_radius * zoom, Color32::from_rgba_unmultiplied(0, 0, 0, 72));
                }
                if n.emissive > 0.2 && proj.world.bloom_enabled {
                    p.rect_filled(rect.expand(6.0), (n.corner_radius + 6.0) * zoom, Color32::from_rgba_unmultiplied(r, g, b, 36));
                }
                if let Some(tex) = n.image_path.as_ref().and_then(|k| sprite_textures.get(k)) {
                    p.image(tex.id(), rect, egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), col);
                } else {
                    p.rect_filled(rect, n.corner_radius * zoom, col);
                }
                if is_sel {
                    p.rect_stroke(rect.expand(2.5), n.corner_radius * zoom, Stroke::new(1.5, theme::FROST), egui::StrokeKind::Outside);
                }
            }
            NodeKind::Circle2D => {
                let rad = (n.scale.x.abs().max(4.0) * 0.5) * zoom;
                if proj.world.shadows_enabled && n.cast_shadow {
                    p.circle_filled(sp + vec2(2.5, 4.0), rad, Color32::from_rgba_unmultiplied(0, 0, 0, 72));
                }
                if n.emissive > 0.2 && proj.world.bloom_enabled {
                    p.circle_filled(sp, rad * 1.65, Color32::from_rgba_unmultiplied(r, g, b, 38));
                }
                p.circle_filled(sp, rad, col);
                if is_sel {
                    p.circle_stroke(sp, rad + 3.0, Stroke::new(1.5, theme::FROST));
                }
            }
            NodeKind::Text2D => {
                p.text(sp, egui::Align2::LEFT_TOP, &n.text, egui::FontId::proportional(n.font_size * zoom), col);
            }
            NodeKind::Camera2D if show_gizmos => {
                let rect = egui::Rect::from_center_size(sp, vec2(320.0 * zoom, 180.0 * zoom));
                p.rect_stroke(rect, 3.0, Stroke::new(1.2, theme::ICE), egui::StrokeKind::Middle);
            }
            _ => {}
        }
    }

    for pt in particles {
        if !pt.is_2d {
            continue;
        }
        let life = (1.0 - pt.age / pt.lifetime).clamp(0.0, 1.0);
        let [r, g, b, _] = pt.color.to_u8();
        p.circle_filled(to_2d(pt.pos.x, pt.pos.y), pt.size * zoom * life, Color32::from_rgba_unmultiplied(r, g, b, (life * 220.0) as u8));
    }

    // 3. Crisp Runtime HUD
    if !hud_lines.is_empty() {
        let mut hy = vp_rect.top() + 52.0;
        for line in hud_lines {
            let bw = (line.len() as f32 * 7.1 + 22.0).min(w - 28.0);
            let rect = egui::Rect::from_min_size(pos2(vp_rect.left() + 14.0, hy), vec2(bw, 26.0));
            p.rect_filled(rect, 6.0, theme::glass());
            p.text(pos2(rect.left() + 11.0, rect.center().y), egui::Align2::LEFT_CENTER, line, egui::FontId::proportional(13.0), theme::TEXT);
            hy += 32.0;
        }
    }
}

fn build_tree_order(proj: &Project, query: &str) -> Vec<(String, String, NodeKind, bool, usize)> {
    let mut out = Vec::new();
    let mut visited = std::collections::HashSet::new();

    fn push_subtree(
        proj: &Project,
        parent_id: Option<&str>,
        depth: usize,
        query: &str,
        visited: &mut std::collections::HashSet<String>,
        out: &mut Vec<(String, String, NodeKind, bool, usize)>,
    ) {
        for n in &proj.nodes {
            let matches_parent = match parent_id {
                None => n.parent.as_deref().map(|p| proj.find_node(p).is_none()).unwrap_or(true),
                Some(pid) => n.parent.as_deref() == Some(pid),
            };
            if !matches_parent || !visited.insert(n.id.clone()) {
                continue;
            }
            if query.is_empty() || n.name.to_ascii_lowercase().contains(query) || n.id.contains(query) {
                out.push((n.id.clone(), n.name.clone(), n.kind, n.visible, depth));
            }
            push_subtree(proj, Some(&n.id), depth + 1, query, visited, out);
        }
    }

    push_subtree(proj, None, 0, query, &mut visited, &mut out);
    for n in &proj.nodes {
        if visited.insert(n.id.clone()) {
            out.push((n.id.clone(), n.name.clone(), n.kind, n.visible, 0));
        }
    }
    out
}

impl WinterStudio {
    fn ui_inspector(&mut self, ui: &mut egui::Ui) {
        let Some(sel_id) = self.selected_id.clone() else {
            theme::section_title(ui, "World Environment");
            theme::pro_slider(ui, "Gravity", &mut self.edited_project.world.gravity, -40.0..=0.0, -22.0);
            theme::pro_slider(ui, "Ambient", &mut self.edited_project.world.ambient_strength, 0.0..=1.0, 0.32);
            theme::pro_slider(ui, "Fog", &mut self.edited_project.world.fog_density, 0.0..=0.05, 0.011);
            theme::pro_checkbox(ui, &mut self.edited_project.world.shadows_enabled, "Directional Shadows");
            theme::pro_checkbox(ui, &mut self.edited_project.world.bloom_enabled, "Emissive Bloom");
            theme::pro_checkbox(ui, &mut self.edited_project.world.aces_tonemap, "ACES Filmic Tone Mapping");
            theme::pro_checkbox(ui, &mut self.edited_project.world.show_stars, "Night Sky Stars");
            return;
        };

        let disabled = self.playing;
        let script_exports: Vec<(String, f64)> = self
            .edited_project
            .find_node(&sel_id)
            .and_then(|n| n.script.as_ref())
            .and_then(|k| self.edited_project.scripts.get(k))
            .map(|src| extract_exports(src))
            .unwrap_or_default();

        let mut open_in_modeler: Option<SceneNode> = None;
        let mut open_in_painter: Option<String> = None;

        let Some(node) = self.edited_project.find_node_mut(&sel_id) else {
            return;
        };

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_enabled_ui(!disabled, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    icons::paint(ui.painter(), r.center(), 13.0, icon_for_kind(node.kind), theme::FROST);
                    ui.add(egui::TextEdit::singleline(&mut node.name).desired_width(f32::INFINITY));
                });
                ui.horizontal(|ui| {
                    theme::pro_checkbox(ui, &mut node.visible, "Visible");
                    if node.kind == NodeKind::Mesh3D || node.kind.is_2d() {
                        theme::pro_checkbox(ui, &mut node.cast_shadow, "Shadow");
                    }
                });

                ui.separator();
                theme::section_title(ui, "Transform");
                theme::axis_vec3(ui, "Position", &mut node.position, 0.1);
                theme::axis_vec3(ui, "Rotation", &mut node.rotation, 1.0);
                theme::axis_vec3(ui, "Scale", &mut node.scale, 0.05);

                ui.separator();
                theme::section_title(ui, "Appearance");
                let mut rgba = node.color.to_u8();
                ui.horizontal(|ui| {
                    ui.allocate_ui(vec2(72.0, 18.0), |ui| {
                        ui.label(RichText::new("Color").size(11.5).color(theme::MUTED));
                    });
                    if ui.color_edit_button_srgba_unmultiplied(&mut rgba).changed() {
                        node.color = Color::from_u8(rgba[0], rgba[1], rgba[2], rgba[3]);
                    }
                    ui.label(RichText::new(node.color.to_hex()).monospace().size(11.0).color(theme::MUTED2));
                });

                if node.kind == NodeKind::Mesh3D {
                    ui.horizontal(|ui| {
                        ui.allocate_ui(vec2(72.0, 18.0), |ui| {
                            ui.label(RichText::new("Mesh").size(11.5).color(theme::MUTED));
                        });
                        egui::ComboBox::from_id_salt("mesh_shape")
                            .selected_text(format!("{:?}", node.mesh))
                            .show_ui(ui, |ui| {
                                for m in MeshShape::ALL {
                                    ui.selectable_value(&mut node.mesh, m, format!("{m:?}"));
                                }
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.allocate_ui(vec2(72.0, 18.0), |ui| {
                            ui.label(RichText::new("Pattern").size(11.5).color(theme::MUTED));
                        });
                        egui::ComboBox::from_id_salt("mat_pattern")
                            .selected_text(format!("{:?}", node.pattern))
                            .show_ui(ui, |ui| {
                                for p in MaterialPattern::ALL {
                                    ui.selectable_value(&mut node.pattern, p, format!("{p:?}"));
                                }
                            });
                    });
                    theme::pro_slider(ui, "Emissive", &mut node.emissive, 0.0..=1.5, 0.0);
                    theme::pro_slider(ui, "Metallic", &mut node.metallic, 0.0..=1.0, 0.15);
                    theme::pro_slider(ui, "Roughness", &mut node.roughness, 0.05..=1.0, 0.45);
                    theme::pro_checkbox(ui, &mut node.wireframe, "Wireframe");
                    ui.add_space(4.0);
                    if theme::soft_btn(ui, "Edit Mesh in Model 3D Studio").clicked() {
                        open_in_modeler = Some(node.clone());
                    }

                    if node.mesh == MeshShape::Terrain {
                        ui.separator();
                        theme::section_title(ui, "Terrain Heightmap");
                        theme::pro_slider(ui, "Amplitude", &mut node.terrain_height, 0.2..=6.0, 2.2);
                        let mut sd = node.terrain_subdiv as f32;
                        if theme::pro_slider(ui, "Detail", &mut sd, 8.0..=32.0, 18.0) {
                            node.terrain_subdiv = sd.round() as u32;
                        }
                        ui.horizontal(|ui| {
                            ui.allocate_ui(vec2(72.0, 18.0), |ui| {
                                ui.label(RichText::new("Seed").size(11.5).color(theme::MUTED));
                            });
                            ui.add(egui::DragValue::new(&mut node.terrain_seed).speed(1.0));
                        });
                    }
                }

                if node.kind == NodeKind::Sprite2D {
                    let mut ip = node.image_path.clone().unwrap_or_default();
                    ui.horizontal(|ui| {
                        ui.allocate_ui(vec2(72.0, 18.0), |ui| {
                            ui.label(RichText::new("Image").size(11.5).color(theme::MUTED));
                        });
                        if ui.add(egui::TextEdit::singleline(&mut ip).hint_text("assets/sprites/hero.png").desired_width(f32::INFINITY)).changed() {
                            node.image_path = if ip.trim().is_empty() { None } else { Some(ip) };
                        }
                    });
                    if theme::soft_btn(ui, "Edit in Draw 2D Studio").clicked() {
                        open_in_painter = Some(node.image_path.clone().unwrap_or_default());
                    }
                }

                if node.kind == NodeKind::Text2D {
                    ui.text_edit_singleline(&mut node.text);
                    theme::pro_slider(ui, "Font Size", &mut node.font_size, 10.0..=64.0, 22.0);
                }

                if node.kind == NodeKind::Light3D {
                    theme::seg_group(ui, |ui| {
                        if theme::seg_tab(ui, "Directional", node.light_kind == LightKind::Directional) {
                            node.light_kind = LightKind::Directional;
                        }
                        if theme::seg_tab(ui, "Point", node.light_kind == LightKind::Point) {
                            node.light_kind = LightKind::Point;
                        }
                    });
                    theme::pro_slider(ui, "Intensity", &mut node.light_intensity, 0.0..=3.0, 1.25);
                    if node.light_kind == LightKind::Point {
                        theme::pro_slider(ui, "Range", &mut node.light_range, 2.0..=40.0, 18.0);
                    }
                }

                if node.kind == NodeKind::Camera3D {
                    theme::pro_slider(ui, "FOV", &mut node.fov_deg, 30.0..=100.0, 55.0);
                }

                ui.separator();
                theme::section_title(ui, "Physics");
                theme::pro_checkbox(ui, &mut node.physics.enabled, "Simulate Physics");
                if node.physics.enabled {
                    theme::pro_checkbox(ui, &mut node.physics.is_static, "Static Collider");
                    if !node.physics.is_static {
                        theme::pro_slider(ui, "Gravity ×", &mut node.physics.gravity_scale, 0.0..=3.0, 1.0);
                        theme::pro_slider(ui, "Bounce", &mut node.physics.restitution, 0.0..=1.0, 0.12);
                    }
                }

                ui.separator();
                theme::section_title(ui, "WinterScript");
                let mut sc = node.script.clone().unwrap_or_default();
                if ui.add(egui::TextEdit::singleline(&mut sc).hint_text("scripts/player.ws").desired_width(f32::INFINITY)).changed() {
                    node.script = if sc.trim().is_empty() { None } else { Some(sc) };
                }
                if !script_exports.is_empty() {
                    ui.add_space(4.0);
                    for (var_name, default_val) in script_exports {
                        let cur = *node.script_vars.get(&var_name).unwrap_or(&default_val) as f32;
                        let mut f = cur;
                        let hi = (default_val.abs() as f32 * 3.0).max(20.0);
                        if theme::pro_slider(ui, &var_name, &mut f, 0.0..=hi, default_val as f32) {
                            node.script_vars.insert(var_name, f as f64);
                        }
                    }
                }
            });
        });

        if let Some(n) = open_in_modeler {
            self.modeler.load_from_scene_node(&n);
            self.workspace = Workspace::Model3D;
        }
        if let Some(rel) = open_in_painter {
            if !rel.is_empty() {
                let p = self.project_dir.join(&rel);
                let _ = self.painter.import_image(&p);
            }
            self.workspace = Workspace::Draw2D;
        }
    }

    fn ui_script_editor(&mut self, ui: &mut egui::Ui) {
        let keys: Vec<String> = self.edited_project.scripts.keys().cloned().collect();
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("script_picker")
                .selected_text(if self.active_script_key.is_empty() { "Select script" } else { &self.active_script_key })
                .show_ui(ui, |ui| {
                    for k in &keys {
                        ui.selectable_value(&mut self.active_script_key, k.clone(), k);
                    }
                });
            if theme::soft_btn(ui, "+ New").clicked() {
                let k = format!("scripts/script_{}.ws", keys.len() + 1);
                self.edited_project.scripts.insert(
                    k.clone(),
                    "// WinterScript 2.0\n@export speed = 6.0\n\nfn on_ready() {\n}\n\nfn on_update(dt) {\n}\n".into(),
                );
                self.active_script_key = k;
            }
        });
        ui.add_space(4.0);

        if let Some(code) = self.edited_project.scripts.get_mut(&self.active_script_key) {
            match compile_script(code) {
                Ok(_) => {
                    ui.label(RichText::new("Valid WinterScript 2.0").color(theme::OK_GREEN).size(11.0));
                }
                Err(d) => {
                    ui.label(
                        RichText::new(format!("Line {}:{} — {}", d.line, d.col, d.message))
                            .color(theme::DANGER)
                            .size(11.0),
                    );
                }
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(code)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY)
                        .desired_rows(26),
                );
            });
        } else {
            ui.label(RichText::new("No script selected.").color(theme::MUTED));
        }
    }

    fn ui_memory_editor(&mut self, ui: &mut egui::Ui) {
        theme::section_title(ui, ".winter/GameSoul.md");
        ui.add(egui::TextEdit::multiline(&mut self.memory_soul).desired_width(f32::INFINITY).desired_rows(8));
        theme::section_title(ui, ".winter/build-plan.md");
        ui.add(egui::TextEdit::multiline(&mut self.memory_plan).desired_width(f32::INFINITY).desired_rows(8));
        ui.add_space(6.0);
        if theme::primary_btn(ui, "Save .winter Memory").clicked() {
            let _ = memory::write_memory_file(&self.project_dir, "soul", &self.memory_soul);
            let _ = memory::write_memory_file(&self.project_dir, "plan", &self.memory_plan);
            self.set_toast("Saved .winter memory");
        }
    }

    fn ui_prefabs_and_audio(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("3D & 2D PREFABS").strong().size(10.0).color(theme::MUTED2));
                ui.horizontal_wrapped(|ui| {
                    for (lbl, key) in [
                        ("Terrain", "terrain"),
                        ("Pine Tree", "tree"),
                        ("Ice Ramp", "ramp"),
                        ("Archway", "arch"),
                        ("Stairs", "stairs"),
                        ("Boulder", "rock"),
                        ("Point Light", "point_light"),
                        ("Particles", "particles"),
                        ("Rect 2D", "rect2d"),
                        ("Circle 2D", "circle2d"),
                    ] {
                        if theme::soft_btn(ui, lbl).clicked() && !self.playing {
                            self.spawn_prefab(key);
                        }
                    }
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.label(RichText::new("PROCEDURAL SFX SYNTH (CLICK TO AUDITION)").strong().size(10.0).color(theme::MUTED2));
                ui.horizontal_wrapped(|ui| {
                    for preset in SFX_PRESETS {
                        if theme::soft_btn(ui, preset).clicked() {
                            sfx::play_async(preset);
                            self.set_toast(format!("Played SFX: {preset}"));
                        }
                    }
                });
            });
        });
    }

    fn ui_console(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
            if let Some(ref rt) = self.runtime {
                for entry in &rt.console {
                    let c = if entry.level == "error" { theme::DANGER } else { theme::MUTED };
                    ui.label(RichText::new(format!("[{:.2}s] {}", entry.time, entry.message)).color(c).monospace().size(11.5));
                }
            } else {
                ui.label(RichText::new("Press Play (F5) to inspect live WinterScript console logs.").color(theme::MUTED2).size(11.5));
            }
        });
    }

    fn ui_scenes(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for name in self.edited_project.list_scenes() {
                let active = name == self.edited_project.active_scene;
                if theme::seg_tab(ui, &name, active) && !active && !self.playing {
                    self.push_undo();
                    if self.edited_project.switch_scene(&name).is_ok() {
                        self.selected_id = self.edited_project.nodes.first().map(|n| n.id.clone());
                        self.set_toast(format!("Switched to scene `{name}`"));
                    }
                }
            }
            ui.separator();
            ui.add(egui::TextEdit::singleline(&mut self.new_scene_name).hint_text("level_2").desired_width(110.0));
            if theme::soft_btn(ui, "+ Create Scene").clicked() && !self.new_scene_name.trim().is_empty() && !self.playing {
                self.push_undo();
                let name = self.new_scene_name.trim().to_string();
                let (tpl, _) = templates::build_template("blank", Some(&name));
                match self.edited_project.create_scene(&name, tpl.nodes) {
                    Ok(()) => {
                        let _ = self.edited_project.switch_scene(&name);
                        self.selected_id = self.edited_project.nodes.first().map(|n| n.id.clone());
                        self.new_scene_name.clear();
                        self.set_toast(format!("Created scene `{name}`"));
                    }
                    Err(e) => self.set_toast(e),
                }
            }
        });
    }

    fn ui_agent_feed(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
            if self.agent_feed.is_empty() {
                ui.label(
                    RichText::new("No live MCP edits yet. Connect Claude Code, Codex, Cursor, or Antigravity via Agents.")
                        .color(theme::MUTED2)
                        .size(11.5),
                );
            } else {
                for line in &self.agent_feed {
                    ui.label(RichText::new(line).monospace().color(theme::FROST).size(11.5));
                }
            }
        });
    }

    fn ui_agents_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_agents_modal;
        egui::Window::new("Connect Coding Agents")
            .open(&mut open)
            .resizable(true)
            .default_width(540.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Frictionless one-setup MCP connector in pure Rust — works with all 18 mainstream agents.")
                        .color(theme::MUTED)
                        .size(12.0),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if theme::primary_btn(ui, "Connect All Detected").clicked() {
                        let res = connect::connect_all_detected(false);
                        let ok_n = res.iter().filter(|(_, r)| r.is_ok()).count();
                        self.agents_status = format!("Connected {ok_n} coding agent(s) to `winter mcp`.");
                    }
                    if theme::soft_btn(ui, "Copy `winter setup all`").clicked() {
                        ctx.copy_text("winter setup all --yes".into());
                        self.agents_status = "Copied `winter setup all --yes`".into();
                    }
                });
                if !self.agents_status.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(&self.agents_status).color(theme::OK_GREEN).size(11.5));
                }
                ui.separator();

                egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    for &kind in &FEATURED_AGENTS {
                        self.agent_row(ui, ctx, kind);
                    }
                    ui.add_space(4.0);
                    let more_lbl = if self.show_all_agents { "Hide additional agents" } else { "Show 12 more coding agents" };
                    if theme::soft_btn(ui, more_lbl).clicked() {
                        self.show_all_agents = !self.show_all_agents;
                    }
                    if self.show_all_agents {
                        ui.add_space(4.0);
                        for &kind in &AgentKind::ALL {
                            if !FEATURED_AGENTS.contains(&kind) {
                                self.agent_row(ui, ctx, kind);
                            }
                        }
                    }
                });
            });
        self.show_agents_modal = open;
    }

    fn agent_row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, kind: AgentKind) {
        let connected = connect::is_connected(kind);
        let detected = connect::is_detected(kind);
        egui::Frame::NONE
            .fill(theme::BG2)
            .corner_radius(CornerRadius::same(7))
            .inner_margin(egui::Margin::symmetric(10, 7))
            .stroke(Stroke::new(1.0, if connected { theme::OK_GREEN } else { theme::BORDER }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(kind.name()).strong().size(12.5));
                            if connected {
                                ui.label(RichText::new("Connected").color(theme::OK_GREEN).size(10.5));
                            } else if detected {
                                ui.label(RichText::new("Detected").color(theme::FROST).size(10.5));
                            }
                        });
                        ui.label(RichText::new(kind.subtitle()).color(theme::MUTED).size(11.0));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if connected {
                            if theme::soft_btn(ui, "Disconnect").clicked() {
                                match connect::disconnect(kind) {
                                    Ok(m) | Err(m) => self.agents_status = m,
                                }
                            }
                        } else if theme::primary_btn(ui, "Connect").clicked() {
                            match connect::connect(kind, None, false) {
                                Ok(m) | Err(m) => self.agents_status = m,
                            }
                        }
                        if theme::soft_btn(ui, "Copy CLI").clicked() {
                            ctx.copy_text(connect::copy_snippet(kind));
                            self.agents_status = format!("Copied setup command for {}", kind.name());
                        }
                    });
                });
            });
        ui.add_space(4.0);
    }

    fn ui_command_palette(&mut self, ctx: &egui::Context) {
        let mut open = self.show_palette;
        egui::Window::new("Command Palette")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, vec2(0.0, 72.0))
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.palette_query)
                        .hint_text("Type a command (terrain, export, play, agents, tree...)")
                        .desired_width(f32::INFINITY),
                );
                ui.separator();
                let q = self.palette_query.to_ascii_lowercase();
                let actions = [
                    ("Open 3D Modeling & Sculpting Studio", "ws_model"),
                    ("Open 2D Illustration & Sprite Studio", "ws_draw"),
                    ("Switch to Scene Editor", "ws_scene"),
                    ("Import 3D Model (.obj, .stl, .glb, .gltf)...", "import_3d"),
                    ("Import 2D Image (.png, .jpg, .bmp, .webp)...", "import_2d"),
                    ("Play / Stop Simulation", "play"),
                    ("Export Playable HTML5 Web Game", "export"),
                    ("Connect AI Coding Agents", "agents"),
                    ("Add Procedural Alpine Terrain", "terrain"),
                    ("Add Stylized Pine Tree", "tree"),
                    ("Add Ice Ramp (Wedge)", "ramp"),
                    ("Add Frost Archway", "arch"),
                    ("Add Point Light", "point_light"),
                    ("Focus Camera on Selected Node", "focus"),
                    ("Save Project (winter.toml)", "save"),
                ];
                for (label, cmd) in actions {
                    if !q.is_empty() && !label.to_ascii_lowercase().contains(&q) && !cmd.contains(&q) {
                        continue;
                    }
                    if theme::soft_btn(ui, label).clicked() {
                        match cmd {
                            "ws_model" => self.workspace = Workspace::Model3D,
                            "ws_draw" => self.workspace = Workspace::Draw2D,
                            "ws_scene" => self.workspace = Workspace::Scene,
                            "import_3d" => self.import_3d_dialog(),
                            "import_2d" => self.import_2d_dialog(),
                            "play" => if self.playing { self.stop_play(); } else { self.start_play(); },
                            "export" => self.export_web(),
                            "agents" => self.show_agents_modal = true,
                            "focus" => self.focus_selected(),
                            "save" => self.save_disk(),
                            other => self.spawn_prefab(other),
                        }
                        open = false;
                    }
                }
            });
        self.show_palette = open;
    }
}
