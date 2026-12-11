//! Shared Summer-style operations engine powering both MCP tools and `winter tool` / `winter ops`.
use crate::export;
use crate::ipc::{self, IpcRequest};
use crate::math::{parse_color, parse_vec3, Color, Vec3};
use crate::memory;
use crate::modeling;
use crate::physics::WorldRuntime;
use crate::render::{encode_base64, render_project, EditorCamera, GizmoMode, RenderOptions, RenderView};
use crate::scene::{DimensionMode, MeshShape, NodeKind, Project, SceneNode};
use crate::script::{compile_script, Val};
use crate::sfx;
use crate::templates::{self, TEMPLATES};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub struct OpSpec {
    pub slug: &'static str,
    pub area: &'static str,
    pub summary: &'static str,
}

pub const OPS_CATALOG: &[OpSpec] = &[
    OpSpec { slug: "winter_get_project_context", area: "project", summary: "Read project metadata, .winter memory, scripts, and engine capabilities" },
    OpSpec { slug: "winter_projects_create_local", area: "project", summary: "Scaffold a new 2D or 3D Winter project from a built-in template" },
    OpSpec { slug: "winter_list_templates", area: "project", summary: "List available 2D and 3D starter templates" },
    OpSpec { slug: "winter_update_memory", area: "memory", summary: "Update .winter/GameSoul.md, build-plan.md, or decisions.md" },
    OpSpec { slug: "winter_get_scene", area: "scene", summary: "Inspect all 2D/3D nodes, world settings, and scripts in the active scene" },
    OpSpec { slug: "winter_add_node", area: "scene", summary: "Add a 2D or 3D node (Mesh3D, Light3D, Camera3D, Rect2D, Circle2D, Text2D, etc.)" },
    OpSpec { slug: "winter_set_prop", area: "scene", summary: "Set node position, rotation, scale, color, mesh, text, physics, or script" },
    OpSpec { slug: "winter_remove_node", area: "scene", summary: "Remove a node from the scene by id or name" },
    OpSpec { slug: "winter_duplicate_node", area: "scene", summary: "Duplicate an existing node with a slight offset" },
    OpSpec { slug: "winter_reparent_node", area: "scene", summary: "Reparent a node under another node or root" },
    OpSpec { slug: "winter_clear_scene", area: "scene", summary: "Clear all nodes from the scene" },
    OpSpec { slug: "winter_generate_terrain", area: "scene", summary: "Add a procedural 3D heightmap terrain with snow/rock shading and physics" },
    OpSpec { slug: "winter_import_obj", area: "scene", summary: "Import a 3D mesh file (.obj, .stl, .glb, .gltf) into the scene" },
    OpSpec { slug: "winter_import_model", area: "scene", summary: "Import a 3D model (.obj, .stl, .glb, .gltf) normalized as a Mesh3D node" },
    OpSpec { slug: "winter_import_image", area: "scene", summary: "Import a 2D image (.png, .jpg, .bmp, .webp) as a Sprite2D node" },
    OpSpec { slug: "winter_list_scenes", area: "project", summary: "List all scenes in a multi-scene project" },
    OpSpec { slug: "winter_create_scene", area: "project", summary: "Create a new scene in the project" },
    OpSpec { slug: "winter_switch_scene", area: "project", summary: "Switch the active scene" },
    OpSpec { slug: "winter_export_web", area: "export", summary: "Export a standalone playable single-file HTML5 Web game" },
    OpSpec { slug: "winter_batch", area: "scene", summary: "Execute multiple scene/script operations atomically" },
    OpSpec { slug: "winter_write_script", area: "script", summary: "Write a WinterScript (.ws) file and return immediate compile diagnostics" },
    OpSpec { slug: "winter_read_script", area: "script", summary: "Read a WinterScript (.ws) file from the project" },
    OpSpec { slug: "winter_get_script_errors", area: "verify", summary: "Compile all WinterScript files and report syntax errors" },
    OpSpec { slug: "winter_get_diagnostics", area: "verify", summary: "Check scripts, missing cameras/lights, and runtime console errors" },
    OpSpec { slug: "winter_get_console", area: "verify", summary: "Read runtime console output and errors" },
    OpSpec { slug: "winter_clear_console", area: "verify", summary: "Clear runtime console log buffer" },
    OpSpec { slug: "winter_play", area: "runtime", summary: "Start live playback in Winter Studio" },
    OpSpec { slug: "winter_stop", area: "runtime", summary: "Stop live playback and reset scene state" },
    OpSpec { slug: "winter_step", area: "runtime", summary: "Step simulation forward by N frames headlessly or live" },
    OpSpec { slug: "winter_screenshot", area: "verify", summary: "Render and capture viewport/scene/game PNG frame for visual inspection" },
    OpSpec { slug: "winter_run_verification", area: "verify", summary: "Run a disposable headless verification probe with scripted inputs and assertions" },
    OpSpec { slug: "winter_generate_sfx", area: "audio", summary: "Synthesize a pure-Rust procedural WAV sound effect into assets/sfx" },
];

