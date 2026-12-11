//! Built-in 2D & 3D starter game templates with playable WinterScript logic.
use crate::math::{Color, Vec3};
use crate::scene::{DimensionMode, MeshShape, NodeKind, Project, SceneNode};

pub struct TemplateInfo {
    pub id: &'static str,
    pub title: &'static str,
    pub mode: DimensionMode,
    pub description: &'static str,
}

pub const TEMPLATES: &[TemplateInfo] = &[
    TemplateInfo {
        id: "3d-platformer",
        title: "Frost Peak (3D Platformer)",
        mode: DimensionMode::Mode3D,
        description: "3D snowy platformer with physics, jumping, collectible crystals, and follow camera",
    },
    TemplateInfo {
        id: "2d-arcade",
        title: "Glacier Dash (2D Arcade)",
        mode: DimensionMode::Mode2D,
        description: "Crisp 2D arcade star collector & meteor dodger with WASD/Arrows",
    },
    TemplateInfo {
        id: "3d-arena",
        title: "Snowball Arena (3D Shooter)",
        mode: DimensionMode::Mode3D,
        description: "3D arena where you fire snowballs (Space) at patrolling targets",
    },
    TemplateInfo {
        id: "2d-topdown",
        title: "Ice Cavern (2D Top-Down)",
        mode: DimensionMode::Mode2D,
        description: "2D top-down explorer with pillars and glowing frost gems",
    },
    TemplateInfo {
        id: "blank",
        title: "Blank Winter Canvas",
        mode: DimensionMode::Mode3D,
        description: "Minimal clean 3D scene with sun light, floor, and camera",
    },
];

pub fn build_template(id: &str, project_name: Option<&str>) -> (Project, String) {
    let key = id.trim().to_ascii_lowercase();
    match key.as_str() {
        "2d-arcade" | "2d" | "arcade" => build_2d_arcade(project_name.unwrap_or("glacier-dash")),
        "3d-arena" | "arena" | "shooter" => build_3d_arena(project_name.unwrap_or("snowball-arena")),
        "2d-topdown" | "topdown" => build_2d_topdown(project_name.unwrap_or("ice-cavern")),
        "blank" | "empty" => build_blank(project_name.unwrap_or("winter-game")),
        _ => build_3d_platformer(project_name.unwrap_or("frost-peak")),
    }
}

