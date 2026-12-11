//! Frictionless one-setup MCP & CLI connector for all mainstream AI coding agents in pure Rust.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AgentKind {
    ClaudeCode,
    Codex,
    Cursor,
    Antigravity,
    VsCode,
    Windsurf,
    Devin,
    Zed,
    OpenCode,
    Cline,
    RooCode,
    KiloCode,
    ClaudeDesktop,
    GeminiCli,
    Goose,
    Kiro,
    Trae,
    Warp,
}

impl AgentKind {
    pub const ALL: [AgentKind; 18] = [
        AgentKind::ClaudeCode,
        AgentKind::Codex,
        AgentKind::Cursor,
        AgentKind::Antigravity,
        AgentKind::VsCode,
        AgentKind::Windsurf,
        AgentKind::Devin,
        AgentKind::Zed,
        AgentKind::OpenCode,
        AgentKind::Cline,
        AgentKind::RooCode,
        AgentKind::KiloCode,
        AgentKind::ClaudeDesktop,
        AgentKind::GeminiCli,
        AgentKind::Goose,
        AgentKind::Kiro,
        AgentKind::Trae,
        AgentKind::Warp,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::Antigravity => "antigravity",
            Self::VsCode => "vscode",
            Self::Windsurf => "windsurf",
            Self::Devin => "devin",
            Self::Zed => "zed",
            Self::OpenCode => "opencode",
            Self::Cline => "cline",
            Self::RooCode => "roo-code",
            Self::KiloCode => "kilo-code",
            Self::ClaudeDesktop => "claude-desktop",
            Self::GeminiCli => "gemini-cli",
            Self::Goose => "goose",
            Self::Kiro => "kiro",
            Self::Trae => "trae",
            Self::Warp => "warp",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "OpenAI Codex",
            Self::Cursor => "Cursor",
            Self::Antigravity => "Antigravity",
            Self::VsCode => "VS Code / Copilot",
            Self::Windsurf => "Windsurf",
            Self::Devin => "Devin Desktop",
            Self::Zed => "Zed",
            Self::OpenCode => "OpenCode",
            Self::Cline => "Cline",
            Self::RooCode => "Roo Code",
            Self::KiloCode => "Kilo Code",
            Self::ClaudeDesktop => "Claude Desktop",
            Self::GeminiCli => "Gemini CLI",
            Self::Goose => "Goose",
            Self::Kiro => "Kiro",
            Self::Trae => "Trae",
            Self::Warp => "Warp",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Anthropic terminal & IDE coding agent",
            Self::Codex => "OpenAI Codex CLI & IDE agent",
            Self::Cursor => "Cursor AI code editor",
            Self::Antigravity => "Google Antigravity agentic workspace",
            Self::VsCode => "VS Code & GitHub Copilot MCP",
            Self::Windsurf => "Codeium Windsurf IDE",
            Self::Devin => "Cognition Devin Desktop",
            Self::Zed => "Zed native Rust editor",
            Self::OpenCode => "OpenCode terminal coding agent",
            Self::Cline => "Cline autonomous coding extension",
            Self::RooCode => "Roo Code VS Code extension",
            Self::KiloCode => "Kilo Code VS Code extension",
            Self::ClaudeDesktop => "Anthropic Claude Desktop app",
            Self::GeminiCli => "Google Gemini CLI agent",
            Self::Goose => "Block Goose local AI agent",
            Self::Kiro => "AWS Kiro agentic IDE",
            Self::Trae => "Trae AI IDE",
            Self::Warp => "Warp terminal AI agent",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        let norm = s.trim().to_ascii_lowercase().replace('_', "-");
        match norm.as_str() {
            "claude" | "claude-code" | "claudecode" => Some(Self::ClaudeCode),
            "codex" | "openai-codex" => Some(Self::Codex),
            "cursor" => Some(Self::Cursor),
            "antigravity" | "agy" | "gemini" => Some(Self::Antigravity),
            "vscode" | "vs-code" | "copilot" | "github-copilot" => Some(Self::VsCode),
            "windsurf" => Some(Self::Windsurf),
            "devin" | "devin-desktop" => Some(Self::Devin),
            "zed" => Some(Self::Zed),
            "opencode" | "open-code" => Some(Self::OpenCode),
            "cline" => Some(Self::Cline),
            "roo" | "roo-code" | "roocode" => Some(Self::RooCode),
            "kilo" | "kilo-code" | "kilocode" => Some(Self::KiloCode),
            "claude-desktop" => Some(Self::ClaudeDesktop),
            "gemini-cli" => Some(Self::GeminiCli),
            "goose" => Some(Self::Goose),
            "kiro" => Some(Self::Kiro),
            "trae" => Some(Self::Trae),
            "warp" => Some(Self::Warp),
            _ => None,
        }
    }
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

fn appdata_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            let h = home_dir()?;
            #[cfg(target_os = "macos")]
            {
                Some(h.join("Library").join("Application Support"))
            }
            #[cfg(not(target_os = "macos"))]
            {
                Some(h.join(".config"))
            }
        })
}

