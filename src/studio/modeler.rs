//! Full-fledged GPU-accelerated 3D Modeling & Sculpting Studio workspace.
use crate::gpu::{build_modeler_packet, viewport_ray, WinterGpuCallback};
use crate::math::{Color, Mat4, Vec3};
use crate::mesh_gen;
use crate::modeling::{self, EditableMesh, SculptBrush};
use crate::render::EditorCamera;
use crate::scene::{MeshShape, NodeKind, SceneNode};
use crate::studio::icons::{self, Icon};
use crate::studio::theme;
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, RichText, Sense, Stroke};
use eframe::egui_wgpu;
use std::collections::HashSet;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModelMode {
    Sculpt,
    Face,
    Vertex,
    Object,
}

impl ModelMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sculpt => "Sculpt",
            Self::Face => "Faces",
            Self::Vertex => "Vertices",
            Self::Object => "Object",
        }
    }
}

pub enum ModelerAction {
    None,
    SendToScene {
        name: String,
        target_node_id: Option<String>,
        obj_data: String,
        color: Color,
        metallic: f32,
        roughness: f32,
    },
    Toast(String),
}

pub struct ModelerState {
    pub mesh: EditableMesh,
    pub target_node_id: Option<String>,
    undo_stack: Vec<EditableMesh>,
    redo_stack: Vec<EditableMesh>,
    pub cam: EditorCamera,
    pub mode: ModelMode,
    pub brush: SculptBrush,
    pub brush_radius: f32,
    pub brush_strength: f32,
    pub symmetry_x: bool,
    pub extrude_dist: f32,
    pub inset_amount: f32,
    pub twist_deg: f32,
    pub taper_amt: f32,
    pub noise_amp: f32,
    pub selected_faces: HashSet<usize>,
    pub selected_verts: HashSet<usize>,
    pub albedo: Color,
    pub metallic: f32,
    pub roughness: f32,
    pub show_wireframe: bool,
    pub show_grid: bool,
    sculpt_stroke_active: bool,
    last_hit_pos: Option<Vec3>,
    hover_hit: Option<(Vec3, Vec3, usize)>,
    noise_seed: u64,
}

impl Default for ModelerState {
    fn default() -> Self {
        let mut cam = EditorCamera::default();
        cam.target = Vec3::ZERO;
        cam.distance = 3.6;
        cam.yaw_deg = 32.0;
        cam.pitch_deg = 22.0;
        let mut starter = SceneNode::new("SculptSphere", NodeKind::Mesh3D);
        starter.mesh = MeshShape::Sphere;
        let mesh = EditableMesh::from_mesh_data("SculptSphere", &mesh_gen::build_high_poly_mesh(&starter));
        Self {
            mesh,
            target_node_id: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            cam,
            mode: ModelMode::Sculpt,
            brush: SculptBrush::Inflate,
            brush_radius: 0.42,
            brush_strength: 0.55,
            symmetry_x: true,
            extrude_dist: 0.25,
            inset_amount: 0.28,
            twist_deg: 45.0,
            taper_amt: 0.35,
            noise_amp: 0.08,
            selected_faces: HashSet::new(),
            selected_verts: HashSet::new(),
            albedo: Color::from_u8(206, 218, 232, 255),
            metallic: 0.14,
            roughness: 0.36,
            show_wireframe: false,
            show_grid: true,
            sculpt_stroke_active: false,
            last_hit_pos: None,
            hover_hit: None,
            noise_seed: 1,
        }
    }
}