pub struct ToolOutput {
    pub text: String,
    pub image_base64: Option<String>,
    pub image_mime: Option<String>,
}

impl ToolOutput {
    pub fn text(s: impl Into<String>) -> Self {
        Self { text: s.into(), image_base64: None, image_mime: None }
    }

    pub fn json(v: Value) -> Result<Self, String> {
        Ok(Self::text(serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?))
    }
}

pub fn search_ops(query: &str) -> Vec<&'static OpSpec> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return OPS_CATALOG.iter().collect();
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    OPS_CATALOG
        .iter()
        .filter(|op| {
            let hay = format!("{} {} {}", op.slug, op.area, op.summary).to_ascii_lowercase();
            words.iter().all(|w| hay.contains(w))
        })
        .collect()
}

pub fn load_project_live_or_disk(project_dir: &Path) -> Result<(Project, PathBuf, bool), String> {
    if let Some(resp) = ipc::send_live(&IpcRequest::GetState) {
        if resp.ok {
            if let Some(p) = resp.project {
                let dir = resp
                    .project_dir
                    .map(PathBuf::from)
                    .unwrap_or_else(|| project_dir.to_path_buf());
                return Ok((p, dir, true));
            }
        }
    }
    if project_dir.join("winter.toml").exists() {
        let p = Project::load_from_dir(project_dir)?;
        return Ok((p, project_dir.to_path_buf(), false));
    }
    let (p, _) = templates::build_template("3d-platformer", Some("frost-peak"));
    Ok((p, project_dir.to_path_buf(), false))
}

fn save_project_live_or_disk(proj: &Project, dir: &Path, live: bool, note: &str) -> Result<String, String> {
    proj.save_to_dir(dir)?;
    if live {
        if let Some(resp) = ipc::send_live(&IpcRequest::SetProject {
            project: proj.clone(),
            note: note.to_string(),
        }) {
            if resp.ok {
                return Ok(format!("{note} (applied live in Winter Studio)"));
            }
        }
    }
    Ok(format!("{note} (saved to {})", dir.join("winter.toml").display()))
}