pub fn config_path(kind: AgentKind, project_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(proj) = project_dir {
        match kind {
            AgentKind::ClaudeCode => return Some(proj.join(".mcp.json")),
            AgentKind::Cursor => return Some(proj.join(".cursor").join("mcp.json")),
            AgentKind::VsCode => return Some(proj.join(".vscode").join("mcp.json")),
            _ => {}
        }
    }
    let home = home_dir()?;
    let appdata = appdata_dir().unwrap_or_else(|| home.join(".config"));
    Some(match kind {
        AgentKind::ClaudeCode => home.join(".claude.json"),
        AgentKind::Codex => home.join(".codex").join("config.toml"),
        AgentKind::Cursor => home.join(".cursor").join("mcp.json"),
        AgentKind::Antigravity => home.join(".gemini").join("config").join("mcp_config.json"),
        AgentKind::VsCode => {
            if cfg!(windows) || cfg!(target_os = "macos") {
                appdata.join("Code").join("User").join("mcp.json")
            } else {
                home.join(".config").join("Code").join("User").join("mcp.json")
            }
        }
        AgentKind::Windsurf => home.join(".codeium").join("windsurf").join("mcp_config.json"),
        AgentKind::Devin => appdata.join("devin").join("mcp_config.json"),
        AgentKind::Zed => {
            if cfg!(windows) {
                appdata.join("Zed").join("settings.json")
            } else {
                home.join(".config").join("zed").join("settings.json")
            }
        }
        AgentKind::OpenCode => home.join(".config").join("opencode").join("opencode.json"),
        AgentKind::Cline => appdata
            .join("Code")
            .join("User")
            .join("globalStorage")
            .join("saoudrizwan.claude-dev")
            .join("settings")
            .join("cline_mcp_settings.json"),
        AgentKind::RooCode => appdata
            .join("Code")
            .join("User")
            .join("globalStorage")
            .join("rooveterinaryinc.roo-cline")
            .join("settings")
            .join("mcp_settings.json"),
        AgentKind::KiloCode => appdata
            .join("Code")
            .join("User")
            .join("globalStorage")
            .join("kilocode.kilo-code")
            .join("settings")
            .join("mcp_settings.json"),
        AgentKind::ClaudeDesktop => appdata.join("Claude").join("claude_desktop_config.json"),
        AgentKind::GeminiCli => home.join(".gemini").join("settings.json"),
        AgentKind::Goose => home.join(".config").join("goose").join("config.yaml"),
        AgentKind::Kiro => home.join(".kiro").join("settings").join("mcp.json"),
        AgentKind::Trae => home.join(".trae").join("mcp.json"),
        AgentKind::Warp => home.join(".warp").join("mcp_servers.json"),
    })
}

pub fn resolve_winter_bin() -> PathBuf {
    let bin_name = if cfg!(windows) { "winter.exe" } else { "winter" };
    if let Ok(cur) = std::env::current_exe() {
        let sibling = cur.with_file_name(bin_name);
        if sibling.exists() {
            return sibling;
        }
    }
    for rel in [format!("target/release/{bin_name}"), format!("target/debug/{bin_name}")] {
        let p = PathBuf::from(rel);
        if p.exists() {
            return std::fs::canonicalize(&p).unwrap_or(p);
        }
    }
    PathBuf::from(bin_name)
}

fn clean_bin_string() -> String {
    resolve_winter_bin().to_string_lossy().replace("\\\\?\\", "")
}

pub fn is_detected(kind: AgentKind) -> bool {
    let Some(path) = config_path(kind, None) else {
        return false;
    };
    if path.exists() {
        return true;
    }
    if let Some(parent) = path.parent() {
        if parent.exists() {
            return true;
        }
        if let Some(gp) = parent.parent() {
            if gp.exists() && gp != home_dir().unwrap_or_default() {
                return true;
            }
        }
    }
    false
}

