//! `.winter/` project memory (Summer-compatible persistent context across agent sessions).
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectMeta {
    pub name: String,
    pub template: String,
    pub mode: String,
    pub engine_version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectMemorySnapshot {
    pub meta: Option<ProjectMeta>,
    pub game_soul: String,
    pub build_plan: String,
    pub decisions: String,
}

pub fn init_memory(dir: &Path, name: &str, template: &str, mode: &str, soul: &str) -> Result<(), String> {
    let wdir = dir.join(".winter");
    let mem_dir = wdir.join("memory");
    std::fs::create_dir_all(&mem_dir).map_err(|e| format!("{}: {e}", mem_dir.display()))?;

    let meta = ProjectMeta {
        name: name.to_string(),
        template: template.to_string(),
        mode: mode.to_string(),
        engine_version: env!("CARGO_PKG_VERSION").to_string(),
    };
    let meta_path = wdir.join("project.json");
    if !meta_path.exists() {
        let json = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
        std::fs::write(&meta_path, json).map_err(|e| format!("{}: {e}", meta_path.display()))?;
    }

    let soul_path = wdir.join("GameSoul.md");
    if !soul_path.exists() {
        std::fs::write(&soul_path, soul).map_err(|e| format!("{}: {e}", soul_path.display()))?;
    }

    let plan_path = wdir.join("build-plan.md");
    if !plan_path.exists() {
        let plan = format!(
            "# Build Plan — {name}\n\n- [x] Scaffold `{template}` ({mode})\n- [ ] Customize scene & WinterScript mechanics\n- [ ] Verify gameplay via `winter_run_verification` & `winter_screenshot`\n"
        );
        std::fs::write(&plan_path, plan).map_err(|e| format!("{}: {e}", plan_path.display()))?;
    }

    let dec_path = mem_dir.join("decisions.md");
    if !dec_path.exists() {
        std::fs::write(&dec_path, "# Design Decisions\n\n- Engine: Winter Engine (pure Rust)\n")
            .map_err(|e| format!("{}: {e}", dec_path.display()))?;
    }
    Ok(())
}

pub fn read_memory(dir: &Path) -> ProjectMemorySnapshot {
    let wdir = dir.join(".winter");
    let meta = std::fs::read_to_string(wdir.join("project.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<ProjectMeta>(&s).ok());
    let game_soul = std::fs::read_to_string(wdir.join("GameSoul.md")).unwrap_or_default();
    let build_plan = std::fs::read_to_string(wdir.join("build-plan.md")).unwrap_or_default();
    let decisions = std::fs::read_to_string(wdir.join("memory").join("decisions.md")).unwrap_or_default();
    ProjectMemorySnapshot {
        meta,
        game_soul,
        build_plan,
        decisions,
    }
}

pub fn write_memory_file(dir: &Path, key: &str, content: &str) -> Result<String, String> {
    let wdir = dir.join(".winter");
    let mem_dir = wdir.join("memory");
    std::fs::create_dir_all(&mem_dir).map_err(|e| format!("{}: {e}", mem_dir.display()))?;
    let target = match key.trim().to_ascii_lowercase().as_str() {
        "soul" | "gamesoul" | "gamesoul.md" => wdir.join("GameSoul.md"),
        "plan" | "build-plan" | "build-plan.md" => wdir.join("build-plan.md"),
        "decisions" | "decisions.md" => mem_dir.join("decisions.md"),
        other => {
            let safe: String = other
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
                .collect();
            mem_dir.join(format!("{safe}.md"))
        }
    };
    std::fs::write(&target, content).map_err(|e| format!("{}: {e}", target.display()))?;
    Ok(target.display().to_string())
}
