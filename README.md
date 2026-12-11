# Winter Engine

<div align="center">

### Minimalist AI-native 2D & 3D game engine in pure Rust.

**Pure Rust · 2D & 3D · Summer-style MCP & CLI interface · Frictionless 1-setup connector for all mainstream coding agents · Public domain (The Unlicense).**

</div>

---

## Highlights

- **100% Pure Rust, Single Binary (`winter`):** Zero Node.js, zero Python, zero Godot runtime dependencies. Includes the desktop **Winter Studio**, **MCP server**, **CLI**, **WinterScript VM**, **2D/3D software rasterizer**, **physics**, and **procedural WAV SFX synthesizer** in one native binary.
- **Minimalist Summer-style Interface:** Familiar CLI (`winter dev`, `winter setup`, `winter doctor`, `winter ops search`, `winter tool`), `.winter/` persistent project memory (`GameSoul.md`, `build-plan.md`, `decisions.md`), and the full AI Verification Ladder (`winter_get_script_errors` → `winter_screenshot` → `winter_run_verification`).
- **Frictionless One-Setup Connector (`winter setup`):** Connects **all 18 mainstream coding agents** in one command (`winter setup all --yes`) or 1 click inside Winter Studio (`⚡ Agents`):
  - **Claude Code** (`~/.claude.json` / `.mcp.json`)
  - **OpenAI Codex** (`~/.codex/config.toml`)
  - **Cursor** (`~/.cursor/mcp.json` / `.cursor/mcp.json`)
  - **Antigravity** (`~/.gemini/config/mcp_config.json`)
  - **VS Code / GitHub Copilot** (`User/mcp.json` / `.vscode/mcp.json`)
  - **Windsurf**, **Devin Desktop**, **Zed**, **OpenCode**, **Cline**, **Roo Code**, **Kilo Code**, **Claude Desktop**, **Gemini CLI**, **Goose**, **Kiro**, **Trae**, **Warp**
- **2D & 3D Unified Scene + WinterScript (`.ws`):** Build 3D platformers/arenas, 2D arcades/top-down games, or 2D+3D hybrids with deterministic headless rendering and live Studio hot-sync over local IPC.

---

## Quick Start

### Build & Install

```bash
cargo install --path .
```

### Start a Game Now (like `summer dev`)

```bash
winter dev
```

Scaffolds a playable starter project (`Frost Peak` 3D platformer, or pass `--template 2d-arcade`) and opens **Winter Studio**, ready for your coding agent.

### Connect Your Coding Agents (One Setup)

Connect all detected coding agents at once:

```bash
winter setup all --yes
```

Or connect a specific agent:

```bash
winter setup claude-code --yes
winter setup cursor --yes
winter setup codex --yes
winter setup antigravity --yes
winter setup vscode --yes
```

Prefer CLI-only mode (installs `AGENTS.md` without modifying MCP configs)?

```bash
winter setup claude-code --cli
```

Check setup health at any time:

```bash
winter doctor
```

---

## Templates

| Template | Mode | Description |
|---|---|---|
| `3d-platformer` | 3D | **Frost Peak** — 3D snowy platformer with jumping, collectibles & follow camera |
| `2d-arcade` | 2D | **Glacier Dash** — 2D arcade star collector & meteor dodger |
| `3d-arena` | 3D | **Snowball Arena** — 3D arena shooter with projectiles |
| `2d-topdown` | 2D | **Ice Cavern** — 2D top-down explorer |
| `blank` | 3D | Minimal clean 3D/2D canvas |

Create one directly:

```bash
winter create my-game --template 2d-arcade
```

---

## AI Agent Workflow (MCP & CLI)

When Winter Studio is open, `winter mcp` and `winter tool` drive the live viewport over local TCP IPC. When Winter Studio is closed, they edit `winter.toml`, compile scripts, render screenshots, and run verification probes headlessly.

### Verification Ladder

1. **Inspect:** `winter_get_project_context`, `winter_get_scene`
2. **Build & Script:** `winter_add_node`, `winter_set_prop`, `winter_write_script`, `winter_batch`
3. **Compile Check:** `winter_get_script_errors`, `winter_get_diagnostics`
4. **Visual Check:** `winter_screenshot` (`target`: `"viewport"` | `"scene"` | `"game"`) — returns PNG pixels
5. **Gameplay Probe:** `winter_run_verification` — disposable headless simulation with key inputs & assertions

### Shell Equivalents

```bash
winter ops search "screenshot"
winter tool winter_get_scene
winter tool winter_add_node --args '{"name":"Crystal","kind":"Mesh3D","mesh":"cone","position":"Vector3(0,2,0)","color":"#38bdf8"}'
winter screenshot --target game --out shot.png
winter verify --steps 60
winter sfx coin --out coin.wav
```

---

## License

Dedicated to the public domain under **The Unlicense**. See [LICENSE](LICENSE).