pub fn execute_tool(name: &str, args: &Value, project_dir: &Path) -> Result<ToolOutput, String> {
    let slug = normalize_tool_name(name);
    match slug.as_str() {
        "winter_list_templates" => {
            let list: Vec<Value> = TEMPLATES
                .iter()
                .map(|t| json!({ "id": t.id, "title": t.title, "mode": t.mode.label(), "description": t.description }))
                .collect();
            ToolOutput::json(json!({ "templates": list }))
        }
        "winter_projects_create_local" => {
            let dir_str = args.get("dir").and_then(|v| v.as_str()).unwrap_or(".");
            let target_dir = if Path::new(dir_str).is_absolute() {
                PathBuf::from(dir_str)
            } else {
                project_dir.join(dir_str)
            };
            let tpl = args.get("template").and_then(|v| v.as_str()).unwrap_or("3d-platformer");
            let name = args.get("name").and_then(|v| v.as_str());
            let (proj, soul) = templates::build_template(tpl, name);
            proj.save_to_dir(&target_dir)?;
            memory::init_memory(&target_dir, &proj.name, tpl, proj.mode.label(), &soul)?;
            ToolOutput::json(json!({
                "ok": true,
                "project": proj.name,
                "template": tpl,
                "mode": proj.mode.label(),
                "dir": target_dir.display().to_string(),
                "nodes": proj.nodes.len()
            }))
        }
        "winter_get_project_context" => {
            let (proj, dir, live) = load_project_live_or_disk(project_dir)?;
            let mem = memory::read_memory(&dir);
            let scripts: Vec<&String> = proj.scripts.keys().collect();
            ToolOutput::json(json!({
                "live_studio_connected": live,
                "project_dir": dir.display().to_string(),
                "name": proj.name,
                "mode": proj.mode.label(),
                "node_count": proj.nodes.len(),
                "scripts": scripts,
                "memory": mem,
                "capabilities": ["2d", "3d", "winterscript", "physics", "headless_screenshot", "run_verification", "procedural_sfx"]
            }))
        }
        "winter_update_memory" => {
            let (_, dir, _) = load_project_live_or_disk(project_dir)?;
            let key = args.get("key").and_then(|v| v.as_str()).unwrap_or("decisions");
            let content = args.get("content").and_then(|v| v.as_str()).ok_or("missing `content`")?;
            let path = memory::write_memory_file(&dir, key, content)?;
            ToolOutput::json(json!({ "ok": true, "path": path }))
        }
        "winter_get_scene" => {
            let (proj, dir, live) = load_project_live_or_disk(project_dir)?;
            ToolOutput::json(json!({
                "live_studio_connected": live,
                "project_dir": dir.display().to_string(),
                "project": proj
            }))
        }
        "winter_add_node" => {
            let (mut proj, dir, live) = load_project_live_or_disk(project_dir)?;
            let node = add_node_from_args(&mut proj, args)?;
            let id = node.id.clone();
            let note = format!("Added node `{}` ({:?})", node.name, node.kind);
            let msg = save_project_live_or_disk(&proj, &dir, live, &note)?;
            ToolOutput::json(json!({ "ok": true, "id": id, "message": msg }))
        }
        "winter_set_prop" => {
            let (mut proj, dir, live) = load_project_live_or_disk(project_dir)?;
            let target = args
                .get("node")
                .or_else(|| args.get("id"))
                .or_else(|| args.get("name"))
                .and_then(|v| v.as_str())
                .ok_or("missing `node` (id or name)")?;
            if target.eq_ignore_ascii_case("world") {
                apply_world_prop(&mut proj, args)?;
            } else {
                let node = proj
                    .find_node_mut(target)
                    .ok_or_else(|| format!("node `{target}` not found"))?;
                if let Some(props) = args.get("props").and_then(|v| v.as_object()) {
                    for (k, v) in props {
                        node.set_prop(k, v)?;
                    }
                } else {
                    let prop = args.get("prop").and_then(|v| v.as_str()).ok_or("missing `prop` or `props`")?;
                    let val = args.get("value").ok_or("missing `value`")?;
                    node.set_prop(prop, val)?;
                }
            }
            let msg = save_project_live_or_disk(&proj, &dir, live, &format!("Updated `{target}`"))?;
            ToolOutput::json(json!({ "ok": true, "message": msg }))
        }
        "winter_remove_node" => {
            let (mut proj, dir, live) = load_project_live_or_disk(project_dir)?;
            let target = args
                .get("node")
                .or_else(|| args.get("id"))
                .and_then(|v| v.as_str())
                .ok_or("missing `node`")?;
            let before = proj.nodes.len();
            proj.nodes.retain(|n| n.id != target && !n.name.eq_ignore_ascii_case(target));
            if proj.nodes.len() == before {
                return Err(format!("node `{target}` not found"));
            }
            let msg = save_project_live_or_disk(&proj, &dir, live, &format!("Removed `{target}`"))?;
            ToolOutput::json(json!({ "ok": true, "message": msg }))
        }
        "winter_duplicate_node" => {
            let (mut proj, dir, live) = load_project_live_or_disk(project_dir)?;
            let target = args.get("node").or_else(|| args.get("id")).and_then(|v| v.as_str()).ok_or("missing `node`")?;
            let copy = proj.duplicate_node(target)?;
            let msg = save_project_live_or_disk(&proj, &dir, live, &format!("Duplicated `{target}` -> `{}`", copy.id))?;
            ToolOutput::json(json!({ "ok": true, "id": copy.id, "message": msg }))
        }
        "winter_generate_terrain" => {
            let (mut proj, dir, live) = load_project_live_or_disk(project_dir)?;
            let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("AlpineTerrain");
            let seed = args.get("seed").and_then(|v| v.as_u64()).unwrap_or(42);
            let height = args.get("height").and_then(|v| v.as_f64()).unwrap_or(2.2) as f32;
            let size = args.get("size").and_then(|v| v.as_f64()).unwrap_or(24.0) as f32;
            let subdiv = args.get("subdiv").and_then(|v| v.as_u64()).unwrap_or(18).clamp(6, 36) as u32;
            let mut node = SceneNode::new(name, NodeKind::Mesh3D);
            node.id = proj.unique_id(name);
            node.mesh = MeshShape::Terrain;
            node.scale = Vec3::new(size, 1.0, size);
            node.color = Color::SNOW;
            node.terrain_seed = seed;
            node.terrain_height = height;
            node.terrain_subdiv = subdiv;
            node.cast_shadow = false;
            node.physics.enabled = true;
            node.physics.is_static = true;
            let id = node.id.clone();
            proj.nodes.push(node);
            let msg = save_project_live_or_disk(&proj, &dir, live, &format!("Generated terrain `{id}`"))?;
            ToolOutput::json(json!({ "ok": true, "id": id, "message": msg }))
        }
        "winter_import_obj" | "winter_import_model" => {
            let (mut proj, dir, live) = load_project_live_or_disk(project_dir)?;
            let path_s = args.get("path").and_then(|v| v.as_str()).ok_or("missing `path` to 3D file (.obj/.stl/.glb/.gltf)")?;
            let full = if Path::new(path_s).is_absolute() { PathBuf::from(path_s) } else { dir.join(path_s) };
            let mesh = modeling::import_3d_file(&full)?;
            let name = args.get("name").and_then(|v| v.as_str()).unwrap_or(&mesh.name);
            let mut node = SceneNode::new(name, NodeKind::Mesh3D);
            node.id = proj.unique_id(name);
            node.mesh = MeshShape::CustomObj;
            node.obj_data = Some(mesh.to_obj_string());
            if let Some(pos) = args.get("position").and_then(parse_vec3) {
                node.position = pos;
            }
            if let Some(col) = args.get("color").and_then(parse_color) {
                node.color = col;
            }
            let id = node.id.clone();
            let tris = mesh.tris.len();
            proj.nodes.push(node);
            let msg = save_project_live_or_disk(&proj, &dir, live, &format!("Imported 3D model `{id}` ({tris} tris)"))?;
            ToolOutput::json(json!({ "ok": true, "id": id, "triangles": tris, "message": msg }))
        }
        "winter_import_image" => {
            let (mut proj, dir, live) = load_project_live_or_disk(project_dir)?;
            let path_s = args.get("path").and_then(|v| v.as_str()).ok_or("missing `path` to image (.png/.jpg/.webp/.bmp)")?;
            let full = if Path::new(path_s).is_absolute() { PathBuf::from(path_s) } else { dir.join(path_s) };
            let img = image::open(&full).map_err(|e| format!("{}: {e}", full.display()))?;
            let (iw, ih) = (img.width(), img.height());
            let fname = full.file_name().and_then(|s| s.to_str()).unwrap_or("sprite.png");
            let dest_rel = format!("assets/sprites/{fname}");
            let dest = dir.join(&dest_rel);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
            }
            if full != dest {
                let _ = std::fs::copy(&full, &dest);
            }
            let name = args
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_else(|| full.file_stem().and_then(|s| s.to_str()).unwrap_or("Sprite"));
            let mut node = SceneNode::new(name, NodeKind::Sprite2D);
            node.id = proj.unique_id(name);
            node.image_path = Some(dest_rel.clone());
            let max_dim = 180.0_f32;
            let s = (max_dim / iw.max(ih).max(1) as f32).min(1.0);
            node.scale = Vec3::new(iw as f32 * s, ih as f32 * s, 1.0);
            if let Some(pos) = args.get("position").and_then(parse_vec3) {
                node.position = pos;
            }
            let id = node.id.clone();
            proj.nodes.push(node);
            let msg = save_project_live_or_disk(&proj, &dir, live, &format!("Imported sprite `{id}` ({iw}x{ih})"))?;
            ToolOutput::json(json!({ "ok": true, "id": id, "width": iw, "height": ih, "image_path": dest_rel, "message": msg }))
        }
        "winter_list_scenes" => {
            let (proj, _, _) = load_project_live_or_disk(project_dir)?;
            ToolOutput::json(json!({ "active": proj.active_scene, "scenes": proj.list_scenes() }))
        }
        "winter_create_scene" => {
            let (mut proj, dir, live) = load_project_live_or_disk(project_dir)?;
            let name = args.get("name").and_then(|v| v.as_str()).ok_or("missing scene `name`")?;
            let tpl = args.get("template").and_then(|v| v.as_str()).unwrap_or("blank");
            let (tpl_proj, _) = templates::build_template(tpl, Some(name));
            proj.create_scene(name, tpl_proj.nodes)?;
            let msg = save_project_live_or_disk(&proj, &dir, live, &format!("Created scene `{name}`"))?;
            ToolOutput::json(json!({ "ok": true, "scenes": proj.list_scenes(), "message": msg }))
        }
        "winter_switch_scene" => {
            let (mut proj, dir, live) = load_project_live_or_disk(project_dir)?;
            let name = args.get("name").and_then(|v| v.as_str()).ok_or("missing scene `name`")?;
            proj.switch_scene(name)?;
            let msg = save_project_live_or_disk(&proj, &dir, live, &format!("Switched to scene `{name}`"))?;
            ToolOutput::json(json!({ "ok": true, "active": proj.active_scene, "message": msg }))
        }
        "winter_export_web" => {
            let (proj, dir, _) = load_project_live_or_disk(project_dir)?;
            let out = args
                .get("out")
                .and_then(|v| v.as_str())
                .map(PathBuf::from)
                .unwrap_or_else(|| dir.join("dist").join("index.html"));
            let full = if out.is_absolute() { out } else { dir.join(out) };
            export::write_web_export(&proj, &full)?;
            ToolOutput::json(json!({ "ok": true, "path": full.display().to_string(), "target": "web-html5" }))
        }
        "winter_reparent_node" => {
            let (mut proj, dir, live) = load_project_live_or_disk(project_dir)?;
            let target = args.get("node").and_then(|v| v.as_str()).ok_or("missing `node`")?;
            let parent = args.get("parent").and_then(|v| v.as_str()).map(str::to_string);
            let node = proj.find_node_mut(target).ok_or_else(|| format!("node `{target}` not found"))?;
            node.parent = parent.filter(|s| !s.is_empty());
            let msg = save_project_live_or_disk(&proj, &dir, live, &format!("Reparented `{target}`"))?;
            ToolOutput::json(json!({ "ok": true, "message": msg }))
        }
        "winter_clear_scene" => {
            let (mut proj, dir, live) = load_project_live_or_disk(project_dir)?;
            if let Some(m) = args.get("mode").and_then(|v| v.as_str()) {
                proj.mode = match m.to_ascii_lowercase().as_str() {
                    "2d" => DimensionMode::Mode2D,
                    "hybrid" | "2d+3d" => DimensionMode::Hybrid,
                    _ => DimensionMode::Mode3D,
                };
            }
            proj.nodes.clear();
            let msg = save_project_live_or_disk(&proj, &dir, live, "Cleared scene")?;
            ToolOutput::json(json!({ "ok": true, "message": msg }))
        }
        "winter_batch" => {
            let (mut proj, dir, live) = load_project_live_or_disk(project_dir)?;
            let ops = args.get("ops").and_then(|v| v.as_array()).ok_or("missing `ops` array")?;
            let mut summary = Vec::new();
            for item in ops {
                let op_name = item.get("op").and_then(|v| v.as_str()).unwrap_or("");
                match op_name {
                    "add_node" => {
                        let n = add_node_from_args(&mut proj, item)?;
                        summary.push(format!("added {}", n.id));
                    }
                    "set_prop" => {
                        let target = item.get("node").or_else(|| item.get("id")).and_then(|v| v.as_str()).ok_or("missing node")?;
                        let node = proj.find_node_mut(target).ok_or_else(|| format!("node `{target}` not found"))?;
                        if let Some(props) = item.get("props").and_then(|v| v.as_object()) {
                            for (k, v) in props {
                                node.set_prop(k, v)?;
                            }
                        } else if let (Some(p), Some(v)) = (item.get("prop").and_then(|x| x.as_str()), item.get("value")) {
                            node.set_prop(p, v)?;
                        }
                        summary.push(format!("updated {target}"));
                    }
                    "remove_node" => {
                        let target = item.get("node").and_then(|v| v.as_str()).ok_or("missing node")?;
                        proj.nodes.retain(|n| n.id != target && !n.name.eq_ignore_ascii_case(target));
                        summary.push(format!("removed {target}"));
                    }
                    "write_script" => {
                        let key = normalize_script_key(item.get("path").and_then(|v| v.as_str()).unwrap_or("scripts/main.ws"));
                        let code = item.get("code").and_then(|v| v.as_str()).unwrap_or("");
                        proj.scripts.insert(key.clone(), code.to_string());
                        summary.push(format!("wrote {key}"));
                    }
                    other => return Err(format!("unsupported batch op `{other}`")),
                }
            }
            let msg = save_project_live_or_disk(&proj, &dir, live, &format!("Batch ({} ops)", summary.len()))?;
            ToolOutput::json(json!({ "ok": true, "message": msg, "ops": summary }))
        }
        "winter_write_script" => {
            let (mut proj, dir, live) = load_project_live_or_disk(project_dir)?;
            let raw_path = args.get("path").and_then(|v| v.as_str()).ok_or("missing `path` (e.g. scripts/player.ws)")?;
            let key = normalize_script_key(raw_path);
            let code = args.get("code").and_then(|v| v.as_str()).ok_or("missing `code`")?;
            let compile_res = compile_script(code);
            proj.scripts.insert(key.clone(), code.to_string());
            if let Some(attach) = args.get("attach_to").and_then(|v| v.as_str()) {
                if let Some(n) = proj.find_node_mut(attach) {
                    n.script = Some(key.clone());
                }
            }
            let msg = save_project_live_or_disk(&proj, &dir, live, &format!("Saved `{key}`"))?;
            match compile_res {
                Ok(_) => ToolOutput::json(json!({ "ok": true, "path": key, "compile_errors": [], "message": msg })),
                Err(d) => ToolOutput::json(json!({
                    "ok": false,
                    "path": key,
                    "compile_errors": [{ "line": d.line, "col": d.col, "message": d.message }],
                    "message": msg
                })),
            }
        }
        "winter_read_script" => {
            let (proj, _, _) = load_project_live_or_disk(project_dir)?;
            let raw_path = args.get("path").and_then(|v| v.as_str()).ok_or("missing `path`")?;
            let key = normalize_script_key(raw_path);
            let code = proj.scripts.get(&key).ok_or_else(|| format!("script `{key}` not found"))?;
            ToolOutput::json(json!({ "path": key, "code": code }))
        }
        "winter_get_script_errors" => {
            let (proj, _, _) = load_project_live_or_disk(project_dir)?;
            let diags = WorldRuntime::validate_scripts(&proj);
            let list: Vec<Value> = diags
                .iter()
                .map(|(file, d)| json!({ "file": file, "line": d.line, "col": d.col, "message": d.message }))
                .collect();
            ToolOutput::json(json!({ "ok": list.is_empty(), "error_count": list.len(), "errors": list }))
        }
        "winter_get_diagnostics" => {
            let (proj, _, live) = load_project_live_or_disk(project_dir)?;
            let script_diags = WorldRuntime::validate_scripts(&proj);
            let mut warnings = Vec::new();
            if proj.mode != DimensionMode::Mode2D {
                if !proj.nodes.iter().any(|n| n.kind == NodeKind::Camera3D) {
                    warnings.push("No Camera3D in 3D scene (game target will fall back to editor camera)".to_string());
                }
                if !proj.nodes.iter().any(|n| n.kind == NodeKind::Light3D) {
                    warnings.push("No Light3D in 3D scene (using default directional fill)".to_string());
                }
            }
            for n in &proj.nodes {
                if let Some(ref s) = n.script {
                    if !proj.scripts.contains_key(s) {
                        warnings.push(format!("Node `{}` references missing script `{s}`", n.id));
                    }
                }
            }
            let console_errors: Vec<String> = if live {
                ipc::send_live(&IpcRequest::GetState)
                    .map(|r| r.console.into_iter().filter(|c| c.level == "error").map(|c| c.message).collect())
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let errors: Vec<Value> = script_diags
                .iter()
                .map(|(f, d)| json!({ "file": f, "line": d.line, "col": d.col, "message": d.message }))
                .collect();
            ToolOutput::json(json!({
                "ok": errors.is_empty() && console_errors.is_empty(),
                "live_studio_connected": live,
                "script_errors": errors,
                "console_errors": console_errors,
                "warnings": warnings
            }))
        }
        "winter_get_console" => {
            if let Some(r) = ipc::send_live(&IpcRequest::GetState) {
                if r.ok {
                    return ToolOutput::json(json!({ "live": true, "entries": r.console }));
                }
            }
            ToolOutput::json(json!({ "live": false, "entries": [] }))
        }
        "winter_clear_console" => {
            if let Some(r) = ipc::send_live(&IpcRequest::ClearConsole) {
                return ToolOutput::json(json!({ "ok": r.ok, "message": r.message }));
            }
            ToolOutput::json(json!({ "ok": true, "message": "No live Studio running" }))
        }
        "winter_play" => {
            if let Some(r) = ipc::send_live(&IpcRequest::Play) {
                return ToolOutput::json(json!({ "ok": r.ok, "playing": r.playing, "message": r.message }));
            }
            Err("Winter Studio is not open. Launch it with `winter dev` or use `winter_run_verification` for headless simulation.".into())
        }
        "winter_stop" => {
            if let Some(r) = ipc::send_live(&IpcRequest::Stop) {
                return ToolOutput::json(json!({ "ok": r.ok, "playing": r.playing, "message": r.message }));
            }
            ToolOutput::json(json!({ "ok": true, "playing": false, "message": "Stopped" }))
        }
        "winter_step" => {
            let steps = args.get("steps").and_then(|v| v.as_u64()).unwrap_or(1).min(600) as u32;
            let dt = args.get("dt").and_then(|v| v.as_f64()).unwrap_or(1.0 / 60.0) as f32;
            if let Some(r) = ipc::send_live(&IpcRequest::Step { steps, dt }) {
                if r.ok {
                    return ToolOutput::json(json!({ "ok": true, "live": true, "sim_time": r.sim_time, "message": r.message }));
                }
            }
            let (proj, _, _) = load_project_live_or_disk(project_dir)?;
            let mut rt = WorldRuntime::new(proj);
            for _ in 0..steps {
                rt.step(dt);
            }
            ToolOutput::json(json!({
                "ok": rt.errors.is_empty(),
                "live": false,
                "sim_time": rt.time,
                "hud": rt.hud_lines,
                "errors": rt.errors
            }))
        }
        "winter_screenshot" => {
            let target = args.get("target").and_then(|v| v.as_str()).unwrap_or("scene");
            let width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(800) as u32;
            let height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(450) as u32;
            let out_arg = args.get("out").and_then(|v| v.as_str()).map(str::to_string);

            if let Some(r) = ipc::send_live(&IpcRequest::Screenshot {
                target: target.to_string(),
                out_path: out_arg.clone(),
            }) {
                if r.ok {
                    let meta = json!({
                        "ok": true,
                        "target": target,
                        "live": true,
                        "out_path": r.out_path,
                        "message": r.message
                    });
                    return Ok(ToolOutput {
                        text: serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?,
                        image_base64: r.png_base64,
                        image_mime: Some("image/png".into()),
                    });
                }
            }

            let (proj, dir, _) = load_project_live_or_disk(project_dir)?;
            let mut rt = WorldRuntime::new(proj);
            if target == "game" {
                let steps = args.get("steps").and_then(|v| v.as_u64()).unwrap_or(2) as u32;
                for _ in 0..steps {
                    rt.step(1.0 / 60.0);
                }
            }
            let view = if target == "game" { RenderView::GameCamera } else { RenderView::Editor };
            let fb = render_project(
                &rt.project,
                &RenderOptions {
                    width,
                    height,
                    view,
                    editor_cam: EditorCamera::default(),
                    selected_id: None,
                    gizmo_mode: GizmoMode::Move,
                    show_grid: target != "game",
                    show_gizmos: target == "viewport",
                    hud_lines: &rt.hud_lines,
                    particles: &rt.particles,
                    time: rt.time,
                },
            );
            let out_path = out_arg
                .map(PathBuf::from)
                .unwrap_or_else(|| dir.join(".winter").join(format!("shot-{target}.png")));
            fb.save_png(&out_path)?;
            let b64 = encode_base64(&fb.to_png_bytes()?);
            let meta = json!({
                "ok": true,
                "target": target,
                "live": false,
                "width": fb.width,
                "height": fb.height,
                "out_path": out_path.display().to_string(),
                "hud": rt.hud_lines
            });
            Ok(ToolOutput {
                text: serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?,
                image_base64: Some(b64),
                image_mime: Some("image/png".into()),
            })
        }
        "winter_run_verification" => run_verification(args, project_dir),
        "winter_generate_sfx" => {
            let (_, dir, _) = load_project_live_or_disk(project_dir)?;
            let preset = args.get("preset").and_then(|v| v.as_str()).unwrap_or("coin");
            let seed = args.get("seed").and_then(|v| v.as_u64()).unwrap_or(42);
            let out_rel = args
                .get("out")
                .and_then(|v| v.as_str())
                .map(PathBuf::from)
                .unwrap_or_else(|| dir.join("assets").join("sfx").join(format!("{preset}.wav")));
            sfx::write_wav(&out_rel, preset, seed)?;
            ToolOutput::json(json!({
                "ok": true,
                "preset": preset,
                "path": out_rel.display().to_string(),
                "available_presets": sfx::SFX_PRESETS
            }))
        }
        _ => Err(format!("Unknown Winter Engine tool `{name}`")),
    }
}