fn build_3d_platformer(name: &str) -> (Project, String) {
    let mut proj = Project {
        name: name.into(),
        mode: DimensionMode::Mode3D,
        ..Default::default()
    };

    let mut sun = SceneNode::new("Sun", NodeKind::Light3D);
    sun.position = Vec3::new(8.0, 14.0, 8.0);
    sun.rotation = Vec3::new(-50.0, 35.0, 0.0);
    sun.light_intensity = 1.25;
    proj.nodes.push(sun);

    let mut cam = SceneNode::new("Camera", NodeKind::Camera3D);
    cam.id = "main_camera".into();
    cam.position = Vec3::new(0.0, 5.5, 11.5);
    cam.rotation = Vec3::new(-18.0, 0.0, 0.0);
    proj.nodes.push(cam);

    let mut floor = SceneNode::new("SnowGround", NodeKind::Mesh3D);
    floor.id = "snow_ground".into();
    floor.mesh = MeshShape::Box;
    floor.position = Vec3::new(0.0, -0.5, 0.0);
    floor.scale = Vec3::new(22.0, 1.0, 22.0);
    floor.color = Color::rgba(0.78, 0.88, 0.96, 1.0);
    floor.physics.enabled = true;
    floor.physics.is_static = true;
    proj.nodes.push(floor);

    for (idx, pos, col) in [
        (1, Vec3::new(4.2, 1.4, -1.5), Color::rgba(0.25, 0.56, 0.85, 1.0)),
        (2, Vec3::new(-4.5, 2.5, -3.5), Color::rgba(0.20, 0.48, 0.78, 1.0)),
        (3, Vec3::new(0.0, 3.8, -6.5), Color::rgba(0.32, 0.72, 0.96, 1.0)),
    ] {
        let mut p = SceneNode::new(format!("Platform_{idx}"), NodeKind::Mesh3D);
        p.mesh = MeshShape::Box;
        p.position = pos;
        p.scale = Vec3::new(3.6, 0.55, 3.6);
        p.color = col;
        p.physics.enabled = true;
        p.physics.is_static = true;
        proj.nodes.push(p);
    }

    for (idx, pos) in [
        (1, Vec3::new(4.2, 2.5, -1.5)),
        (2, Vec3::new(-4.5, 3.6, -3.5)),
        (3, Vec3::new(0.0, 4.9, -6.5)),
    ] {
        let mut c = SceneNode::new(format!("Crystal_{idx}"), NodeKind::Mesh3D);
        c.mesh = MeshShape::Cone;
        c.position = pos;
        c.scale = Vec3::new(0.75, 1.1, 0.75);
        c.color = Color::rgba(0.35, 0.92, 1.0, 1.0);
        c.emissive = 0.45;
        c.physics.enabled = true;
        c.physics.is_static = true;
        c.tags = vec!["collectible".into()];
        c.script = Some("scripts/crystal.ws".into());
        proj.nodes.push(c);
    }

    let mut player = SceneNode::new("Player", NodeKind::Mesh3D);
    player.id = "player".into();
    player.mesh = MeshShape::Capsule;
    player.position = Vec3::new(0.0, 1.0, 2.0);
    player.scale = Vec3::new(0.9, 1.3, 0.9);
    player.color = Color::rgba(0.98, 0.55, 0.25, 1.0);
    player.physics.enabled = true;
    player.physics.gravity_scale = 1.0;
    player.script = Some("scripts/player.ws".into());
    proj.nodes.push(player);

    proj.scripts.insert(
        "scripts/player.ws".into(),
        r#"// Frost Peak player controller
let speed = 7.5
let jump_force = 11.0

fn on_ready() {
    set_var("score", 0)
    log("Frost Peak ready — move with WASD/Arrows, Space to jump")
}

fn on_update(dt) {
    let ix = axis("a", "d") + axis("left", "right")
    let iz = axis("w", "s") + axis("up", "down")
    let vel = get_vel("player")
    let vx = clamp(ix, -1, 1) * speed
    let vz = clamp(iz, -1, 1) * speed
    let vy = vel.y
    if is_key_just_pressed("space") && abs(vy) < 0.2 {
        vy = jump_force
        play_sfx("jump")
    }
    set_vel("player", vec3(vx, vy, vz))

    let p = self_pos()
    set_pos("main_camera", vec3(p.x * 0.65, p.y + 4.5, p.z + 9.5))
    hud("FROST PEAK  |  Crystals: " + str(get_var("score")) + "/3  |  WASD + Space")
}

fn on_collide(other) {
    if has_tag(other, "collectible") {
        destroy(other)
        let s = get_var("score") + 1
        set_var("score", s)
        if s >= 3 {
            play_sfx("win")
            log("All crystals collected!")
        } else {
            play_sfx("coin")
        }
    }
}
"#
        .into(),
    );

    proj.scripts.insert(
        "scripts/crystal.ws".into(),
        r#"// Gentle crystal spin
fn on_update(dt) {
    let r = get_rot(self_id())
    set_rot(self_id(), vec3(0, r.y + 95.0 * dt, 0))
}
"#
        .into(),
    );

    let soul = format!(
        "# GameSoul — {name}\n\n- **Genre:** 3D Frost Platformer\n- **Promise:** Jump across icy platforms, collect 3 glowing crystals, and reach Frost Peak.\n- **Controls:** WASD / Arrow keys to move, Space to jump.\n"
    );
    (proj, soul)
}

