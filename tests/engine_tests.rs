use serde_json::json;
use winter_engine::connect::{self, AgentKind};
use winter_engine::math::{parse_color, parse_vec3, Color, Vec3};
use winter_engine::ops;
use winter_engine::physics::WorldRuntime;
use winter_engine::render::{render_project, EditorCamera, GizmoMode, RenderOptions, RenderView};
use winter_engine::script::{compile_script, extract_exports};
use winter_engine::templates::{self, TEMPLATES};

#[test]
fn parses_summer_variants_and_json() {
    assert_eq!(parse_vec3(&json!("Vector3(1.5, 2, -3)")), Some(Vec3::new(1.5, 2.0, -3.0)));
    assert_eq!(parse_vec3(&json!([4, 5, 6])), Some(Vec3::new(4.0, 5.0, 6.0)));
    assert_eq!(parse_color(&json!("#38BDF8")), Some(Color::from_u8(0x38, 0xBD, 0xF8, 255)));
    assert_eq!(
        parse_color(&json!("Color(0.5, 0.25, 1, 0.8)")),
        Some(Color::rgba(0.5, 0.25, 1.0, 0.8))
    );
}

#[test]
fn all_templates_compile_and_render_cleanly() {
    for tpl in TEMPLATES {
        let (proj, soul) = templates::build_template(tpl.id, None);
        assert!(!soul.is_empty());
        let errs = WorldRuntime::validate_scripts(&proj);
        assert!(errs.is_empty(), "template {} had script errors: {:?}", tpl.id, errs);

        let mut rt = WorldRuntime::new(proj);
        for _ in 0..10 {
            rt.step(1.0 / 60.0);
        }
        assert!(rt.errors.is_empty(), "runtime errors in {}: {:?}", tpl.id, rt.errors);

        let fb = render_project(
            &rt.project,
            &RenderOptions {
                width: 320,
                height: 180,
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
        let png = fb.to_png_bytes().expect("png encode");
        assert!(png.starts_with(b"\x89PNG"));
        assert!(png.len() > 200);
    }
}

#[test]
fn hierarchical_transforms_particles_raycast_and_picking_work() {
    let (proj, _) = templates::build_template("3d-platformer", None);
    // Child visor inherits player's world position
    let p_pos = proj.world_position("player");
    let v_pos = proj.world_position("player_visor");
    assert!((v_pos.x - p_pos.x).abs() < 0.01);
    assert!(v_pos.y > p_pos.y);

    // Viewport picking hits center snow_ground
    let opts = RenderOptions {
        width: 320,
        height: 180,
        view: RenderView::Editor,
        editor_cam: EditorCamera::default(),
        selected_id: None,
        gizmo_mode: GizmoMode::Move,
        show_grid: true,
        show_gizmos: true,
        hud_lines: &[],
        particles: &[],
        time: 0.0,
    };
    let hit = winter_engine::render::pick_node_at(&proj, &opts, 160.0, 110.0);
    assert!(hit.is_some());

    // Raycast + particles + math in WorldRuntime
    let mut rt = WorldRuntime::new(proj);
    rt.emit_burst(Vec3::new(0.0, 2.0, 0.0), Color::FROST, 12, 2.5, false);
    assert_eq!(rt.particles.len(), 12);
    for _ in 0..15 {
        rt.step(1.0 / 60.0);
    }
    assert!(rt.raycast(Vec3::new(0.0, 5.0, 0.0), Vec3::new(0.0, -1.0, 0.0), 20.0, None).is_some());
}

#[test]
fn winterscript_2_exports_dicts_terrain_scenes_and_web_export() {
    let src = r#"
@export speed = 9.5
@export jump = 12.0
fn on_ready() {
    let stats = { hp: 100, tag: "hero" }
    stats.hp = 85
    let items = [1, 2, 3]
    let sum = 0
    for x in items {
        sum += x
    }
    set_var("hp", stats.hp)
    set_var("sum", sum)
}
"#;
    assert_eq!(extract_exports(src), vec![("speed".into(), 9.5), ("jump".into(), 12.0)]);
    assert!(compile_script(src).is_ok());

    let tmp = std::env::temp_dir().join(format!("winter-v3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    ops::execute_tool("winter_projects_create_local", &json!({ "dir": ".", "template": "3d-platformer" }), &tmp).unwrap();
    ops::execute_tool("winter_generate_terrain", &json!({ "name": "Hills", "height": 2.0 }), &tmp).unwrap();
    ops::execute_tool("winter_create_scene", &json!({ "name": "level_2", "template": "2d-arcade" }), &tmp).unwrap();
    ops::execute_tool("winter_switch_scene", &json!({ "name": "level_2" }), &tmp).unwrap();
    let scenes = ops::execute_tool("winter_list_scenes", &json!({}), &tmp).unwrap();
    assert!(scenes.text.contains("level_2"));

    let exp = ops::execute_tool("winter_export_web", &json!({ "out": "dist/index.html" }), &tmp).unwrap();
    assert!(exp.text.contains("web-html5"));
    let html = std::fs::read_to_string(tmp.join("dist").join("index.html")).unwrap();
    assert!(html.contains("<!doctype html>"));
    assert!(html.contains("Winter Engine"));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn winterscript_diagnostics_catch_syntax_errors() {
    let bad = "fn on_ready() {\n  let x = \n}";
    let err = compile_script(bad).expect_err("should fail");
    assert!(err.line >= 2);
}

#[test]
fn verification_ladder_runs_end_to_end() {
    let tmp = std::env::temp_dir().join(format!("winter-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // 1. Create project
    let res = ops::execute_tool(
        "winter_projects_create_local",
        &json!({ "dir": ".", "template": "3d-platformer", "name": "test-frost" }),
        &tmp,
    )
    .unwrap();
    assert!(res.text.contains("test-frost"));

    // 2. Add a node & update prop using Summer-style Vector3 string
    ops::execute_tool(
        "winter_add_node",
        &json!({ "name": "IceBeacon", "kind": "Mesh3D", "mesh": "cone", "position": "Vector3(2, 1, 0)", "color": "#38bdf8" }),
        &tmp,
    )
    .unwrap();

    // 3. Diagnostics & script errors
    let diag = ops::execute_tool("winter_get_diagnostics", &json!({}), &tmp).unwrap();
    assert!(diag.text.contains("\"ok\": true"));

    // 4. Screenshot returns PNG bytes & base64
    let shot = ops::execute_tool("winter_screenshot", &json!({ "target": "game", "width": 320, "height": 180 }), &tmp).unwrap();
    assert!(shot.image_base64.is_some());

    // 5. Run verification with simulated right+jump input
    let verify = ops::execute_tool(
        "winter_run_verification",
        &json!({
            "actions": [
                { "op": "press", "key": "d", "frames": 25 },
                { "op": "tap", "key": "space" },
                { "op": "step", "frames": 10 }
            ],
            "asserts": [
                { "kind": "exists", "node": "player" },
                { "kind": "pos_moved", "node": "player", "axis": "x", "min": 0.5 }
            ]
        }),
        &tmp,
    )
    .unwrap();
    assert!(verify.text.contains("\"ok\": true"), "verify output: {}", verify.text);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn project_scoped_agent_connector_writes_clean_configs() {
    let tmp = std::env::temp_dir().join(format!("winter-conn-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    for kind in [AgentKind::ClaudeCode, AgentKind::Cursor, AgentKind::VsCode] {
        let msg = connect::connect(kind, Some(&tmp), false).unwrap();
        assert!(msg.contains("Connected"));
    }
    assert!(tmp.join(".mcp.json").exists());
    assert!(tmp.join(".cursor").join("mcp.json").exists());
    assert!(tmp.join(".vscode").join("mcp.json").exists());

    // CLI-only mode writes AGENTS.md
    let cli_msg = connect::connect(AgentKind::Codex, Some(&tmp), true).unwrap();
    assert!(cli_msg.contains("AGENTS.md"));
    assert!(tmp.join("AGENTS.md").exists());

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn ops_search_finds_relevant_tools() {
    let matches = ops::search_ops("screenshot");
    assert!(matches.iter().any(|m| m.slug == "winter_screenshot"));
    assert!(!ops::search_ops("verify").is_empty());
    assert!(ops::search_ops("import").iter().any(|m| m.slug == "winter_import_model"));
    assert!(ops::search_ops("image").iter().any(|m| m.slug == "winter_import_image"));
}

#[test]
fn modeling_studio_sculpt_topology_and_formats_work() {
    use winter_engine::mesh_gen;
    use winter_engine::modeling::{self, EditableMesh, SculptBrush};
    use winter_engine::scene::{MeshShape, NodeKind, SceneNode};

    let mut n = SceneNode::new("Cube", NodeKind::Mesh3D);
    n.mesh = MeshShape::Box;
    let mut mesh = EditableMesh::from_mesh_data("TestCube", &mesh_gen::build_high_poly_mesh(&n));
    let orig_tris = mesh.tris.len();
    assert!(orig_tris >= 12);

    // Raycast hit
    let hit = mesh.raycast_surface(Vec3::new(0.0, 0.0, 4.0), Vec3::new(0.0, 0.0, -1.0));
    assert!(hit.is_some());
    let (hp, hn, fi) = hit.unwrap();

    // Sculpt brush inflates geometry outward
    let before = mesh.vertices.clone();
    mesh.apply_sculpt_brush(hp, hn, Vec3::ZERO, SculptBrush::Inflate, 0.45, 0.8, true);
    assert_ne!(before, mesh.vertices);

    // Extrude & Inset
    let t_before = mesh.tris.len();
    let extruded = mesh.extrude_faces(&[fi], 0.2);
    assert_eq!(extruded.len(), 1);
    assert!(mesh.tris.len() > t_before);
    let t_before_inset = mesh.tris.len();
    let inset = mesh.inset_faces(&extruded, 0.3);
    assert_eq!(inset.len(), 1);
    assert!(mesh.tris.len() > t_before_inset);

    // Subdivide & Mirror
    let t_before_sub = mesh.tris.len();
    mesh.subdivide(true);
    assert_eq!(mesh.tris.len(), t_before_sub * 4);
    mesh.apply_twist(25.0);
    mesh.apply_taper(0.15);

    // OBJ roundtrip
    let obj = mesh.to_obj_string();
    let from_obj = modeling::parse_obj("RoundOBJ", &obj).expect("parse obj");
    assert_eq!(from_obj.tris.len(), mesh.tris.len());

    // Binary STL roundtrip
    let stl = mesh.to_stl_bytes();
    let from_stl = modeling::parse_stl("RoundSTL", &stl).expect("parse stl");
    assert_eq!(from_stl.tris.len(), mesh.tris.len());

    // Minimal valid GLB (1 triangle)
    let mut bin = Vec::new();
    for v in [0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        bin.extend_from_slice(&v.to_le_bytes());
    }
    let gltf_json = format!(
        r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{}}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":{}}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}}}}]}}]}}"#,
        bin.len(),
        bin.len()
    );
    let mut jb = gltf_json.into_bytes();
    while jb.len() % 4 != 0 { jb.push(b' '); }
    while bin.len() % 4 != 0 { bin.push(0); }
    let total = 12 + 8 + jb.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total as u32).to_le_bytes());
    glb.extend_from_slice(&(jb.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&jb);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"BIN\0");
    glb.extend_from_slice(&bin);
    let from_glb = modeling::parse_glb("TriGLB", &glb).expect("parse glb");
    assert_eq!(from_glb.tris.len(), 1);
}

#[test]
fn illustration_studio_layers_symmetry_and_imports_work() {
    use winter_engine::illustrate::{BlendMode, CanvasDoc, SymmetryMode};

    let mut doc = CanvasDoc::new(64, 64);
    assert_eq!(doc.layers.len(), 2);

    // Stroke with X symmetry paints both left & right sides
    doc.push_undo();
    doc.stroke_segment(12.0, 32.0, 14.0, 32.0, [255, 80, 120, 255], 4.0, 0.9, 1.0, false, false, SymmetryMode::MirrorX);
    let left_col = doc.sample_color(12.0, 32.0).unwrap();
    let right_col = doc.sample_color(52.0, 32.0).unwrap();
    assert!(left_col[0] > 200 && right_col[0] > 200);

    // Undo restores previous active layer
    assert!(doc.undo());
    assert!(doc.redo());

    // Add glow layer + shapes + flood fill
    doc.add_layer("Glow");
    doc.layers[doc.active_layer].blend = BlendMode::Add;
    doc.draw_rect_shape(20.0, 20.0, 44.0, 44.0, [40, 180, 255, 255], 2.0, true);
    doc.draw_ellipse_shape(24.0, 24.0, 40.0, 40.0, [255, 220, 80, 255], 2.0, false);
    doc.flood_fill(2, 2, [20, 30, 50, 255], 10);

    // PNG export + import as layer + MCP import_model & import_image roundtrip
    let tmp = std::env::temp_dir().join(format!("winter-studio-io-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let png_path = tmp.join("hero_sprite.png");
    doc.export_png(&png_path).expect("export png");
    assert!(png_path.exists());
    let before_layers = doc.layers.len();
    doc.import_image_as_layer(&png_path).expect("import png layer");
    assert_eq!(doc.layers.len(), before_layers + 1);

    // Test MCP winter_import_model (.stl) & winter_import_image (.png)
    let stl_path = tmp.join("crystal.stl");
    let mut cube = winter_engine::scene::SceneNode::new("Crystal", winter_engine::scene::NodeKind::Mesh3D);
    cube.mesh = winter_engine::scene::MeshShape::Cone;
    let em = winter_engine::modeling::EditableMesh::from_mesh_data(
        "Crystal",
        &winter_engine::mesh_gen::build_high_poly_mesh(&cube),
    );
    std::fs::write(&stl_path, em.to_stl_bytes()).unwrap();

    ops::execute_tool("winter_projects_create_local", &json!({ "dir": ".", "template": "3d-platformer" }), &tmp).unwrap();
    let m_res = ops::execute_tool(
        "winter_import_model",
        &json!({ "path": stl_path.to_string_lossy(), "name": "ImportedCrystal" }),
        &tmp,
    )
    .expect("import stl via mcp");
    assert!(m_res.text.contains("importedcrystal"), "model res: {}", m_res.text);

    let i_res = ops::execute_tool(
        "winter_import_image",
        &json!({ "path": png_path.to_string_lossy(), "name": "HeroSprite" }),
        &tmp,
    )
    .expect("import image via mcp");
    assert!(i_res.text.contains("herosprite"), "image res: {}", i_res.text);
    assert!(tmp.join("assets").join("sprites").join("hero_sprite.png").exists());

    let _ = std::fs::remove_dir_all(&tmp);
}