fn normalize_tool_name(name: &str) -> String {
    let s = name.trim().to_ascii_lowercase().replace('-', "_");
    if s.starts_with("winter_") {
        s
    } else if let Some(rest) = s.strip_prefix("summer_") {
        format!("winter_{rest}")
    } else {
        format!("winter_{s}")
    }
}

fn normalize_script_key(raw: &str) -> String {
    let s = raw.trim().replace('\\', "/");
    if s.starts_with("scripts/") {
        s
    } else {
        format!("scripts/{}", s.trim_start_matches('/'))
    }
}

fn add_node_from_args(proj: &mut Project, args: &Value) -> Result<SceneNode, String> {
    let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("Node");
    let kind_s = args.get("kind").and_then(|v| v.as_str()).unwrap_or("Mesh3D");
    let kind = NodeKind::from_str_flex(kind_s).ok_or_else(|| format!("unknown node kind `{kind_s}`"))?;
    let mut node = SceneNode::new(name, kind);
    node.id = proj.unique_id(name);

    if let Some(p) = args.get("parent").and_then(|v| v.as_str()) {
        node.parent = Some(p.to_string()).filter(|s| !s.is_empty());
    }
    if let Some(v) = args.get("position").or_else(|| args.get("pos")).and_then(parse_vec3) {
        node.position = v;
    }
    if let Some(v) = args.get("rotation").or_else(|| args.get("rot")).and_then(parse_vec3) {
        node.rotation = v;
    }
    if let Some(v) = args.get("scale").and_then(parse_vec3) {
        node.scale = v;
    }
    if let Some(m) = args.get("mesh").and_then(|v| v.as_str()) {
        node.mesh = MeshShape::from_str_flex(m).ok_or_else(|| format!("unknown mesh `{m}`"))?;
    }
    if let Some(c) = args.get("color").and_then(parse_color) {
        node.color = c;
    }
    if let Some(t) = args.get("text").and_then(|v| v.as_str()) {
        node.text = t.to_string();
    }
    if let Some(sc) = args.get("script").and_then(|v| v.as_str()) {
        node.script = Some(normalize_script_key(sc));
    }
    if let Some(props) = args.get("props").and_then(|v| v.as_object()) {
        for (k, v) in props {
            node.set_prop(k, v)?;
        }
    }
    proj.nodes.push(node.clone());
    Ok(node)
}