fn build_2d_arcade(name: &str) -> (Project, String) {
    let mut proj = Project {
        name: name.into(),
        mode: DimensionMode::Mode2D,
        ..Default::default()
    };
    proj.world.sky_top = Color::rgba(0.03, 0.05, 0.10, 1.0);
    proj.world.sky_bottom = Color::rgba(0.06, 0.11, 0.20, 1.0);
    proj.world.gravity = 0.0;
    proj.world.floor_y = None;

    let mut cam = SceneNode::new("Camera2D", NodeKind::Camera2D);
    cam.id = "camera_2d".into();
    proj.nodes.push(cam);

    let mut player = SceneNode::new("Player", NodeKind::Rect2D);
    player.id = "player".into();
    player.position = Vec3::new(0.0, 140.0, 0.0);
    player.scale = Vec3::new(46.0, 26.0, 1.0);
    player.corner_radius = 8.0;
    player.color = Color::ICE;
    player.physics.enabled = true;
    player.script = Some("scripts/glacier_player.ws".into());
    proj.nodes.push(player);

    for (i, x, y) in [(1, -180.0, -80.0), (2, 0.0, -130.0), (3, 190.0, -60.0)] {
        let mut star = SceneNode::new(format!("Star_{i}"), NodeKind::Circle2D);
        star.position = Vec3::new(x, y, 0.0);
        star.scale = Vec3::new(26.0, 26.0, 1.0);
        star.color = Color::rgba(0.98, 0.82, 0.28, 1.0);
        star.physics.enabled = true;
        star.physics.is_static = true;
        star.tags = vec!["collectible".into()];
        proj.nodes.push(star);
    }

    let mut hazard = SceneNode::new("Meteor", NodeKind::Circle2D);
    hazard.id = "meteor".into();
    hazard.position = Vec3::new(-90.0, -180.0, 0.0);
    hazard.scale = Vec3::new(34.0, 34.0, 1.0);
    hazard.color = Color::rgba(0.95, 0.34, 0.38, 1.0);
    hazard.physics.enabled = true;
    hazard.tags = vec!["hazard".into()];
    hazard.script = Some("scripts/meteor.ws".into());
    proj.nodes.push(hazard);

    proj.scripts.insert(
        "scripts/glacier_player.ws".into(),
        r#"let speed = 290.0

fn on_ready() {
    set_var("score", 0)
    set_var("alive", true)
}

fn on_update(dt) {
    if !get_var("alive") {
        hud("GAME OVER  |  Score: " + str(get_var("score")))
        return
    }
    let ix = axis("a", "d") + axis("left", "right")
    let iy = axis("w", "s") + axis("up", "down")
    let p = self_pos()
    let nx = clamp(p.x + clamp(ix, -1, 1) * speed * dt, -420, 420)
    let ny = clamp(p.y + clamp(iy, -1, 1) * speed * dt, -230, 230)
    set_self_pos(vec2(nx, ny))
    hud("GLACIER DASH  |  Score: " + str(get_var("score")) + "  |  WASD/Arrows")
}

fn on_collide(other) {
    if has_tag(other, "collectible") {
        set_pos(other, vec2(rand_range(-340, 340), rand_range(-190, 140)))
        set_var("score", get_var("score") + 10)
        play_sfx("coin")
    } else if has_tag(other, "hazard") {
        set_var("alive", false)
        play_sfx("hit")
    }
}
"#
        .into(),
    );

    proj.scripts.insert(
        "scripts/meteor.ws".into(),
        r#"fn on_update(dt) {
    let p = self_pos()
    let ny = p.y + 150.0 * dt
    if ny > 250 {
        set_self_pos(vec2(rand_range(-360, 360), -250))
    } else {
        set_self_pos(vec2(p.x, ny))
    }
}
"#
        .into(),
    );

    let soul = format!(
        "# GameSoul — {name}\n\n- **Genre:** 2D Arcade Dodger/Collector\n- **Promise:** Collect golden stars while dodging red meteors.\n- **Controls:** WASD / Arrow keys.\n"
    );
    (proj, soul)
}

