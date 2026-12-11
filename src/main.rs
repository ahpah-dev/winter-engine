//! Winter Engine CLI & Studio entrypoint (`winter`).
use serde_json::{json, Value};
use std::path::PathBuf;
use winter_engine::connect::{self, AgentKind};
use winter_engine::ipc;
use winter_engine::mcp;
use winter_engine::memory;
use winter_engine::ops;
use winter_engine::physics::WorldRuntime;
use winter_engine::scene::Project;
use winter_engine::sfx;
use winter_engine::templates::{self, TEMPLATES};

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        let dir = resolve_dev_dir(None, "3d-platformer")?;
        return launch_gui(dir);
    }

    let cmd = args[0].as_str();
    let rest = &args[1..];
    match cmd {
        "-h" | "--help" | "help" => {
            print_help();
            Ok(())
        }
        "-V" | "--version" | "version" => {
            println!("winter-engine {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "dev" | "studio" => {
            let mut dir_arg: Option<PathBuf> = None;
            let mut tpl = "3d-platformer".to_string();
            let mut headless = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--template" | "-t" => {
                        i += 1;
                        tpl = rest.get(i).cloned().ok_or("missing value for --template")?;
                    }
                    "--headless" => headless = true,
                    s if !s.starts_with('-') && dir_arg.is_none() => {
                        dir_arg = Some(PathBuf::from(s));
                    }
                    other => return Err(format!("unknown option `{other}` for `winter dev`")),
                }
                i += 1;
            }
            let dir = resolve_dev_dir(dir_arg, &tpl)?;
            if headless {
                println!("Project ready at {}", dir.display());
                Ok(())
            } else {
                launch_gui(dir)
            }
        }
        "create" => {
            let mut dir = PathBuf::from(".");
            let mut tpl = "3d-platformer".to_string();
            let mut name: Option<String> = None;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--template" | "-t" => {
                        i += 1;
                        tpl = rest.get(i).cloned().ok_or("missing value for --template")?;
                    }
                    "--name" | "-n" => {
                        i += 1;
                        name = Some(rest.get(i).cloned().ok_or("missing value for --name")?);
                    }
                    s if !s.starts_with('-') => dir = PathBuf::from(s),
                    other => return Err(format!("unknown option `{other}`")),
                }
                i += 1;
            }
            let (proj, soul) = templates::build_template(&tpl, name.as_deref());
            proj.save_to_dir(&dir)?;
            memory::init_memory(&dir, &proj.name, &tpl, proj.mode.label(), &soul)?;
            println!(
                "Created Winter project `{}` ({}, {}) at {}",
                proj.name,
                tpl,
                proj.mode.label(),
                dir.display()
            );
            Ok(())
        }
        "setup" => cmd_setup(rest),
        "mcp" => {
            let dir = rest.first().map(PathBuf::from);
            mcp::serve(dir)
        }
        "doctor" => cmd_doctor(rest.first().map(PathBuf::from)),
        "ops" => cmd_ops(rest),
        "tool" => cmd_tool(rest),
        "screenshot" | "shot" => cmd_screenshot(rest),
        "verify" => cmd_verify(rest),
        "sfx" => cmd_sfx(rest),
        "export" => cmd_export(rest),
        "templates" => {
            for t in TEMPLATES {
                println!("{:<16} {:<6} {}", t.id, t.mode.label(), t.description);
            }
            Ok(())
        }
        other => Err(format!("unknown command `{other}` (run `winter --help`)")),
    }
}

fn resolve_dev_dir(explicit: Option<PathBuf>, tpl: &str) -> Result<PathBuf, String> {
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let dir = match explicit {
        Some(p) => p,
        None => {
            if cwd.join("winter.toml").exists() {
                cwd
            } else {
                let is_empty = std::fs::read_dir(&cwd)
                    .map(|mut d| d.next().is_none())
                    .unwrap_or(false);
                if is_empty {
                    cwd
                } else {
                    cwd.join("winter-game")
                }
            }
        }
    };
    if !dir.join("winter.toml").exists() {
        let (proj, soul) = templates::build_template(tpl, None);
        proj.save_to_dir(&dir)?;
        memory::init_memory(&dir, &proj.name, tpl, proj.mode.label(), &soul)?;
        println!("Scaffolded starter project `{}` in {}", proj.name, dir.display());
    }
    Ok(dir)
}

#[cfg(feature = "gui")]
fn launch_gui(dir: PathBuf) -> Result<(), String> {
    winter_engine::studio::launch(dir)
}

#[cfg(not(feature = "gui"))]
fn launch_gui(_dir: PathBuf) -> Result<(), String> {
    Err("Winter Engine was built without the `gui` feature. Rebuild with default features to open Winter Studio.".into())
}

