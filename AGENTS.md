# Winter Engine — Agent Guide

You are an AI coding agent connected to **Winter Engine**, a minimalist 2D and 3D AI-native game engine written in pure Rust (Unlicense).

## Interface Overview (Summer-style)

- **Project files:** `winter.toml` (unified 2D/3D scene + world settings) and `scripts/*.ws` (WinterScript).
- **Project memory (`.winter/`):** `project.json`, `GameSoul.md`, `build-plan.md`, `memory/decisions.md`.
- **Operation values:** Accept both standard JSON (`[0, 10, 0]`, `"#38bdf8"`) and Summer-style variant strings (`"Vector3(0, 10, 0)"`, `"Color(0.2, 0.7, 1, 1)"`).

## The Verification Ladder

1. **Inspect:** `winter_get_project_context` → `winter_get_scene`
2. **Build & Script:** `winter_add_node`, `winter_set_prop`, `winter_write_script`, `winter_batch`
3. **Compile Check:** `winter_get_script_errors` / `winter_get_diagnostics`
4. **Visual Inspection:** `winter_screenshot` (`target`: `"viewport"` | `"scene"` | `"game"`) returns real rendered PNG pixels
5. **Gameplay Verification:** `winter_run_verification` runs a disposable headless instance with simulated inputs (`press`, `tap`, `release`, `step`), assertions (`exists`, `not_exists`, `var_gte`, `pos_moved`), and screenshot capture

## Shell Equivalents

Every MCP tool also runs from the CLI:
- `winter ops search "<words>"`
- `winter tool <slug> --args '<json>'`
- `winter screenshot --target game --out shot.png`
- `winter verify --steps 30`
- `winter doctor`