fn apply_world_prop(proj: &mut Project, args: &Value) -> Result<(), String> {
    let apply_one = |proj: &mut Project, k: &str, v: &Value| -> Result<(), String> {
        match k {
            "mode" => {
                let s = v.as_str().ok_or("mode must be string")?;
                proj.mode = match s.to_ascii_lowercase().as_str() {
                    "2d" => DimensionMode::Mode2D,
                    "hybrid" | "2d+3d" => DimensionMode::Hybrid,
                    _ => DimensionMode::Mode3D,
                };
            }
            "gravity" => proj.world.gravity = v.as_f64().ok_or("gravity must be number")? as f32,
            "show_grid" => proj.world.show_grid = v.as_bool().ok_or("show_grid must be bool")?,
            "sky_top" => proj.world.sky_top = parse_color(v).ok_or("invalid sky_top color")?,
            "sky_bottom" => proj.world.sky_bottom = parse_color(v).ok_or("invalid sky_bottom color")?,
            "ambient_strength" => proj.world.ambient_strength = v.as_f64().ok_or("must be number")? as f32,
            "fog_density" => proj.world.fog_density = v.as_f64().ok_or("must be number")? as f32,
            _ => {}
        }
        Ok(())
    };
    if let Some(props) = args.get("props").and_then(|v| v.as_object()) {
        for (k, v) in props {
            apply_one(proj, k, v)?;
        }
    } else if let (Some(k), Some(v)) = (args.get("prop").and_then(|x| x.as_str()), args.get("value")) {
        apply_one(proj, k, v)?;
    }
    Ok(())
}