fn cmd_setup(args: &[String]) -> Result<(), String> {
    if args.is_empty() || args.iter().any(|a| a == "--list" || a == "-l") {
        println!("Supported coding agents (`winter setup <agent>` or `winter setup all`):");
        for &k in &AgentKind::ALL {
            let status = if connect::is_connected(k) {
                "connected"
            } else if connect::is_detected(k) {
                "detected"
            } else {
                "available"
            };
            println!("  {:<16} {:<20} [{}]", k.slug(), k.name(), status);
        }
        return Ok(());
    }

    let mut targets: Vec<String> = Vec::new();
    let mut cli_only = false;
    let mut project_scoped = false;
    let mut disconnect_mode = false;
    for a in args {
        match a.as_str() {
            "--yes" | "-y" => {}
            "--cli" | "--no-mcp" => cli_only = true,
            "--project" | "-p" => project_scoped = true,
            "--disconnect" | "--remove" => disconnect_mode = true,
            s if s.starts_with('-') => return Err(format!("unknown flag `{s}`")),
            s => targets.push(s.to_string()),
        }
    }
    if targets.is_empty() {
        return Err("specify an agent slug or `all` (run `winter setup --list`)".into());
    }

    let cwd = std::env::current_dir().ok();
    let proj_ref = if project_scoped { cwd.as_deref() } else { None };

    for t in targets {
        if t.eq_ignore_ascii_case("all") {
            if disconnect_mode {
                for &k in &AgentKind::ALL {
                    if connect::is_connected(k) {
                        match connect::disconnect(k) {
                            Ok(m) => println!("  ✓ {m}"),
                            Err(e) => println!("  ! {}: {e}", k.name()),
                        }
                    }
                }
            } else {
                for (k, res) in connect::connect_all_detected(cli_only) {
                    match res {
                        Ok(m) => println!("  ✓ {m}"),
                        Err(e) => println!("  ! {}: {e}", k.name()),
                    }
                }
            }
        } else {
            let kind = AgentKind::from_slug(&t)
                .ok_or_else(|| format!("unknown agent `{t}` (run `winter setup --list`)"))?;
            if disconnect_mode {
                println!("✓ {}", connect::disconnect(kind)?);
            } else {
                println!("✓ {}", connect::connect(kind, proj_ref, cli_only)?);
            }
        }
    }
    Ok(())
}

fn cmd_doctor(dir_opt: Option<PathBuf>) -> Result<(), String> {
    let dir = dir_opt.unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let bin = connect::resolve_winter_bin();
    println!("Winter Engine Doctor v{}", env!("CARGO_PKG_VERSION"));
    println!("  binary:      {}", bin.display());
    println!("  studio_ipc:  {}", if ipc::is_studio_alive() { "live" } else { "offline (headless ready)" });

    let toml_ok = dir.join("winter.toml").exists();
    let mem_ok = dir.join(".winter").join("project.json").exists();
    println!("  project:     {} ({})", dir.display(), if toml_ok { "winter.toml found" } else { "no winter.toml" });
    println!("  memory:      {}", if mem_ok { ".winter/ present" } else { "not initialized" });

    if toml_ok {
        match Project::load_from_dir(&dir) {
            Ok(proj) => {
                let errs = WorldRuntime::validate_scripts(&proj);
                println!("  scene:       {} ({}, {} nodes, {} scripts)", proj.name, proj.mode.label(), proj.nodes.len(), proj.scripts.len());
                if errs.is_empty() {
                    println!("  scripts:     ok (0 errors)");
                } else {
                    for (file, d) in errs {
                        println!("  script_err:  {file}:{}:{}: {}", d.line, d.col, d.message);
                    }
                }
            }
            Err(e) => println!("  project_err: {e}"),
        }
    }

    let connected: Vec<&'static str> = AgentKind::ALL
        .iter()
        .filter(|&&k| connect::is_connected(k))
        .map(|k| k.slug())
        .collect();
    if connected.is_empty() {
        println!("  agents:      none connected (run `winter setup all --yes`)");
    } else {
        println!("  agents:      {}", connected.join(", "));
    }
    Ok(())
}

fn cmd_ops(args: &[String]) -> Result<(), String> {
    let sub = args.first().map(String::as_str).unwrap_or("search");
    let query = if sub == "search" {
        args[1..].join(" ")
    } else {
        args.join(" ")
    };
    let matches = ops::search_ops(&query);
    for op in matches {
        println!("{:<30} [{}]  {}", op.slug, op.area, op.summary);
    }
    Ok(())
}

fn cmd_tool(args: &[String]) -> Result<(), String> {
    if args.is_empty() || args.iter().any(|a| a == "--list" || a == "-l") {
        for op in ops::OPS_CATALOG {
            println!("{:<30} {}", op.slug, op.summary);
        }
        return Ok(());
    }
    let slug = &args[0];
    let mut json_args = json!({});
    let mut dir = std::env::current_dir().map_err(|e| e.to_string())?;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--args" | "-a" => {
                i += 1;
                let raw = args.get(i).ok_or("missing JSON after --args")?;
                json_args = serde_json::from_str(raw).map_err(|e| format!("invalid --args JSON: {e}"))?;
            }
            "--dir" | "-d" => {
                i += 1;
                dir = PathBuf::from(args.get(i).ok_or("missing path after --dir")?);
            }
            other => return Err(format!("unknown option `{other}`")),
        }
        i += 1;
    }
    let out = ops::execute_tool(slug, &json_args, &dir)?;
    println!("{}", out.text);
    Ok(())
}