fn build_3d_arena(name: &str) -> (Project, String) {
    let mut proj = Project {
        name: name.into(),
        mode: DimensionMode::Mode3D,
        ..Default::default()
    };

    let mut sun = SceneNode::new("Sun", NodeKind::Light3D);
    sun.rotation = Vec3::new(-55.0, 25.0, 0.0);
    proj.nodes.push(sun);

    let mut cam = SceneNode::new("Camera", NodeKind::Camera3D);
    cam.id = "main_camera".into();
    cam.position = Vec3::new(0.0, 11.0, 12.0);
    cam.rotation = Vec3::new(-42.0, 0.0, 0.0);
    proj.nodes.push(cam);

    let mut floor = SceneNode::new("ArenaFloor", NodeKind::Mesh3D);
    floor.mesh = MeshShape::Box;
    floor.position = Vec3::new(0.0, -0.5, 0.0);
    floor.scale = Vec3::new(20.0, 1.0, 20.0);
    floor.color = Color::rgba(0.16, 0.22, 0.30, 1.0);
    floor.physics.enabled = true;
    floor.physics.is_static = true;
    proj.nodes.push(floor);

    let mut player = SceneNode::new("Player", NodeKind::Mesh3D);
    player.id = "player".into();
    player.mesh = MeshShape::Cylinder;
    player.position = Vec3::new(0.0, 0.7, 4.0);
    player.scale = Vec3::new(1.0, 1.4, 1.0);
    player.color = Color::ICE;
    player.physics.enabled = true;
    player.script = Some("scripts/shooter.ws".into());
    proj.nodes.push(player);

    for (i, x) in [(1, -4.5), (2, 0.0), (3, 4.5)] {
        let mut t = SceneNode::new(format!("Target_{i}"), NodeKind::Mesh3D);
        t.mesh = MeshShape::Box;
        t.position = Vec3::new(x, 0.8, -4.5);
        t.scale = Vec3::new(1.2, 1.6, 1.2);
        t.color = Color::rgba(0.96, 0.38, 0.42, 1.0);
        t.physics.enabled = true;
        t.tags = vec!["target".into()];
        proj.nodes.push(t);
    }

    proj.scripts.insert(
        "scripts/shooter.ws".into(),
        r#"let speed = 8.0
let shot_idx = 0

fn on_ready() {
    set_var("hits", 0)
}

fn on_update(dt) {
    let ix = axis("a", "d") + axis("left", "right")
    let iz = axis("w", "s") + axis("up", "down")
    move_and_slide("player", vec3(ix * speed, 0, iz * speed), dt)

    if is_key_just_pressed("space") {
        shot_idx += 1
        let p = self_pos()
        let sid = spawn("Mesh3D", "snowball_" + str(shot_idx), vec3(p.x, 0.8, p.z - 1.1))
        set_vel(sid, vec3(0, 0, -18.0))
        play_sfx("laser")
    }
    hud("SNOWBALL ARENA  |  Hits: " + str(get_var("hits")) + "  |  WASD + Space")
}
"#
        .into(),
    );

    let soul = format!("# GameSoul — {name}\n\n- **Genre:** 3D Snowball Arena\n- **Controls:** WASD to move, Space to throw snowballs.\n");
    (proj, soul)
}

fn build_2d_topdown(name: &str) -> (Project, String) {
    let mut proj = Project {
        name: name.into(),
        mode: DimensionMode::Mode2D,
        ..Default::default()
    };
    proj.world.sky_top = Color::rgba(0.04, 0.08, 0.14, 1.0);
    proj.world.sky_bottom = Color::rgba(0.05, 0.10, 0.17, 1.0);
    proj.world.gravity = 0.0;
    proj.world.floor_y = None;

    proj.nodes.push(SceneNode::new("Camera2D", NodeKind::Camera2D));

    for (i, x, y) in [(1, -140.0, -50.0), (2, 140.0, 40.0)] {
        let mut wall = SceneNode::new(format!("IcePillar_{i}"), NodeKind::Rect2D);
        wall.position = Vec3::new(x, y, 0.0);
        wall.scale = Vec3::new(72.0, 72.0, 1.0);
        wall.corner_radius = 12.0;
        wall.color = Color::rgba(0.18, 0.34, 0.52, 1.0);
        wall.physics.enabled = true;
        wall.physics.is_static = true;
        proj.nodes.push(wall);
    }

    let mut player = SceneNode::new("Explorer", NodeKind::Circle2D);
    player.id = "player".into();
    player.scale = Vec3::new(34.0, 34.0, 1.0);
    player.color = Color::FROST;
    player.physics.enabled = true;
    player.script = Some("scripts/explorer.ws".into());
    proj.nodes.push(player);

    proj.scripts.insert(
        "scripts/explorer.ws".into(),
        r#"fn on_update(dt) {
    let ix = axis("a", "d") + axis("left", "right")
    let iy = axis("w", "s") + axis("up", "down")
    move_and_slide("player", vec2(ix * 220.0, iy * 220.0), dt)
    hud("ICE CAVERN  |  WASD/Arrows to explore")
}
"#
        .into(),
    );

    let soul = format!("# GameSoul — {name}\n\n- **Genre:** 2D Top-Down Ice Cavern\n");
    (proj, soul)
}

fn build_blank(name: &str) -> (Project, String) {
    let mut proj = Project {
        name: name.into(),
        mode: DimensionMode::Mode3D,
        ..Default::default()
    };
    proj.nodes.push(SceneNode::new("Sun", NodeKind::Light3D));
    proj.nodes.push(SceneNode::new("Camera", NodeKind::Camera3D));

    let mut cube = SceneNode::new("FrostCube", NodeKind::Mesh3D);
    cube.position = Vec3::new(0.0, 0.5, 0.0);
    cube.color = Color::ICE;
    proj.nodes.push(cube);

    let soul = format!("# GameSoul — {name}\n\nDescribe your game idea here.\n");
    (proj, soul)
}