fn run_verification(args: &Value, project_dir: &Path) -> Result<ToolOutput, String> {
    let (proj, dir, _) = load_project_live_or_disk(project_dir)?;
    let mut rt = WorldRuntime::new(proj);
    let dt = args.get("dt").and_then(|v| v.as_f64()).unwrap_or(1.0 / 60.0) as f32;
    let default_steps = args.get("steps").and_then(|v| v.as_u64()).unwrap_or(30) as u32;

    if let Some(actions) = args.get("actions").and_then(|v| v.as_array()) {
        for act in actions {
            let kind = act.get("op").or_else(|| act.get("action")).and_then(|v| v.as_str()).unwrap_or("step");
            match kind {
                "press" | "key_down" => {
                    if let Some(k) = act.get("key").and_then(|v| v.as_str()) {
                        rt.input.press(k);
                    }
                    let frames = act.get("frames").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
                    for _ in 0..frames {
                        rt.step(dt);
                    }
                }
                "release" | "key_up" => {
                    if let Some(k) = act.get("key").and_then(|v| v.as_str()) {
                        rt.input.release(k);
                    }
                }
                "tap" | "key" => {
                    if let Some(k) = act.get("key").and_then(|v| v.as_str()) {
                        rt.input.press(k);
                        rt.step(dt);
                        rt.input.release(k);
                    }
                }
                _ => {
                    let frames = act.get("frames").and_then(|v| v.as_u64()).unwrap_or(10) as u32;
                    for _ in 0..frames {
                        rt.step(dt);
                    }
                }
            }
        }
    } else {
        for _ in 0..default_steps {
            rt.step(dt);
        }
    }

    let mut assertion_results = Vec::new();
    let mut all_passed = rt.errors.is_empty();
    if let Some(asserts) = args.get("asserts").and_then(|v| v.as_array()) {
        for a in asserts {
            let kind = a.get("kind").and_then(|v| v.as_str()).unwrap_or("exists");
            let ok = match kind {
                "exists" => {
                    let target = a.get("node").and_then(|v| v.as_str()).unwrap_or("");
                    rt.project.find_node(target).is_some()
                }
                "not_exists" => {
                    let target = a.get("node").and_then(|v| v.as_str()).unwrap_or("");
                    rt.project.find_node(target).is_none()
                }
                "var_gte" => {
                    let key = a.get("var").and_then(|v| v.as_str()).unwrap_or("");
                    let min_v = a.get("value").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    rt.vars.get(key).map(|v| v.as_num() >= min_v).unwrap_or(false)
                }
                "pos_moved" => {
                    let target = a.get("node").and_then(|v| v.as_str()).unwrap_or("");
                    let axis = a.get("axis").and_then(|v| v.as_str()).unwrap_or("x");
                    let min_delta = a.get("min").and_then(|v| v.as_f64()).unwrap_or(0.05) as f32;
                    rt.project
                        .find_node(target)
                        .map(|n| match axis {
                            "y" => n.position.y.abs() >= min_delta,
                            "z" => n.position.z.abs() >= min_delta,
                            _ => n.position.x.abs() >= min_delta,
                        })
                        .unwrap_or(false)
                }
                _ => true,
            };
            if !ok {
                all_passed = false;
            }
            assertion_results.push(json!({ "kind": kind, "passed": ok }));
        }
    }

    let capture = args.get("screenshot").and_then(|v| v.as_bool()).unwrap_or(true);
    let mut b64_img = None;
    let mut shot_path = None;
    if capture {
        let fb = render_project(
            &rt.project,
            &RenderOptions {
                width: 800,
                height: 450,
                view: RenderView::GameCamera,
                editor_cam: EditorCamera::default(),
                selected_id: None,
                gizmo_mode: GizmoMode::Move,
                show_grid: true,
                show_gizmos: false,
                hud_lines: &rt.hud_lines,
                particles: &rt.particles,
                time: rt.time,
            },
        );
        let p = dir.join(".winter").join("verify-frame.png");
        fb.save_png(&p)?;
        shot_path = Some(p.display().to_string());
        b64_img = Some(encode_base64(&fb.to_png_bytes()?));
    }

    let vars_json: serde_json::Map<String, Value> = rt
        .vars
        .iter()
        .map(|(k, v)| {
            let jv = match v {
                Val::Num(n) => json!(n),
                Val::Bool(b) => json!(b),
                other => json!(other.display_str()),
            };
            (k.clone(), jv)
        })
        .collect();

    let payload = json!({
        "ok": all_passed,
        "frames_stepped": rt.frame,
        "sim_time": rt.time,
        "errors": rt.errors,
        "sfx_triggered": rt.sfx_events,
        "hud": rt.hud_lines,
        "vars": vars_json,
        "assertions": assertion_results,
        "screenshot_path": shot_path
    });

    Ok(ToolOutput {
        text: serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?,
        image_base64: b64_img,
        image_mime: Some("image/png".into()),
    })
}
