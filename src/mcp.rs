//! Standard JSON-RPC 2.0 stdio Model Context Protocol (MCP) server for Winter Engine (`winter mcp`).
use crate::ops;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

pub fn serve(project_dir: Option<PathBuf>) -> Result<(), String> {
    let dir = project_dir
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let stdin = io::stdin();
    let mut stdout = io::stdout();

    for line in stdin.lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": format!("parse error: {e}") }
                });
                writeln!(stdout, "{err}").map_err(|e| e.to_string())?;
                stdout.flush().map_err(|e| e.to_string())?;
                continue;
            }
        };

        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(Value::Null);

        if id.is_none() {
            continue;
        }

        let resp = match method {
            "initialize" => {
                let proto = params
                    .get("protocolVersion")
                    .and_then(|v| v.as_str())
                    .unwrap_or("2024-11-05");
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "protocolVersion": proto,
                        "capabilities": { "tools": {} },
                        "serverInfo": { "name": "winter-engine", "version": env!("CARGO_PKG_VERSION") },
                        "instructions": "You are connected to Winter Engine (pure-Rust 2D & 3D AI game engine). Follow the Summer-style Verification Ladder: inspect with `winter_get_project_context` & `winter_get_scene`, build with `winter_add_node`/`winter_set_prop`/`winter_write_script`/`winter_batch`, check `winter_get_script_errors` & `winter_get_diagnostics`, inspect visually with `winter_screenshot`, and test gameplay with `winter_run_verification`."
                    }
                })
            }
            "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
            "tools/list" => json!({ "jsonrpc": "2.0", "id": id, "result": { "tools": tool_defs() } }),
            "tools/call" => {
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let result = match ops::execute_tool(name, &args, &dir) {
                    Ok(out) => {
                        let mut content = vec![json!({ "type": "text", "text": out.text })];
                        if let (Some(data), Some(mime)) = (out.image_base64, out.image_mime) {
                            content.push(json!({ "type": "image", "data": data, "mimeType": mime }));
                        }
                        json!({ "content": content })
                    }
                    Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
                };
                json!({ "jsonrpc": "2.0", "id": id, "result": result })
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("unknown method: {method}") }
            }),
        };

        writeln!(stdout, "{resp}").map_err(|e| e.to_string())?;
        stdout.flush().map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn tool_defs() -> Vec<Value> {
    vec![
        json!({
            "name": "winter_get_project_context",
            "description": "Read active project metadata, .winter memory (GameSoul, build-plan, decisions), scripts, and engine capabilities.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "winter_list_templates",
            "description": "List built-in 2D and 3D starter game templates.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "winter_projects_create_local",
            "description": "Create a new Winter Engine project from a template (3d-platformer, 2d-arcade, 3d-arena, 2d-topdown, blank).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "dir": { "type": "string", "description": "Target directory path (relative or absolute)" },
                    "template": { "type": "string", "description": "Template id" },
                    "name": { "type": "string", "description": "Optional project name" }
                }
            }
        }),
        json!({
            "name": "winter_update_memory",
            "description": "Write or update .winter project memory files (soul, plan, decisions, or custom topic).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "key": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["key", "content"]
            }
        }),
        json!({
            "name": "winter_get_scene",
            "description": "Inspect the full active 2D/3D scene tree, world settings, and scripts.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "winter_add_node",
            "description": "Add a 2D or 3D node (Mesh3D, Light3D, Camera3D, Node3D, Rect2D, Circle2D, Text2D, Sprite2D, Camera2D, Node2D, Particles, AudioSource).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "kind": { "type": "string" },
                    "parent": { "type": "string" },
                    "position": { "description": "[x,y,z] or \"Vector3(x,y,z)\"" },
                    "rotation": { "description": "[x,y,z] degrees or \"Vector3(x,y,z)\"" },
                    "scale": { "description": "[x,y,z] or \"Vector3(x,y,z)\"" },
                    "mesh": { "type": "string", "description": "box, sphere, plane, cylinder, capsule, cone, torus" },
                    "color": { "description": "#hex or \"Color(r,g,b,a)\"" },
                    "text": { "type": "string" },
                    "script": { "type": "string" },
                    "props": { "type": "object" }
                },
                "required": ["name", "kind"]
            }
        }),
        json!({
            "name": "winter_set_prop",
            "description": "Set one or more properties on a scene node (or \"world\") by id or name.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string", "description": "Node id, node name, or \"world\"" },
                    "prop": { "type": "string" },
                    "value": {},
                    "props": { "type": "object" }
                },
                "required": ["node"]
            }
        }),
        json!({
            "name": "winter_remove_node",
            "description": "Remove a node from the scene by id or name.",
            "inputSchema": {
                "type": "object",
                "properties": { "node": { "type": "string" } },
                "required": ["node"]
            }
        }),
        json!({
            "name": "winter_duplicate_node",
            "description": "Duplicate an existing scene node with a slight offset.",
            "inputSchema": {
                "type": "object",
                "properties": { "node": { "type": "string" } },
                "required": ["node"]
            }
        }),
        json!({
            "name": "winter_generate_terrain",
            "description": "Generate a procedural 3D heightmap terrain mesh with altitude shading and collision.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "seed": { "type": "integer" },
                    "size": { "type": "number" },
                    "height": { "type": "number" },
                    "subdiv": { "type": "integer" }
                }
            }
        }),
        json!({
            "name": "winter_import_model",
            "description": "Import a 3D model (.obj, .stl, .glb, .gltf) normalized as a Mesh3D node.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "name": { "type": "string" },
                    "position": {},
                    "color": {}
                },
                "required": ["path"]
            }
        }),
        json!({
            "name": "winter_import_image",
            "description": "Import a 2D image (.png, .jpg, .bmp, .webp) into assets/sprites and add a textured Sprite2D node.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "name": { "type": "string" },
                    "position": {}
                },
                "required": ["path"]
            }
        }),
        json!({
            "name": "winter_list_scenes",
            "description": "List all scenes in the current project.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "winter_create_scene",
            "description": "Create a new scene inside the project.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "template": { "type": "string" }
                },
                "required": ["name"]
            }
        }),
        json!({
            "name": "winter_switch_scene",
            "description": "Switch the active scene in the project.",
            "inputSchema": {
                "type": "object",
                "properties": { "name": { "type": "string" } },
                "required": ["name"]
            }
        }),
        json!({
            "name": "winter_export_web",
            "description": "Export a standalone playable single-file HTML5 Web game.",
            "inputSchema": {
                "type": "object",
                "properties": { "out": { "type": "string" } }
            }
        }),
        json!({
            "name": "winter_reparent_node",
            "description": "Change a node's parent id (empty string for root).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "parent": { "type": "string" }
                },
                "required": ["node"]
            }
        }),
        json!({
            "name": "winter_clear_scene",
            "description": "Clear all nodes from the scene and optionally switch dimension mode (2d, 3d, hybrid).",
            "inputSchema": {
                "type": "object",
                "properties": { "mode": { "type": "string" } }
            }
        }),
        json!({
            "name": "winter_batch",
            "description": "Apply multiple scene/script operations atomically in one call.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ops": { "type": "array", "items": { "type": "object" } }
                },
                "required": ["ops"]
            }
        }),
        json!({
            "name": "winter_write_script",
            "description": "Write a WinterScript (.ws) file, optionally attach it to a node, and immediately check syntax.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "code": { "type": "string" },
                    "attach_to": { "type": "string" }
                },
                "required": ["path", "code"]
            }
        }),
        json!({
            "name": "winter_read_script",
            "description": "Read a WinterScript (.ws) file from the project.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }
        }),
        json!({
            "name": "winter_get_script_errors",
            "description": "Compile all WinterScript files in the project and return line/column errors.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "winter_get_diagnostics",
            "description": "Run project-wide diagnostics across scripts, cameras, lights, and runtime console.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "winter_get_console",
            "description": "Read live console logs and runtime errors from Winter Studio.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "winter_clear_console",
            "description": "Clear live console logs in Winter Studio.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "winter_play",
            "description": "Start live playtesting inside the open Winter Studio window.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "winter_stop",
            "description": "Stop live playtesting and reset to edited scene state.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "winter_step",
            "description": "Step simulation by N frames (live in Studio or headlessly).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "steps": { "type": "integer" },
                    "dt": { "type": "number" }
                }
            }
        }),
        json!({
            "name": "winter_screenshot",
            "description": "Capture actual rendered PNG pixels from viewport, scene, or game camera.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": { "type": "string", "enum": ["viewport", "scene", "game"] },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" },
                    "out": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "winter_run_verification",
            "description": "Run a disposable headless simulation probe with scripted inputs (press/tap/step), assertions, and screenshot capture.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "steps": { "type": "integer" },
                    "dt": { "type": "number" },
                    "actions": { "type": "array", "items": { "type": "object" } },
                    "asserts": { "type": "array", "items": { "type": "object" } },
                    "screenshot": { "type": "boolean" }
                }
            }
        }),
        json!({
            "name": "winter_generate_sfx",
            "description": "Generate a procedural WAV sound effect (jump, coin, laser, hit, explosion, powerup, click, step, win, frost).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "preset": { "type": "string" },
                    "seed": { "type": "integer" },
                    "out": { "type": "string" }
                }
            }
        }),
    ]
}
