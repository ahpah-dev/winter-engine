//! Minimalist Winter Studio desktop workspace (pure-Rust egui + 2D/3D viewport + 1-click agent connector).
use crate::connect::{self, AgentKind};
use crate::ipc::{self, ConsoleEntryDto, IpcRequest, IpcResponse, StudioIpcHandle};
use crate::math::Vec3;
use crate::memory;
use crate::physics::WorldRuntime;
use crate::render::{encode_base64, render_project, EditorCamera, RenderOptions, RenderView};
use crate::scene::{DimensionMode, LightKind, MeshShape, NodeKind, Project, SceneNode};
use crate::script::compile_script;
use crate::studio::theme;
use crate::templates::{self, TEMPLATES};
use eframe::egui::{self, ColorImage, CornerRadius, Key, RichText, Stroke, TextureHandle, TextureOptions};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RightTab {
    Inspector,
    Script,
    Memory,
}

pub struct WinterStudio {
    project_dir: PathBuf,
    edited_project: Project,
    runtime: Option<WorldRuntime>,
    playing: bool,
    paused: bool,
    selected_id: Option<String>,
    search_query: String,
    right_tab: RightTab,
    active_script_key: String,
    memory_soul: String,
    memory_plan: String,
    editor_cam: EditorCamera,
    view_mode: RenderView,
    show_grid: bool,
    show_console: bool,
    show_agents_modal: bool,
    agents_status: String,
    toast: Option<(String, Instant)>,
    viewport_tex: Option<TextureHandle>,
    last_frame_time: Instant,
    ipc_handle: Option<StudioIpcHandle>,
}