fn cmd_screenshot(args: &[String]) -> Result<(), String> {
    let mut target = "scene".to_string();
    let mut out: Option<String> = None;
    let mut width = 800u64;
    let mut height = 450u64;
    let mut dir = std::env::current_dir().map_err(|e| e.to_string())?;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--target" | "-t" => {
                i += 1;
                target = args.get(i).cloned().ok_or("missing target")?;
            }
            "--out" | "-o" => {
                i += 1;
                out = Some(args.get(i).cloned().ok_or("missing out path")?);
            }
            "--width" => {
                i += 1;
                width = args.get(i).ok_or("missing width")?.parse().map_err(|_| "invalid width")?;
            }
            "--height" => {
                i += 1;
                height = args.get(i).ok_or("missing height")?.parse().map_err(|_| "invalid height")?;
            }
            "--dir" | "-d" => {
                i += 1;
                dir = PathBuf::from(args.get(i).ok_or("missing dir")?);
            }
            other => return Err(format!("unknown option `{other}`")),
        }
        i += 1;
    }
    let mut payload = json!({ "target": target, "width": width, "height": height });
    if let Some(o) = out {
        payload.as_object_mut().unwrap().insert("out".into(), Value::String(o));
    }
    let res = ops::execute_tool("winter_screenshot", &payload, &dir)?;
    println!("{}", res.text);
    Ok(())
}

fn cmd_verify(args: &[String]) -> Result<(), String> {
    let mut steps = 30u64;
    let mut dir = std::env::current_dir().map_err(|e| e.to_string())?;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--steps" | "-s" => {
                i += 1;
                steps = args.get(i).ok_or("missing steps")?.parse().map_err(|_| "invalid steps")?;
            }
            "--dir" | "-d" => {
                i += 1;
                dir = PathBuf::from(args.get(i).ok_or("missing dir")?);
            }
            other => return Err(format!("unknown option `{other}`")),
        }
        i += 1;
    }
    let res = ops::execute_tool("winter_run_verification", &json!({ "steps": steps }), &dir)?;
    println!("{}", res.text);
    Ok(())
}

fn cmd_sfx(args: &[String]) -> Result<(), String> {
    let preset = args.first().map(String::as_str).unwrap_or("coin");
    let mut out = PathBuf::from(format!("{preset}.wav"));
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--out" || args[i] == "-o" {
            i += 1;
            out = PathBuf::from(args.get(i).ok_or("missing --out path")?);
        }
        i += 1;
    }
    sfx::write_wav(&out, preset, 42)?;
    println!("Generated {} -> {}", preset, out.display());
    Ok(())
}

fn cmd_export(args: &[String]) -> Result<(), String> {
    let mut out = "dist/index.html".to_string();
    let mut dir = std::env::current_dir().map_err(|e| e.to_string())?;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                out = args.get(i).cloned().ok_or("missing --out path")?;
            }
            "--dir" | "-d" => {
                i += 1;
                dir = PathBuf::from(args.get(i).ok_or("missing --dir path")?);
            }
            "--target" | "-t" => {
                i += 1;
                let _ = args.get(i);
            }
            other => return Err(format!("unknown option `{other}`")),
        }
        i += 1;
    }
    let res = ops::execute_tool("winter_export_web", &json!({ "out": out }), &dir)?;
    println!("{}", res.text);
    Ok(())
}

fn print_help() {
    println!(
        "Winter Engine v{} — Minimalist AI-native 2D & 3D game engine in pure Rust (Unlicense)

USAGE:
  winter                               Open Winter Studio (scaffolds starter if missing)
  winter dev [dir] [--template <tpl>]  Scaffold project & launch Winter Studio
  winter create [dir] [--template <t>] Create a new 2D/3D project with .winter/ memory
  winter setup <agent|all> [flags]     Frictionless 1-setup connector for coding agents
  winter mcp [dir]                     Start stdio MCP server (live Studio IPC or headless)
  winter doctor [dir]                  Check engine, project, scripts, and agent connections
  winter ops search <query>            Search engine operations
  winter tool <slug> [--args '<json>'] Run any MCP tool from the shell (`--list` for all)
  winter screenshot [--target scene|game|viewport] [--out shot.png]
  winter verify [--steps 30]           Run headless simulation verification probe
  winter export [--out dist/index.html] Export standalone playable HTML5 web game
  winter sfx <preset> [--out file.wav] Synthesize procedural WAV SFX
  winter templates                     List built-in 2D & 3D templates

SETUP FLAGS:
  --list       List all 18 supported coding agents and status
  --cli        Install AGENTS.md CLI guide only (no MCP config edits)
  --project    Write project-local config (.mcp.json / .cursor / .vscode)
  --yes        Non-interactive confirmation",
        env!("CARGO_PKG_VERSION")
    );
}
