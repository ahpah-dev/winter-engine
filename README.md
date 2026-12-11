# Winter Engine

<div align="center">

### Minimalist AI-native 2D & 3D game engine in pure Rust.

**Pure Rust · 2D & 3D · Summer-style MCP & CLI interface · Frictionless 1-setup connector for all mainstream coding agents · Public domain (The Unlicense).**

</div>

---

## Highlights

- **100% Pure Rust, Single Binary (`winter`):** Zero Node.js, zero Python, zero Godot runtime dependencies. Bundles a **3-Workspace Creative Suite** (**Scene Engine** + **3D Modeling & Sculpting Studio** + **2D Illustration & Sprite Studio**), **MCP server**, **CLI**, **WinterScript 2.0 VM**, **GPU `wgpu` 4× MSAA PBR renderer**, **physics**, and **procedural WAV SFX synthesizer** in one native binary.
- **Minimalist Summer-style Interface:** Familiar CLI (`winter dev`, `winter setup`, `winter doctor`, `winter ops search`, `winter tool`), `.winter/` persistent project memory (`GameSoul.md`, `build-plan.md`, `decisions.md`), and the full AI Verification Ladder (`winter_get_script_errors` → `winter_screenshot` → `winter_run_verification`).
- **Frictionless One-Setup Connector (`winter setup`):** Connects **all 18 mainstream coding agents** in one command (`winter setup all --yes`) or 1 click inside Winter Studio (`⚡ Agents`):
  - **Claude Code** (`~/.claude.json` / `.mcp.json`)
  - **OpenAI Codex** (`~/.codex/config.toml`)
  - **Cursor** (`~/.cursor/mcp.json` / `.cursor/mcp.json`)
  - **Antigravity** (`~/.gemini/config/mcp_config.json`)
  - **VS Code / GitHub Copilot** (`User/mcp.json` / `.vscode/mcp.json`)
  - **Windsurf**, **Devin Desktop**, **Zed**, **OpenCode**, **Cline**, **Roo Code**, **Kilo Code**, **Claude Desktop**, **Gemini CLI**, **Goose**, **Kiro**, **Trae**, **Warp**
- **Hardware-Accelerated Pure-Rust 2D & 3D Game Engine (`wgpu`):**
  - **GPU 3D Pipeline (4× MSAA, Cook-Torrance GGX PBR):** Full Vulkan / DirectX 12 / Metal GPU rendering via `wgpu` + WGSL shaders — 2048×2048 hardware 3×3 soft PCF shadow map, procedural atmospheric sky + solar corona + starfield, analytical `fwidth()` infinite ground grid, up to 6 dynamic point lights, procedural world patterns (`Solid`, `Checker`, `Grid`, `Stripes`, `Frost`), ACES filmic tone mapping, and automatic headless GPU screenshot capture (with CPU fallback when no GPU is present).
  - **High-Poly Smooth Cached GPU Meshes (14 types):** Beveled studio `Box`, 48×32 `Sphere`, 48×24 `Capsule`, 48-seg `Cylinder`/`Cone`/`Torus`, curved 24-seg `Arch`, `Wedge`, 12-step `Stairs`, 5-tier sculpted alpine `Tree`, smooth displaced `Rock`, 64×64 (8,192-tri) `Terrain` heightmap with altitude rock/ice/snow shading, and `CustomObj` Wavefront `.obj` import.
  - **Hardware 2D Layer:** GPU-batched rounded rects, antialiased circles, soft drop shadows, emissive bloom halos, particles, and crisp typography.
  - **Physics & WinterScript 2.0 (`.ws`):** Grounded detection (`is_on_floor`), static & dynamic-dynamic collisions, terrain height collisions, spatial queries (`raycast`, `overlap_sphere`, `find_by_tag`, `nearest_with_tag`), dicts/lists/`for x in list`, `@export` inspector variables, simulated particle bursts (`emit_particles`), smooth camera follow & screen shake (`cam_follow`, `shake`), multi-scene switching (`load_scene`), and procedural WAV SFX.
  - **Standalone HTML5 Web Export:** 1-click **Export Web** (or `winter export --out dist/index.html` / `winter_export_web`) produces a zero-dependency single-file playable browser game.
- **Full-Fledged 3D Modeling & Sculpting Studio (`Model 3D` Workspace):**
  - Live 4× MSAA GPU-accelerated PBR sculpting viewport with 3-point studio lighting (`Clay`, `Frost`, `Chrome`, `Gold`, `Obsidian` material presets + custom Albedo/Metallic/Roughness).
  - Real-time 3D **Sculpt Brushes** (`Inflate`, `Carve`, `Smooth`, `Grab`, `Flatten`, `Pinch`) with radius/strength sliders, live brush rings, and X-axis mirror symmetry.
  - **Topology & Deform Modifiers:** Face/Vertex selection, `Extrude`, `Inset`, `Subdivide (Smooth / Flat)`, `Laplacian Smooth`, `Mirror X/Y`, `Flip Normals`, `Twist`, `Taper`, `Noise Displace`, and wireframe overlay.
  - **Multi-Format 3D Import & Export:** Native pure-Rust import for **`.obj`**, **Binary/ASCII `.stl`**, and **`.glb` / `.gltf` 2.0**; export to **`.obj`** and **`.stl`**; and 1-click **Send to Scene** (or open any scene `Mesh3D` directly in `Model 3D`).
- **Full-Fledged 2D Illustration & Sprite Studio (`Draw 2D` Workspace):**
  - Multi-layer RGBA raster canvas (`64² Pixel`, `128² Sprite`, `512²`, `1024²`, `1280×720`) with per-layer **Blend Modes** (`Normal`, `Multiply`, `Screen`, `Add`), opacity, visibility, lock, reorder, duplicate, merge down, flip, and Undo/Redo.
  - Smooth interpolated **Brush**, **Airbrush**, **Pixel Pen**, **Eraser**, **Flood Fill**, **Eyedropper**, **Line**, **Rect**, and **Ellipse** tools with live **Symmetry Modes** (`Mirror X`, `Mirror Y`, `Quad 4x`, `Radial 8x`) and curated color swatches.
  - **Multi-Format 2D Import & Export:** Import **`.png`**, **`.jpg`**, **`.bmp`**, and **`.webp`** directly as layers or textured `Sprite2D` scene nodes; export **`.png`**; and 1-click **Send to Scene (Sprite2D)**.
- **Professional Minimalist Winter Studio UI:** Unified 3-workspace top bar (`Scene` | `Model 3D` | `Draw 2D`), native **Import** menu, cohesive `44px` vertical pro tool rails with custom monochrome vector icons (`egui::Painter`, zero emojis), recessed segmented controls, colored X/Y/Z axis scrubbers, `Ctrl+K` command palette, zero-jump scene outliner, tabbed bottom drawer, and 1-click **Agents** connector modal.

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