impl WinterStudio {
    pub fn new(project_dir: PathBuf) -> Self {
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
            edited_project,
            runtime: None,
            playing: false,
            paused: false,
            selected_id,
            search_query: String::new(),
            right_tab: RightTab::Inspector,
            active_script_key,
            memory_soul: mem.game_soul,
            memory_plan: mem.build_plan,
            editor_cam: EditorCamera::default(),
            view_mode: RenderView::Editor,
            show_grid: true,
            show_console: false,
            show_agents_modal: false,
            agents_status: String::new(),
            toast: None,
            viewport_tex: None,
            last_frame_time: Instant::now(),
            ipc_handle,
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
                self.edited_project = project;
                if self.playing {
                    self.start_play();
                }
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
                let time = self.runtime.as_ref().map(|r| r.time).unwrap_or(0.0);
                let fb = render_project(
                    self.current_project(),
                    &RenderOptions {
                        width: 800,
                        height: 450,
                        view,
                        editor_cam: self.editor_cam,
                        selected_id: self.selected_id.as_deref(),
                        show_grid: target != "game" && self.show_grid,
                        show_gizmos: target == "viewport",
                        hud_lines: &hud,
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
            (Key::Escape, "escape"),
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

        let now = Instant::now();
        let dt = now.duration_since(self.last_frame_time).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame_time = now;

        if self.playing && !self.paused {
            self.sync_play_input(&ctx);
            if let Some(ref mut rt) = self.runtime {
                rt.step(dt);
            }
            ctx.request_repaint();
        } else if self.ipc_handle.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }

        // Top minimalist bar
        egui::Panel::top("top_bar")
            .exact_size(44.0)
            .frame(egui::Frame::NONE.fill(theme::BG1).inner_margin(egui::Margin::symmetric(12, 6)).stroke(Stroke::new(1.0, theme::BORDER)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new("❄ WINTER").strong().size(15.0).color(theme::FROST));
                    ui.add_space(6.0);
                    ui.label(RichText::new(&self.edited_project.name).color(theme::TEXT).size(13.0));

                    // Dimension badge
                    let mode_label = self.edited_project.mode.label();
                    if ui.selectable_label(false, RichText::new(mode_label).color(theme::ICE).size(11.5)).clicked() && !self.playing {
                        self.edited_project.mode = match self.edited_project.mode {
                            DimensionMode::Mode3D => DimensionMode::Mode2D,
                            DimensionMode::Mode2D => DimensionMode::Hybrid,
                            DimensionMode::Hybrid => DimensionMode::Mode3D,
                        };
                    }

                    ui.separator();

                    // Play / Pause / Stop / Step
                    if !self.playing {
                        if ui.button(RichText::new("▶ Play").color(theme::OK_GREEN)).clicked() {
                            self.start_play();
                        }
                    } else {
                        let pause_lbl = if self.paused { "▶ Resume" } else { "⏸ Pause" };
                        if ui.button(RichText::new(pause_lbl).color(theme::WARN)).clicked() {
                            self.paused = !self.paused;
                        }
                        if ui.button(RichText::new("⏹ Stop").color(theme::DANGER)).clicked() {
                            self.stop_play();
                        }
                    }
                    if ui.button("⏭ Step").clicked() {
                        if self.runtime.is_none() {
                            self.runtime = Some(WorldRuntime::new(self.edited_project.clone()));
                            self.playing = true;
                            self.paused = true;
                        }
                        if let Some(ref mut rt) = self.runtime {
                            rt.step(1.0 / 60.0);
                        }
                    }

                    ui.separator();

                    // View & Grid toggles
                    let cam_lbl = if self.view_mode == RenderView::GameCamera { "📷 Game Cam" } else { "🎥 Editor" };
                    if ui.selectable_label(self.view_mode == RenderView::GameCamera, cam_lbl).clicked() {
                        self.view_mode = if self.view_mode == RenderView::Editor {
                            RenderView::GameCamera
                        } else {
                            RenderView::Editor
                        };
                    }
                    ui.toggle_value(&mut self.show_grid, "Grid").on_hover_text("Toggle viewport grid");

                    // Template switcher
                    ui.menu_button("Templates ▾", |ui| {
                        for tpl in TEMPLATES {
                            if ui.button(format!("{} — {}", tpl.title, tpl.mode.label())).clicked() {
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

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let connected_n = AgentKind::ALL.iter().filter(|&&k| connect::is_connected(k)).count();
                        let agent_btn = egui::Button::new(
                            RichText::new(format!("⚡ Agents ({connected_n})")).color(theme::FROST),
                        )
                        .fill(theme::ICE_FILL)
                        .stroke(Stroke::new(1.0, theme::ICE));
                        if ui.add(agent_btn).clicked() {
                            self.show_agents_modal = !self.show_agents_modal;
                        }
                        if ui.button("Save").clicked() {
                            self.save_disk();
                        }
                        if ui.button("📸 Shot").clicked() {
                            let hud: Vec<String> = self.runtime.as_ref().map(|r| r.hud_lines.clone()).unwrap_or_default();
                            let t = self.runtime.as_ref().map(|r| r.time).unwrap_or(0.0);
                            let fb = render_project(
                                self.current_project(),
                                &RenderOptions {
                                    width: 960,
                                    height: 540,
                                    view: self.view_mode,
                                    editor_cam: self.editor_cam,
                                    selected_id: self.selected_id.as_deref(),
                                    show_grid: self.show_grid,
                                    show_gizmos: !self.playing,
                                    hud_lines: &hud,
                                    time: t,
                                },
                            );
                            let out = self.project_dir.join(".winter").join("studio-shot.png");
                            if fb.save_png(&out).is_ok() {
                                self.set_toast(format!("Saved {}", out.display()));
                            }
                        }
                        if let Some((ref msg, when)) = self.toast {
                            if when.elapsed().as_secs_f32() < 3.5 {
                                ui.label(RichText::new(msg).color(theme::FROST).size(12.0));
                            }
                        }
                    });
                });
            });

        // Bottom status / collapsible console
        let console_h = if self.show_console { 155.0 } else { 26.0 };
        egui::Panel::bottom("console_bar")
            .exact_size(console_h)
            .frame(egui::Frame::NONE.fill(theme::BG1).inner_margin(egui::Margin::symmetric(12, 4)).stroke(Stroke::new(1.0, theme::BORDER)))
            .show(ui, |ui| {
                let err_count = self.runtime.as_ref().map(|r| r.errors.len()).unwrap_or(0);
                let log_count = self.runtime.as_ref().map(|r| r.console.len()).unwrap_or(0);
                ui.horizontal(|ui| {
                    let toggle_lbl = if self.show_console { "▾ Console" } else { "▸ Console" };
                    if ui.selectable_label(self.show_console, format!("{toggle_lbl} ({log_count})")).clicked() {
                        self.show_console = !self.show_console;
                    }
                    if err_count > 0 {
                        ui.label(RichText::new(format!("● {err_count} errors")).color(theme::DANGER).size(11.5));
                    } else {
                        ui.label(RichText::new("● Ready").color(theme::OK_GREEN).size(11.5));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(ref h) = self.ipc_handle {
                            ui.label(RichText::new(format!("MCP IPC :{}", h.port)).color(theme::MUTED2).size(11.0));
                        }
                        if self.show_console && ui.small_button("Clear").clicked() {
                            if let Some(ref mut rt) = self.runtime {
                                rt.console.clear();
                                rt.errors.clear();
                            }
                        }
                    });
                });
                if self.show_console {
                    ui.separator();
                    egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                        if let Some(ref rt) = self.runtime {
                            for entry in &rt.console {
                                let c = if entry.level == "error" { theme::DANGER } else { theme::MUTED };
                                ui.label(RichText::new(format!("[{:.2}s] {}", entry.time, entry.message)).color(c).monospace().size(11.5));
                            }
                        } else {
                            ui.label(RichText::new("Press ▶ Play to see live WinterScript logs and diagnostics.").color(theme::MUTED2).size(11.5));
                        }
                    });
                }
            });

        // Left Scene Tree
        egui::Panel::left("scene_tree")
            .default_size(225.0)
            .min_size(180.0)
            .frame(egui::Frame::NONE.fill(theme::BG1).inner_margin(10.0).stroke(Stroke::new(1.0, theme::BORDER)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("SCENE").strong().size(11.5).color(theme::MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.playing {
                            ui.menu_button("+ Add", |ui| {
                                for kind in NodeKind::ALL {
                                    if ui.button(format!("[{}] {:?}", kind.short_tag(), kind)).clicked() {
                                        let base = format!("{:?}", kind);
                                        let id = self.edited_project.unique_id(&base);
                                        let mut node = SceneNode::new(id.clone(), kind);
                                        node.id = id.clone();
                                        self.edited_project.nodes.push(node);
                                        self.selected_id = Some(id);
                                        ui.close();
                                    }
                                }
                            });
                        }
                    });
                });
                ui.add_space(6.0);
                ui.add(egui::TextEdit::singleline(&mut self.search_query).hint_text("Filter nodes..."));
                ui.add_space(6.0);

                let q = self.search_query.to_ascii_lowercase();
                let mut remove_id: Option<String> = None;
                let mut toggle_vis: Option<String> = None;
                let nodes_snapshot: Vec<(String, String, &'static str, bool)> = self
                    .current_project()
                    .nodes
                    .iter()
                    .filter(|n| q.is_empty() || n.name.to_ascii_lowercase().contains(&q) || n.id.contains(&q))
                    .map(|n| (n.id.clone(), n.name.clone(), n.kind.short_tag(), n.visible))
                    .collect();

                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (id, name, tag, vis) in nodes_snapshot {
                        let is_sel = self.selected_id.as_deref() == Some(id.as_str());
                        ui.horizontal(|ui| {
                            let tag_col = if is_sel { theme::FROST } else { theme::MUTED2 };
                            ui.label(RichText::new(tag).monospace().size(10.0).color(tag_col));
                            if ui.selectable_label(is_sel, &name).clicked() {
                                self.selected_id = Some(id.clone());
                            }
                            if !self.playing {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("×").clicked() {
                                        remove_id = Some(id.clone());
                                    }
                                    let eye = if vis { "👁" } else { "·" };
                                    if ui.small_button(eye).clicked() {
                                        toggle_vis = Some(id.clone());
                                    }
                                });
                            }
                        });
                    }
                });

                if let Some(id) = toggle_vis {
                    if let Some(n) = self.edited_project.find_node_mut(&id) {
                        n.visible = !n.visible;
                    }
                }
                if let Some(id) = remove_id {
                    self.edited_project.nodes.retain(|n| n.id != id);
                    if self.selected_id.as_deref() == Some(id.as_str()) {
                        self.selected_id = self.edited_project.nodes.first().map(|n| n.id.clone());
                    }
                }
            });

        // Right Inspector / Script / Memory
        egui::Panel::right("right_panel")
            .default_size(295.0)
            .min_size(240.0)
            .frame(egui::Frame::NONE.fill(theme::BG1).inner_margin(10.0).stroke(Stroke::new(1.0, theme::BORDER)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.right_tab, RightTab::Inspector, "Inspector");
                    ui.selectable_value(&mut self.right_tab, RightTab::Script, "Script");
                    ui.selectable_value(&mut self.right_tab, RightTab::Memory, ".winter");
                });
                ui.separator();

                match self.right_tab {
                    RightTab::Inspector => self.ui_inspector(ui),
                    RightTab::Script => self.ui_script_editor(ui),
                    RightTab::Memory => self.ui_memory_editor(ui),
                }
            });

        // Center 2D/3D Viewport
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BG_STAGE).inner_margin(0.0))
            .show(ui, |ui| {
                let avail = ui.available_size();
                let rw = (avail.x.clamp(320.0, 1120.0) * 0.85) as u32;
                let rh = (avail.y.clamp(220.0, 720.0) * 0.85) as u32;

                let hud: Vec<String> = self.runtime.as_ref().map(|r| r.hud_lines.clone()).unwrap_or_default();
                let time = self.runtime.as_ref().map(|r| r.time).unwrap_or(0.0);
                let fb = render_project(
                    self.current_project(),
                    &RenderOptions {
                        width: rw,
                        height: rh,
                        view: self.view_mode,
                        editor_cam: self.editor_cam,
                        selected_id: self.selected_id.as_deref(),
                        show_grid: self.show_grid,
                        show_gizmos: !self.playing,
                        hud_lines: &hud,
                        time,
                    },
                );

                let img = ColorImage::from_rgba_unmultiplied([fb.width as usize, fb.height as usize], &fb.rgba);
                let tex = self.viewport_tex.get_or_insert_with(|| {
                    ctx.load_texture("winter_viewport", img.clone(), TextureOptions::LINEAR)
                });
                tex.set(img, TextureOptions::LINEAR);

                let resp = ui.add(
                    egui::Image::new((tex.id(), avail)).sense(egui::Sense::click_and_drag()),
                );

                // Orbit / Pan / Zoom in Editor mode
                if self.view_mode == RenderView::Editor {
                    if resp.dragged_by(egui::PointerButton::Primary) {
                        let d = resp.drag_delta();
                        if self.current_project().mode == DimensionMode::Mode2D {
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
            });

        // 1-Click Agent Connector Modal
        if self.show_agents_modal {
            self.ui_agents_modal(&ctx);
        }
    }
}

impl WinterStudio {
    fn ui_inspector(&mut self, ui: &mut egui::Ui) {
        let Some(sel_id) = self.selected_id.clone() else {
            ui.label(RichText::new("WORLD SETTINGS").strong().size(11.5).color(theme::MUTED));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Gravity");
                ui.add(egui::DragValue::new(&mut self.edited_project.world.gravity).speed(0.2));
            });
            ui.horizontal(|ui| {
                ui.label("Ambient");
                ui.add(egui::Slider::new(&mut self.edited_project.world.ambient_strength, 0.0..=1.0));
            });
            ui.horizontal(|ui| {
                ui.label("Fog");
                ui.add(egui::Slider::new(&mut self.edited_project.world.fog_density, 0.0..=0.08));
            });
            return;
        };

        let disabled = self.playing;
        let Some(node) = self.edited_project.find_node_mut(&sel_id) else {
            return;
        };

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_enabled_ui(!disabled, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(node.kind.short_tag()).monospace().color(theme::FROST));
                    ui.text_edit_singleline(&mut node.name);
                });
                ui.checkbox(&mut node.visible, "Visible");
                ui.separator();

                ui.label(RichText::new("Transform").strong().size(11.5).color(theme::MUTED));
                vec3_row(ui, "Pos", &mut node.position, 0.1);
                vec3_row(ui, "Rot", &mut node.rotation, 1.0);
                vec3_row(ui, "Scale", &mut node.scale, 0.05);
                ui.separator();

                ui.label(RichText::new("Appearance").strong().size(11.5).color(theme::MUTED));
                let mut rgba = node.color.to_u8();
                ui.horizontal(|ui| {
                    ui.label("Color");
                    if ui.color_edit_button_srgba_unmultiplied(&mut rgba).changed() {
                        node.color = crate::math::Color::from_u8(rgba[0], rgba[1], rgba[2], rgba[3]);
                    }
                });

                if node.kind == NodeKind::Mesh3D {
                    ui.horizontal(|ui| {
                        ui.label("Mesh");
                        egui::ComboBox::from_id_salt("mesh_shape")
                            .selected_text(format!("{:?}", node.mesh))
                            .show_ui(ui, |ui| {
                                for m in MeshShape::ALL {
                                    ui.selectable_value(&mut node.mesh, m, format!("{m:?}"));
                                }
                            });
                    });
                    ui.add(egui::Slider::new(&mut node.emissive, 0.0..=1.5).text("Emissive"));
                    ui.add(egui::Slider::new(&mut node.metallic, 0.0..=1.0).text("Metallic"));
                    ui.add(egui::Slider::new(&mut node.roughness, 0.05..=1.0).text("Roughness"));
                    ui.checkbox(&mut node.wireframe, "Wireframe");
                }

                if node.kind == NodeKind::Text2D {
                    ui.label("Text");
                    ui.text_edit_singleline(&mut node.text);
                    ui.add(egui::DragValue::new(&mut node.font_size).speed(0.5).prefix("Size "));
                }

                if node.kind == NodeKind::Light3D {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut node.light_kind, LightKind::Directional, "Directional");
                        ui.selectable_value(&mut node.light_kind, LightKind::Point, "Point");
                    });
                    ui.add(egui::Slider::new(&mut node.light_intensity, 0.0..=3.0).text("Intensity"));
                }

                if node.kind == NodeKind::Camera3D {
                    ui.add(egui::Slider::new(&mut node.fov_deg, 30.0..=100.0).text("FOV"));
                }

                ui.separator();
                ui.label(RichText::new("Physics").strong().size(11.5).color(theme::MUTED));
                ui.checkbox(&mut node.physics.enabled, "Enabled");
                if node.physics.enabled {
                    ui.checkbox(&mut node.physics.is_static, "Static");
                    ui.add(egui::DragValue::new(&mut node.physics.gravity_scale).speed(0.05).prefix("Gravity × "));
                }

                ui.separator();
                ui.label(RichText::new("WinterScript").strong().size(11.5).color(theme::MUTED));
                let mut sc = node.script.clone().unwrap_or_default();
                if ui.text_edit_singleline(&mut sc).changed() {
                    node.script = if sc.trim().is_empty() { None } else { Some(sc) };
                }
            });
        });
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
            if ui.small_button("+ New").clicked() {
                let k = format!("scripts/script_{}.ws", keys.len() + 1);
                self.edited_project.scripts.insert(
                    k.clone(),
                    "// WinterScript\nfn on_ready() {\n}\n\nfn on_update(dt) {\n}\n".into(),
                );
                self.active_script_key = k;
            }
        });
        ui.add_space(4.0);

        if let Some(code) = self.edited_project.scripts.get_mut(&self.active_script_key) {
            match compile_script(code) {
                Ok(_) => {
                    ui.label(RichText::new("✓ WinterScript valid").color(theme::OK_GREEN).size(11.5));
                }
                Err(d) => {
                    ui.label(
                        RichText::new(format!("Line {}:{} — {}", d.line, d.col, d.message))
                            .color(theme::DANGER)
                            .size(11.5),
                    );
                }
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(code)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY)
                        .desired_rows(22),
                );
            });
        } else {
            ui.label(RichText::new("No script selected.").color(theme::MUTED));
        }
    }

    fn ui_memory_editor(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(".winter/GameSoul.md").strong().size(11.5).color(theme::FROST));
        ui.add(egui::TextEdit::multiline(&mut self.memory_soul).desired_width(f32::INFINITY).desired_rows(7));
        ui.add_space(6.0);
        ui.label(RichText::new(".winter/build-plan.md").strong().size(11.5).color(theme::FROST));
        ui.add(egui::TextEdit::multiline(&mut self.memory_plan).desired_width(f32::INFINITY).desired_rows(7));
        ui.add_space(6.0);
        if ui.button("Save .winter Memory").clicked() {
            let _ = memory::write_memory_file(&self.project_dir, "soul", &self.memory_soul);
            let _ = memory::write_memory_file(&self.project_dir, "plan", &self.memory_plan);
            self.set_toast("Updated .winter/ memory");
        }
    }

    fn ui_agents_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_agents_modal;
        egui::Window::new("⚡ Connect AI Coding Agents")
            .open(&mut open)
            .resizable(true)
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("One-click MCP setup for all mainstream coding agents — pure Rust, zero external runtimes.")
                        .color(theme::MUTED)
                        .size(12.5),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let all_btn = egui::Button::new(RichText::new("⚡ Connect All Detected Agents").strong().color(theme::BG0))
                        .fill(theme::FROST);
                    if ui.add(all_btn).clicked() {
                        let res = connect::connect_all_detected(false);
                        let ok_n = res.iter().filter(|(_, r)| r.is_ok()).count();
                        self.agents_status = format!("Connected {ok_n} coding agent(s) to `winter mcp`.");
                    }
                    if ui.button("Copy `winter setup all`").clicked() {
                        ctx.copy_text("winter setup all --yes".into());
                        self.agents_status = "Copied `winter setup all --yes`".into();
                    }
                });
                if !self.agents_status.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(&self.agents_status).color(theme::OK_GREEN).size(12.0));
                }
                ui.separator();

                egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    for &kind in &AgentKind::ALL {
                        let connected = connect::is_connected(kind);
                        let detected = connect::is_detected(kind);
                        egui::Frame::NONE
                            .fill(theme::BG2)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .stroke(Stroke::new(1.0, if connected { theme::ICE } else { theme::BORDER }))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(kind.name()).strong().size(13.0));
                                            if connected {
                                                ui.label(RichText::new("● Connected").color(theme::OK_GREEN).size(11.0));
                                            } else if detected {
                                                ui.label(RichText::new("Detected").color(theme::FROST).size(11.0));
                                            }
                                        });
                                        ui.label(RichText::new(kind.subtitle()).color(theme::MUTED).size(11.5));
                                    });
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if connected {
                                            if ui.button("Disconnect").clicked() {
                                                match connect::disconnect(kind) {
                                                    Ok(m) | Err(m) => self.agents_status = m,
                                                }
                                            }
                                        } else {
                                            let btn = egui::Button::new(RichText::new("Connect").color(theme::FROST))
                                                .fill(theme::ICE_FILL)
                                                .stroke(Stroke::new(1.0, theme::ICE));
                                            if ui.add(btn).clicked() {
                                                match connect::connect(kind, None, false) {
                                                    Ok(m) | Err(m) => self.agents_status = m,
                                                }
                                            }
                                        }
                                        if ui.small_button("Copy CLI").clicked() {
                                            ctx.copy_text(connect::copy_snippet(kind));
                                            self.agents_status = format!("Copied setup command for {}", kind.name());
                                        }
                                    });
                                });
                            });
                        ui.add_space(4.0);
                    }
                });
            });
        self.show_agents_modal = open;
    }
}

fn vec3_row(ui: &mut egui::Ui, label: &str, v: &mut Vec3, speed: f32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(theme::MUTED).size(11.5));
        ui.add(egui::DragValue::new(&mut v.x).speed(speed).prefix("X "));
        ui.add(egui::DragValue::new(&mut v.y).speed(speed).prefix("Y "));
        ui.add(egui::DragValue::new(&mut v.z).speed(speed).prefix("Z "));
    });
}