impl ModelerState {
    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= 30 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.mesh.clone());
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.mesh.clone());
            self.mesh = prev;
            self.mesh.touch();
            self.selected_faces.clear();
            self.selected_verts.clear();
            return true;
        }
        false
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.mesh.clone());
            self.mesh = next;
            self.mesh.touch();
            self.selected_faces.clear();
            self.selected_verts.clear();
            return true;
        }
        false
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn load_primitive(&mut self, shape: &str) {
        self.push_undo();
        let mesh_shape = match shape {
            "cube" => MeshShape::Box,
            "sphere" => MeshShape::Sphere,
            "capsule" => MeshShape::Capsule,
            "cylinder" => MeshShape::Cylinder,
            "cone" => MeshShape::Cone,
            "torus" => MeshShape::Torus,
            "arch" => MeshShape::Arch,
            "rock" => MeshShape::Rock,
            "tree" => MeshShape::Tree,
            _ => MeshShape::Sphere,
        };
        let label = format!("Model_{shape}");
        let mut tmp = SceneNode::new(label.clone(), NodeKind::Mesh3D);
        tmp.mesh = mesh_shape;
        let data = mesh_gen::build_high_poly_mesh(&tmp);
        self.mesh = EditableMesh::from_mesh_data(label, &data);
        self.mesh.normalize_and_center();
        self.target_node_id = None;
        self.selected_faces.clear();
        self.selected_verts.clear();
    }

    pub fn load_from_scene_node(&mut self, node: &SceneNode) {
        self.push_undo();
        let mesh = if node.mesh == MeshShape::CustomObj {
            if let Some(ref obj) = node.obj_data {
                modeling::parse_obj(&node.name, obj).unwrap_or_else(|_| {
                    EditableMesh::from_mesh_data(&node.name, &mesh_gen::build_high_poly_mesh(node))
                })
            } else {
                EditableMesh::from_mesh_data(&node.name, &mesh_gen::build_high_poly_mesh(node))
            }
        } else {
            EditableMesh::from_mesh_data(&node.name, &mesh_gen::build_high_poly_mesh(node))
        };
        self.mesh = mesh;
        self.mesh.normalize_and_center();
        self.target_node_id = if node.kind == NodeKind::Mesh3D {
            Some(node.id.clone())
        } else {
            None
        };
        self.albedo = node.color;
        self.metallic = node.metallic;
        self.roughness = node.roughness;
        self.selected_faces.clear();
        self.selected_verts.clear();
    }

    pub fn import_from_path(&mut self, path: &Path) -> Result<String, String> {
        let imported = modeling::import_3d_file(path)?;
        let msg = format!(
            "Imported {} ({} verts, {} tris)",
            imported.name,
            imported.vertices.len(),
            imported.tris.len()
        );
        self.push_undo();
        self.mesh = imported;
        self.target_node_id = None;
        self.selected_faces.clear();
        self.selected_verts.clear();
        Ok(msg)
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, gpu_enabled: bool, time: f32) -> ModelerAction {
        let mut action = ModelerAction::None;

        // 1. Left 42px Pro Vertical Tool Rail
        egui::Panel::left("modeler_tool_rail")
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
                    if theme::icon_btn(ui, Icon::Sculpt, self.mode == ModelMode::Sculpt, None, "Sculpt Mode (1)").clicked() {
                        self.mode = ModelMode::Sculpt;
                    }
                    if theme::icon_btn(ui, Icon::Mesh3D, self.mode == ModelMode::Face, None, "Face Edit Mode (2)").clicked() {
                        self.mode = ModelMode::Face;
                    }
                    if theme::icon_btn(ui, Icon::Node, self.mode == ModelMode::Vertex, None, "Vertex Edit Mode (3)").clicked() {
                        self.mode = ModelMode::Vertex;
                    }
                    if theme::icon_btn(ui, Icon::Select, self.mode == ModelMode::Object, None, "Object Inspect Mode (4)").clicked() {
                        self.mode = ModelMode::Object;
                    }
                    ui.separator();
                    if theme::icon_btn(ui, Icon::Extrude, false, None, "Extrude Selected Faces").clicked() {
                        if !self.selected_faces.is_empty() {
                            self.push_undo();
                            let sel: Vec<usize> = self.selected_faces.iter().copied().collect();
                            let next = self.mesh.extrude_faces(&sel, self.extrude_dist);
                            self.selected_faces = next.into_iter().collect();
                            action = ModelerAction::Toast("Extruded faces".into());
                        } else {
                            self.mode = ModelMode::Face;
                            action = ModelerAction::Toast("Select faces first (click on mesh)".into());
                        }
                    }
                    if theme::icon_btn(ui, Icon::Subdivide, false, None, "Subdivide Smooth").clicked() {
                        self.push_undo();
                        self.mesh.subdivide(true);
                        self.selected_faces.clear();
                        action = ModelerAction::Toast(format!("Subdivided ({} tris)", self.mesh.tris.len()));
                    }
                    if theme::icon_btn(ui, Icon::Mirror, self.symmetry_x, None, "Toggle X Symmetry").clicked() {
                        self.symmetry_x = !self.symmetry_x;
                    }
                    if theme::icon_btn(ui, Icon::Grid, self.show_wireframe, None, "Toggle Wireframe Overlay").clicked() {
                        self.show_wireframe = !self.show_wireframe;
                    }
                    ui.separator();
                    if theme::icon_btn(ui, Icon::Import, false, Some(theme::FROST), "Import 3D Model (.obj, .stl, .glb, .gltf)").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("3D Models", &["obj", "stl", "glb", "gltf"])
                            .pick_file()
                        {
                            match self.import_from_path(&path) {
                                Ok(m) => action = ModelerAction::Toast(m),
                                Err(e) => action = ModelerAction::Toast(format!("Import failed: {e}")),
                            }
                        }
                    }
                });
            });

        // 2. Right Modeling & Sculpting Inspector
        egui::Panel::right("modeler_inspector")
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
                    // Mesh Name + Primary Scene CTA
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        icons::paint(ui.painter(), r.center(), 13.0, Icon::Mesh3D, theme::FROST);
                        ui.add(egui::TextEdit::singleline(&mut self.mesh.name).desired_width(f32::INFINITY));
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let send_lbl = if self.target_node_id.is_some() {
                            "Update Node in Scene"
                        } else {
                            "Send to Scene"
                        };
                        if theme::primary_btn(ui, send_lbl).clicked() {
                            action = ModelerAction::SendToScene {
                                name: self.mesh.name.clone(),
                                target_node_id: self.target_node_id.clone(),
                                obj_data: self.mesh.to_obj_string(),
                                color: self.albedo,
                                metallic: self.metallic,
                                roughness: self.roughness,
                            };
                        }
                        if self.target_node_id.is_some() && theme::soft_btn(ui, "As New").clicked() {
                            action = ModelerAction::SendToScene {
                                name: self.mesh.name.clone(),
                                target_node_id: None,
                                obj_data: self.mesh.to_obj_string(),
                                color: self.albedo,
                                metallic: self.metallic,
                                roughness: self.roughness,
                            };
                        }
                    });

                    ui.separator();
                    theme::section_title(ui, "Mode");
                    theme::seg_group(ui, |ui| {
                        for m in [ModelMode::Sculpt, ModelMode::Face, ModelMode::Vertex, ModelMode::Object] {
                            if theme::seg_tab(ui, m.label(), self.mode == m) {
                                self.mode = m;
                            }
                        }
                    });

                    if self.mode == ModelMode::Sculpt {
                        ui.add_space(6.0);
                        theme::section_title(ui, "Sculpt Brush");
                        ui.horizontal_wrapped(|ui| {
                            for b in SculptBrush::ALL {
                                if theme::seg_tab(ui, b.label(), self.brush == b) {
                                    self.brush = b;
                                }
                            }
                        });
                        ui.add_space(4.0);
                        theme::pro_slider(ui, "Radius", &mut self.brush_radius, 0.12..=1.2, 0.42);
                        theme::pro_slider(ui, "Strength", &mut self.brush_strength, 0.05..=1.0, 0.55);
                        theme::pro_checkbox(ui, &mut self.symmetry_x, "Mirror Symmetry (X Axis)");
                    }

                    if self.mode == ModelMode::Face {
                        ui.add_space(6.0);
                        theme::section_title(ui, &format!("Face Edit ({} selected)", self.selected_faces.len()));
                        theme::pro_slider(ui, "Extrude", &mut self.extrude_dist, -0.6..=0.8, 0.25);
                        theme::pro_slider(ui, "Inset", &mut self.inset_amount, 0.08..=0.75, 0.28);
                        ui.horizontal_wrapped(|ui| {
                            if theme::primary_btn(ui, "Extrude").clicked() && !self.selected_faces.is_empty() {
                                self.push_undo();
                                let sel: Vec<usize> = self.selected_faces.iter().copied().collect();
                                let next = self.mesh.extrude_faces(&sel, self.extrude_dist);
                                self.selected_faces = next.into_iter().collect();
                            }
                            if theme::soft_btn(ui, "Inset").clicked() && !self.selected_faces.is_empty() {
                                self.push_undo();
                                let sel: Vec<usize> = self.selected_faces.iter().copied().collect();
                                let next = self.mesh.inset_faces(&sel, self.inset_amount);
                                self.selected_faces = next.into_iter().collect();
                            }
                            if theme::soft_btn(ui, "All").clicked() {
                                self.selected_faces = (0..self.mesh.tris.len()).collect();
                            }
                            if theme::soft_btn(ui, "Clear").clicked() {
                                self.selected_faces.clear();
                            }
                        });
                    }

                    ui.separator();
                    theme::section_title(ui, "Primitives");
                    ui.horizontal_wrapped(|ui| {
                        for (lbl, key) in [
                            ("Sphere", "sphere"),
                            ("Cube", "cube"),
                            ("Capsule", "capsule"),
                            ("Cylinder", "cylinder"),
                            ("Cone", "cone"),
                            ("Torus", "torus"),
                            ("Arch", "arch"),
                            ("Rock", "rock"),
                            ("Tree", "tree"),
                        ] {
                            if theme::soft_btn(ui, lbl).clicked() {
                                self.load_primitive(key);
                            }
                        }
                    });

                    ui.separator();
                    theme::section_title(ui, "Topology & Mesh Ops");
                    ui.horizontal_wrapped(|ui| {
                        if theme::soft_btn(ui, "Subdivide Smooth").clicked() {
                            self.push_undo();
                            self.mesh.subdivide(true);
                            self.selected_faces.clear();
                        }
                        if theme::soft_btn(ui, "Subdivide Flat").clicked() {
                            self.push_undo();
                            self.mesh.subdivide(false);
                            self.selected_faces.clear();
                        }
                        if theme::soft_btn(ui, "Smooth Mesh").clicked() {
                            self.push_undo();
                            self.mesh.laplacian_smooth(2, 0.35);
                        }
                        if theme::soft_btn(ui, "Mirror X").clicked() {
                            self.push_undo();
                            self.mesh.mirror_axis(0);
                        }
                        if theme::soft_btn(ui, "Mirror Y").clicked() {
                            self.push_undo();
                            self.mesh.mirror_axis(1);
                        }
                        if theme::soft_btn(ui, "Flip Normals").clicked() {
                            self.push_undo();
                            self.mesh.flip_normals();
                        }
                        if theme::soft_btn(ui, "Center").clicked() {
                            self.push_undo();
                            self.mesh.normalize_and_center();
                        }
                    });
                    if theme::pro_checkbox(ui, &mut self.mesh.smooth_shading, "Smooth Vertex Normals") {
                        self.mesh.touch();
                    }
                    theme::pro_checkbox(ui, &mut self.show_wireframe, "Wireframe Overlay");

                    ui.separator();
                    theme::section_title(ui, "Deform Modifiers");
                    theme::pro_slider(ui, "Twist °", &mut self.twist_deg, -180.0..=180.0, 45.0);
                    theme::pro_slider(ui, "Taper", &mut self.taper_amt, -0.8..=0.8, 0.35);
                    theme::pro_slider(ui, "Noise", &mut self.noise_amp, 0.01..=0.25, 0.08);
                    ui.horizontal_wrapped(|ui| {
                        if theme::soft_btn(ui, "Apply Twist").clicked() {
                            self.push_undo();
                            self.mesh.apply_twist(self.twist_deg);
                        }
                        if theme::soft_btn(ui, "Apply Taper").clicked() {
                            self.push_undo();
                            self.mesh.apply_taper(self.taper_amt);
                        }
                        if theme::soft_btn(ui, "Apply Noise").clicked() {
                            self.push_undo();
                            self.noise_seed = self.noise_seed.wrapping_add(13);
                            self.mesh.apply_noise(self.noise_amp, 4.2, self.noise_seed);
                        }
                    });

                    ui.separator();
                    theme::section_title(ui, "Studio Material");
                    ui.horizontal_wrapped(|ui| {
                        for (lbl, c, met, rough) in [
                            ("Clay", Color::from_u8(204, 182, 166, 255), 0.02, 0.68),
                            ("Frost", Color::from_u8(168, 214, 245, 255), 0.18, 0.26),
                            ("Chrome", Color::from_u8(224, 232, 240, 255), 0.92, 0.14),
                            ("Gold", Color::from_u8(236, 192, 92, 255), 0.88, 0.22),
                            ("Obsidian", Color::from_u8(48, 56, 72, 255), 0.35, 0.24),
                        ] {
                            if theme::soft_btn(ui, lbl).clicked() {
                                self.albedo = c;
                                self.metallic = met;
                                self.roughness = rough;
                            }
                        }
                    });
                    let mut rgba = self.albedo.to_u8();
                    ui.horizontal(|ui| {
                        ui.allocate_ui(vec2(72.0, 18.0), |ui| {
                            ui.label(RichText::new("Albedo").size(11.5).color(theme::MUTED));
                        });
                        if ui.color_edit_button_srgba_unmultiplied(&mut rgba).changed() {
                            self.albedo = Color::from_u8(rgba[0], rgba[1], rgba[2], 255);
                        }
                        ui.label(RichText::new(self.albedo.to_hex()).monospace().size(11.0).color(theme::MUTED2));
                    });
                    theme::pro_slider(ui, "Metallic", &mut self.metallic, 0.0..=1.0, 0.14);
                    theme::pro_slider(ui, "Roughness", &mut self.roughness, 0.06..=1.0, 0.36);

                    ui.separator();
                    theme::section_title(ui, "Import & Export");
                    ui.horizontal_wrapped(|ui| {
                        if theme::soft_btn(ui, "Import 3D...").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("3D Models", &["obj", "stl", "glb", "gltf"])
                                .pick_file()
                            {
                                match self.import_from_path(&path) {
                                    Ok(m) => action = ModelerAction::Toast(m),
                                    Err(e) => action = ModelerAction::Toast(format!("Import error: {e}")),
                                }
                            }
                        }
                        if theme::soft_btn(ui, "Export .OBJ").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_file_name(format!("{}.obj", self.mesh.name))
                                .add_filter("Wavefront OBJ", &["obj"])
                                .save_file()
                            {
                                match std::fs::write(&path, self.mesh.to_obj_string()) {
                                    Ok(()) => action = ModelerAction::Toast(format!("Exported {}", path.display())),
                                    Err(e) => action = ModelerAction::Toast(format!("Export error: {e}")),
                                }
                            }
                        }
                        if theme::soft_btn(ui, "Export .STL").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_file_name(format!("{}.stl", self.mesh.name))
                                .add_filter("Binary STL", &["stl"])
                                .save_file()
                            {
                                match std::fs::write(&path, self.mesh.to_stl_bytes()) {
                                    Ok(()) => action = ModelerAction::Toast(format!("Exported {}", path.display())),
                                    Err(e) => action = ModelerAction::Toast(format!("Export error: {e}")),
                                }
                            }
                        }
                    });
                });
            });

        // 3. Center Live GPU 3D Modeling Viewport
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BG_STAGE).inner_margin(0.0))
            .show(ui, |ui| {
                let vp_rect = ui.available_rect_before_wrap();
                let avail = vp_rect.size();
                let ppp = ctx.pixels_per_point();
                let phys_w = ((avail.x * ppp).round() as u32).clamp(64, 3840);
                let phys_h = ((avail.y * ppp).round() as u32).clamp(64, 2160);

                let resp = ui.allocate_rect(vp_rect, Sense::click_and_drag());

                let (packet, vp_mat, _eye) = build_modeler_packet(
                    &self.mesh,
                    phys_w,
                    phys_h,
                    self.cam,
                    self.albedo,
                    self.metallic,
                    self.roughness,
                    self.show_grid,
                    time,
                );
                if gpu_enabled {
                    let cb = egui_wgpu::Callback::new_paint_callback(vp_rect, WinterGpuCallback { packet });
                    ui.painter().add(cb);
                }

                // Keyboard shortcuts inside viewport (when not typing in a text field)
                if !ctx.egui_wants_keyboard_input() {
                    if ctx.input(|i| i.key_pressed(egui::Key::Num1)) { self.mode = ModelMode::Sculpt; }
                    if ctx.input(|i| i.key_pressed(egui::Key::Num2)) { self.mode = ModelMode::Face; }
                    if ctx.input(|i| i.key_pressed(egui::Key::Num3)) { self.mode = ModelMode::Vertex; }
                    if ctx.input(|i| i.key_pressed(egui::Key::Num4)) { self.mode = ModelMode::Object; }
                    if ctx.input(|i| i.key_pressed(egui::Key::OpenBracket)) {
                        self.brush_radius = (self.brush_radius - 0.06).clamp(0.12, 1.2);
                    }
                    if ctx.input(|i| i.key_pressed(egui::Key::CloseBracket)) {
                        self.brush_radius = (self.brush_radius + 0.06).clamp(0.12, 1.2);
                    }
                }

                // Hover raycast for brush ring / face preview
                self.hover_hit = None;
                if let Some(pos) = ctx.pointer_hover_pos() {
                    if vp_rect.contains(pos) {
                        let px = pos.x - vp_rect.left();
                        let py = pos.y - vp_rect.top();
                        let (ro, rd) = viewport_ray(self.cam, 48.0, avail.x, avail.y, px, py);
                        self.hover_hit = self.mesh.raycast_surface(ro, rd);
                    }
                }

                let alt = ctx.input(|i| i.modifiers.alt);
                let shift = ctx.input(|i| i.modifiers.shift);

                // Right/Middle drag or Alt+Left drag => Orbit / Pan
                if resp.dragged_by(egui::PointerButton::Secondary) || (alt && resp.dragged_by(egui::PointerButton::Primary)) {
                    let d = resp.drag_delta();
                    self.cam.yaw_deg -= d.x * 0.42;
                    self.cam.pitch_deg = (self.cam.pitch_deg + d.y * 0.42).clamp(-82.0, 82.0);
                } else if resp.dragged_by(egui::PointerButton::Middle) {
                    let d = resp.drag_delta();
                    let yaw = self.cam.yaw_deg.to_radians();
                    let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
                    self.cam.target = self.cam.target.add(right.scale(-d.x * 0.008));
                    self.cam.target.y += d.y * 0.008;
                } else if resp.dragged_by(egui::PointerButton::Primary) {
                    match self.mode {
                        ModelMode::Sculpt => {
                            if let Some(pos) = resp.interact_pointer_pos() {
                                let px = pos.x - vp_rect.left();
                                let py = pos.y - vp_rect.top();
                                let (ro, rd) = viewport_ray(self.cam, 48.0, avail.x, avail.y, px, py);
                                if let Some((hp, hn, _fi)) = self.mesh.raycast_surface(ro, rd) {
                                    if !self.sculpt_stroke_active {
                                        self.push_undo();
                                        self.sculpt_stroke_active = true;
                                        self.last_hit_pos = Some(hp);
                                    }
                                    let drag_world = self
                                        .last_hit_pos
                                        .map(|prev| hp.sub(prev))
                                        .unwrap_or(Vec3::ZERO);
                                    self.last_hit_pos = Some(hp);
                                    let active_brush = if shift { SculptBrush::Smooth } else { self.brush };
                                    self.mesh.apply_sculpt_brush(
                                        hp,
                                        hn,
                                        drag_world,
                                        active_brush,
                                        self.brush_radius,
                                        self.brush_strength,
                                        self.symmetry_x,
                                    );
                                    self.hover_hit = Some((hp, hn, _fi));
                                } else if !self.sculpt_stroke_active {
                                    // Dragging on empty background orbits smoothly
                                    let d = resp.drag_delta();
                                    self.cam.yaw_deg -= d.x * 0.42;
                                    self.cam.pitch_deg = (self.cam.pitch_deg + d.y * 0.42).clamp(-82.0, 82.0);
                                }
                            }
                        }
                        ModelMode::Vertex if !self.selected_verts.is_empty() && shift => {
                            if !self.sculpt_stroke_active {
                                self.push_undo();
                                self.sculpt_stroke_active = true;
                            }
                            let d = resp.drag_delta();
                            let yaw = self.cam.yaw_deg.to_radians();
                            let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
                            let delta = right.scale(d.x * 0.008).add(Vec3::new(0.0, -d.y * 0.008, 0.0));
                            for &vi in &self.selected_verts {
                                if let Some(v) = self.mesh.vertices.get_mut(vi) {
                                    *v = v.add(delta);
                                }
                            }
                            self.mesh.recompute_normals();
                        }
                        _ => {
                            let d = resp.drag_delta();
                            self.cam.yaw_deg -= d.x * 0.42;
                            self.cam.pitch_deg = (self.cam.pitch_deg + d.y * 0.42).clamp(-82.0, 82.0);
                        }
                    }
                } else {
                    self.sculpt_stroke_active = false;
                    self.last_hit_pos = None;
                }

                // Click selection for Face / Vertex modes
                if resp.clicked() && !alt {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        match self.mode {
                            ModelMode::Face => {
                                let px = pos.x - vp_rect.left();
                                let py = pos.y - vp_rect.top();
                                let (ro, rd) = viewport_ray(self.cam, 48.0, avail.x, avail.y, px, py);
                                if let Some((_, _, fi)) = self.mesh.raycast_surface(ro, rd) {
                                    if !shift {
                                        self.selected_faces.clear();
                                    }
                                    if !self.selected_faces.insert(fi) && shift {
                                        self.selected_faces.remove(&fi);
                                    }
                                } else if !shift {
                                    self.selected_faces.clear();
                                }
                            }
                            ModelMode::Vertex => {
                                let mut best = None;
                                let mut best_d = 18.0_f32;
                                for (vi, &v) in self.mesh.vertices.iter().enumerate() {
                                    if let Some((sp, _)) = project_point(&vp_mat, vp_rect, v) {
                                        let d = sp.distance(pos);
                                        if d < best_d {
                                            best_d = d;
                                            best = Some(vi);
                                        }
                                    }
                                }
                                if let Some(vi) = best {
                                    if !shift {
                                        self.selected_verts.clear();
                                    }
                                    if !self.selected_verts.insert(vi) && shift {
                                        self.selected_verts.remove(&vi);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }

                if resp.hovered() {
                    let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
                    if scroll.abs() > 0.1 {
                        self.cam.distance = (self.cam.distance * (1.0 - scroll * 0.002)).clamp(1.2, 16.0);
                    }
                }

                // Paint 3D Modeling Overlays (wireframe, face highlights, vertex dots, live brush ring)
                let p = ui.painter_at(vp_rect);
                if self.show_wireframe && self.mesh.tris.len() <= 16_000 {
                    let wc = Color32::from_rgba_unmultiplied(125, 211, 252, 46);
                    for &[a, b, c] in &self.mesh.tris {
                        if let (Some((pa, _)), Some((pb, _)), Some((pc, _))) = (
                            project_point(&vp_mat, vp_rect, self.mesh.vertices[a as usize]),
                            project_point(&vp_mat, vp_rect, self.mesh.vertices[b as usize]),
                            project_point(&vp_mat, vp_rect, self.mesh.vertices[c as usize]),
                        ) {
                            p.line_segment([pa, pb], Stroke::new(0.8, wc));
                            p.line_segment([pb, pc], Stroke::new(0.8, wc));
                            p.line_segment([pc, pa], Stroke::new(0.8, wc));
                        }
                    }
                }

                // Selected face highlight overlay
                if self.mode == ModelMode::Face {
                    for &fi in &self.selected_faces {
                        if let Some(&[a, b, c]) = self.mesh.tris.get(fi) {
                            if let (Some((pa, _)), Some((pb, _)), Some((pc, _))) = (
                                project_point(&vp_mat, vp_rect, self.mesh.vertices[a as usize]),
                                project_point(&vp_mat, vp_rect, self.mesh.vertices[b as usize]),
                                project_point(&vp_mat, vp_rect, self.mesh.vertices[c as usize]),
                            ) {
                                p.add(egui::Shape::convex_polygon(
                                    vec![pa, pb, pc],
                                    Color32::from_rgba_unmultiplied(56, 189, 248, 80),
                                    Stroke::new(1.4, theme::FROST),
                                ));
                            }
                        }
                    }
                }

                // Vertex overlay
                if self.mode == ModelMode::Vertex && self.mesh.vertices.len() <= 6000 {
                    for (vi, &v) in self.mesh.vertices.iter().enumerate() {
                        if let Some((sp, _)) = project_point(&vp_mat, vp_rect, v) {
                            let is_sel = self.selected_verts.contains(&vi);
                            p.circle_filled(
                                sp,
                                if is_sel { 4.0 } else { 2.0 },
                                if is_sel { theme::WARN } else { Color32::from_rgba_unmultiplied(125, 211, 252, 160) },
                            );
                        }
                    }
                }

                // Live Sculpt Brush Circle Overlay
                if self.mode == ModelMode::Sculpt {
                    if let Some((hp, _hn, _)) = self.hover_hit {
                        if let Some((sp, depth)) = project_point(&vp_mat, vp_rect, hp) {
                            let focal = (avail.y * 0.5) / (48.0_f32.to_radians() * 0.5).tan();
                            let r_px = (self.brush_radius * focal / depth.max(0.3)).clamp(8.0, 220.0);
                            p.circle_stroke(sp, r_px, Stroke::new(1.5, theme::FROST));
                            p.circle_filled(sp, 2.5, theme::FROST);
                            if self.symmetry_x {
                                let mir = Vec3::new(-hp.x, hp.y, hp.z);
                                if let Some((msp, md)) = project_point(&vp_mat, vp_rect, mir) {
                                    let mr = (self.brush_radius * focal / md.max(0.3)).clamp(6.0, 220.0);
                                    p.circle_stroke(msp, mr, Stroke::new(1.0, Color32::from_rgba_unmultiplied(125, 211, 252, 110)));
                                }
                            }
                        }
                    }
                }

                // Bottom-left Studio Telemetry Pill
                egui::Area::new(ui.scope_id().with("modeler_hud_bl"))
                    .fixed_pos(pos2(vp_rect.left() + 12.0, (vp_rect.bottom() - 32.0).max(vp_rect.top() + 40.0)))
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(theme::glass())
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(10, 4))
                            .stroke(Stroke::new(1.0, theme::BORDER))
                            .show(ui, |ui| {
                                let hint = match self.mode {
                                    ModelMode::Sculpt => "LMB Sculpt · Shift Smooth · RMB Orbit · [ / ] Brush Size",
                                    ModelMode::Face => "Click Select Face · Shift Multi-Select · RMB Orbit",
                                    ModelMode::Vertex => "Click Select Vertex · Shift+Drag Move · RMB Orbit",
                                    ModelMode::Object => "Drag Orbit · MMB Pan · Scroll Zoom",
                                };
                                ui.label(
                                    RichText::new(format!(
                                        "{} verts  ·  {} tris  ·  {}",
                                        self.mesh.vertices.len(),
                                        self.mesh.tris.len(),
                                        hint
                                    ))
                                    .color(theme::MUTED)
                                    .size(11.0),
                                );
                            });
                    });
            });

        action
    }
}

fn project_point(vp_mat: &Mat4, vp_rect: egui::Rect, world: Vec3) -> Option<(egui::Pos2, f32)> {
    let clip = vp_mat.mul_vec4([world.x, world.y, world.z, 1.0]);
    if clip[3] <= 0.05 {
        return None;
    }
    let ndc_x = clip[0] / clip[3];
    let ndc_y = clip[1] / clip[3];
    let sx = vp_rect.left() + (ndc_x * 0.5 + 0.5) * vp_rect.width();
    let sy = vp_rect.top() + (0.5 - ndc_y * 0.5) * vp_rect.height();
    Some((pos2(sx, sy), clip[3]))
}