pub fn is_connected(kind: AgentKind) -> bool {
    let Some(path) = config_path(kind, None) else {
        return false;
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return false;
    };
    match kind {
        AgentKind::Codex => toml::from_str::<toml::Value>(&raw)
            .ok()
            .and_then(|v| v.get("mcp_servers")?.get("winter").cloned())
            .is_some(),
        AgentKind::Zed => serde_json::from_str::<Value>(&raw)
            .ok()
            .and_then(|v| v.get("context_servers")?.get("winter").cloned())
            .is_some(),
        AgentKind::OpenCode => serde_json::from_str::<Value>(&raw)
            .ok()
            .and_then(|v| v.get("mcp")?.get("winter").cloned())
            .is_some(),
        AgentKind::VsCode => serde_json::from_str::<Value>(&raw)
            .ok()
            .and_then(|v| v.get("servers")?.get("winter").cloned())
            .is_some(),
        AgentKind::Goose => raw.contains("winter:"),
        _ => serde_json::from_str::<Value>(&raw)
            .ok()
            .and_then(|v| v.get("mcpServers")?.get("winter").cloned())
            .is_some(),
    }
}

pub fn connect(kind: AgentKind, project_dir: Option<&Path>, cli_only: bool) -> Result<String, String> {
    if cli_only {
        let dir = project_dir
            .map(PathBuf::from)
            .or_else(|| std::env::current_dir().ok())
            .ok_or("Could not resolve project directory")?;
        let agents_md = dir.join("AGENTS.md");
        if !agents_md.exists() {
            std::fs::write(&agents_md, AGENTS_SKILL_MD)
                .map_err(|e| format!("{}: {e}", agents_md.display()))?;
        }
        return Ok(format!(
            "Installed CLI skill guide for {} at {} (no MCP config modified)",
            kind.name(),
            agents_md.display()
        ));
    }

    let path = config_path(kind, project_dir).ok_or("Could not locate agent config path")?;
    let cmd = clean_bin_string();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }

    match kind {
        AgentKind::Codex => {
            let mut root: toml::map::Map<String, toml::Value> = if path.exists() {
                let raw = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                if raw.trim().is_empty() {
                    toml::map::Map::new()
                } else {
                    toml::from_str(&raw).map_err(|e| format!("Invalid TOML in {}: {e}", path.display()))?
                }
            } else {
                toml::map::Map::new()
            };
            let servers = root
                .entry("mcp_servers")
                .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
            let tbl = servers.as_table_mut().ok_or("mcp_servers is not a TOML table")?;
            let mut entry = toml::map::Map::new();
            entry.insert("command".into(), toml::Value::String(cmd));
            entry.insert("args".into(), toml::Value::Array(vec![toml::Value::String("mcp".into())]));
            tbl.insert("winter".into(), toml::Value::Table(entry));
            let out = toml::to_string_pretty(&toml::Value::Table(root)).map_err(|e| e.to_string())?;
            std::fs::write(&path, out).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        AgentKind::Goose => {
            let mut raw = if path.exists() {
                std::fs::read_to_string(&path).unwrap_or_default()
            } else {
                "extensions:\n".into()
            };
            if !raw.contains("winter:") {
                if !raw.contains("extensions:") {
                    raw.push_str("\nextensions:\n");
                }
                raw.push_str(&format!(
                    "  winter:\n    name: winter\n    type: stdio\n    cmd: \"{cmd}\"\n    args: [\"mcp\"]\n    enabled: true\n"
                ));
                std::fs::write(&path, raw).map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        _ => {
            let mut root: Value = if path.exists() {
                let raw = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                if raw.trim().is_empty() {
                    json!({})
                } else {
                    serde_json::from_str(&raw).map_err(|e| format!("Invalid JSON in {}: {e}", path.display()))?
                }
            } else {
                json!({})
            };
            let obj = root.as_object_mut().ok_or("Config root is not a JSON object")?;
            match kind {
                AgentKind::Zed => {
                    let servers = obj.entry("context_servers").or_insert_with(|| json!({}));
                    let map = servers.as_object_mut().ok_or("context_servers is not an object")?;
                    map.insert(
                        "winter".into(),
                        json!({ "command": { "path": cmd, "args": ["mcp"] } }),
                    );
                }
                AgentKind::OpenCode => {
                    let servers = obj.entry("mcp").or_insert_with(|| json!({}));
                    let map = servers.as_object_mut().ok_or("mcp is not an object")?;
                    map.insert(
                        "winter".into(),
                        json!({ "type": "local", "command": [cmd, "mcp"], "enabled": true }),
                    );
                }
                AgentKind::VsCode => {
                    let servers = obj.entry("servers").or_insert_with(|| json!({}));
                    let map = servers.as_object_mut().ok_or("servers is not an object")?;
                    map.insert(
                        "winter".into(),
                        json!({ "type": "stdio", "command": cmd, "args": ["mcp"] }),
                    );
                }
                AgentKind::ClaudeCode => {
                    let servers = obj.entry("mcpServers").or_insert_with(|| json!({}));
                    let map = servers.as_object_mut().ok_or("mcpServers is not an object")?;
                    map.insert(
                        "winter".into(),
                        json!({ "type": "stdio", "command": cmd, "args": ["mcp"] }),
                    );
                }
                _ => {
                    let servers = obj.entry("mcpServers").or_insert_with(|| json!({}));
                    let map = servers.as_object_mut().ok_or("mcpServers is not an object")?;
                    map.insert(
                        "winter".into(),
                        json!({ "command": cmd, "args": ["mcp"] }),
                    );
                }
            }
            let out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
            std::fs::write(&path, out).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }

    Ok(format!("Connected {} -> {}", kind.name(), path.display()))
}

pub fn disconnect(kind: AgentKind) -> Result<String, String> {
    let path = config_path(kind, None).ok_or("Could not locate agent config path")?;
    if !path.exists() {
        return Ok(format!("{} already disconnected", kind.name()));
    }
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    match kind {
        AgentKind::Codex => {
            let mut root: toml::map::Map<String, toml::Value> =
                toml::from_str(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
            if let Some(tbl) = root.get_mut("mcp_servers").and_then(|v| v.as_table_mut()) {
                tbl.remove("winter");
            }
            let out = toml::to_string_pretty(&toml::Value::Table(root)).map_err(|e| e.to_string())?;
            std::fs::write(&path, out).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        AgentKind::Goose => {
            // Leave file intact if user edited custom YAML; inform user
            return Err(format!("Edit {} manually to remove `winter` extension", path.display()));
        }
        _ => {
            let mut root: Value = serde_json::from_str(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
            let key = match kind {
                AgentKind::Zed => "context_servers",
                AgentKind::OpenCode => "mcp",
                AgentKind::VsCode => "servers",
                _ => "mcpServers",
            };
            if let Some(map) = root.get_mut(key).and_then(|v| v.as_object_mut()) {
                map.remove("winter");
            }
            let out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
            std::fs::write(&path, out).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(format!("Disconnected {}", kind.name()))
}

pub fn connect_all_detected(cli_only: bool) -> Vec<(AgentKind, Result<String, String>)> {
    let mut results = Vec::new();
    for &kind in &AgentKind::ALL {
        if is_detected(kind) || matches!(kind, AgentKind::ClaudeCode | AgentKind::Codex | AgentKind::Cursor | AgentKind::Antigravity) {
            results.push((kind, connect(kind, None, cli_only)));
        }
    }
    results
}

pub fn copy_snippet(kind: AgentKind) -> String {
    let cmd = clean_bin_string();
    match kind {
        AgentKind::ClaudeCode => format!("claude mcp add winter -- \"{cmd}\" mcp"),
        AgentKind::Codex => format!("codex mcp add winter -- \"{cmd}\" mcp"),
        AgentKind::VsCode => {
            let payload = json!({"name": "winter", "type": "stdio", "command": cmd, "args": ["mcp"]});
            format!("code --add-mcp '{payload}'")
        }
        _ => format!("winter setup {}", kind.slug()),
    }
}

pub const AGENTS_SKILL_MD: &str = r#"# Winter Engine — Agent Guide

You are connected to **Winter Engine**, a minimalist AI-native 2D and 3D game engine in pure Rust.

## Verification Ladder (Summer-style workflow)

1. **Inspect context**: `winter_get_project_context` and `winter_get_scene` (or `winter tool get_scene`).
2. **Build & script**: `winter_add_node`, `winter_set_prop`, `winter_write_script`, `winter_batch`.
3. **Does it compile?**: `winter_get_script_errors` / `winter_get_diagnostics`.
4. **Does it look right?**: `winter_screenshot` with `target: "scene"` or `"game"` or `"viewport"`.
5. **Does the interaction work?**: `winter_run_verification` — runs a disposable headless instance with simulated key inputs (`press` / `key`), steps the simulation, asserts node positions/vars/HUD, and captures screenshots.

## CLI Equivalents

Every MCP tool is also available via shell:
- `winter dev [dir]` — scaffold & open Winter Studio
- `winter setup all --yes` — connect all detected coding agents
- `winter doctor` — verify setup, project, and agent connectors
- `winter ops search "<query>"` — search available engine operations
- `winter tool <slug> --args '<json>'` — execute any operation directly
"#;
