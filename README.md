# Cortex OS — Ambient macOS Knowledge Engine & Knowledge Graph Base

Cortex OS is a local-first ambient knowledge engine for macOS built around a **first-class Knowledge Graph Base (KGB)** synchronized bidirectionally with **Obsidian**. It observes active and co-active macOS windows through a zero-pixel-first perception cascade, filters raw screen text through a hard Privacy Firewall and **Personal Information Gain (PIG)** scorer, fuses cross-window concepts into a typed temporal graph, writes Two-Zone safe Obsidian notes and JSON Canvas 1.0 maps, and exposes the live graph via a Knowledge Graph Studio UI, an Obsidian Companion Plugin, and a local MCP server.

See `PRD.md` for the full end-to-end specification.

## Repository Structure

```text
.
├── PRD.md                     # Complete 12-section + 2-appendix Product Requirements Document
├── Cargo.toml                 # Rust workspace root
├── crates/
│   ├── cortex-core/           # Canonical Knowledge Graph Base (SQLite WAL + FTS5 + local vectors),
│   │                          # Entity Resolution, Privacy Firewall, Stage-1 Filter, PIG Engine,
│   │                          # Graph Intelligence (Lexical Horizon, Prereq Paths, Structural Holes,
│   │                          # Mastery Half-Life, Knowledge Debt), Obsidian Two-Zone AST Writer,
│   │                          # JSON Canvas 1.0 generator, and Tier-3 Grounded Enrichment Worker
│   ├── cortex-cli/            # `cortex` CLI for indexing, ingesting, querying, and exporting canvases
│   ├── cortex-server/         # Local HTTP REST + JSON-RPC 2.0 + Unix Domain Socket daemon
│   └── cortex-mcp/            # Local stdio MCP server exposing 6 KGB tools to AI coding agents
├── studio-ui/                 # Live Knowledge Graph Studio web app (Vite + React + Tailwind)
├── obsidian-plugin/           # Lightweight TypeScript Obsidian Companion Plugin (`esbuild`)
└── macos-app/CortexOS/        # Native macOS 14+ SwiftUI/AppKit app (Menu Bar, Tier-0/1/2 Perception,
                               # mlx-swift Local AI, Cmd+Shift+K Ambient HUD, Native Graph Studio)
```

## Quickstart

### 1. Run the Full Rust Test Suite (92 Tests: Unit, Fuzz, Red-Team & Scale)
```bash
cargo test --workspace
```
*(Requires Rust 1.85+ / `stable` toolchain.)*

### 2. Run the Live Knowledge Graph Server & Studio UI
Build the Studio UI and start `cortex-server` (seeds a realistic multi-window KGB and Obsidian vault into `./demo-vault` on first run):

```bash
cd studio-ui && npm install && npm run build && cd ..
cargo run -p cortex-server -- \
  --port 14780 \
  --db ./cortex_kgb.sqlite \
  --vault ./demo-vault \
  --seed-if-empty \
  --static-dir ./studio-ui/dist
```

Open `http://127.0.0.1:14780` in your browser (or run `cd studio-ui && npm run dev` on port `14781` with hot reload proxied to `14780`).

The Studio talks to that local server when it answers. If `/api` is missing — which is the case for a static publish of `studio-ui` — the same screens load a seeded sample Knowledge Graph Base and label the session **Sample**. Nothing from that sample is written to a vault.

### 3. Use the `cortex` CLI Directly Against Any Obsidian Vault
```bash
cargo run -p cortex-cli -- --db ./cortex_kgb.sqlite --vault ./demo-vault demo
cargo run -p cortex-cli -- --db ./cortex_kgb.sqlite search "rejection sampling"
cargo run -p cortex-cli -- --db ./cortex_kgb.sqlite holes
cargo run -p cortex-cli -- --db ./cortex_kgb.sqlite debt
```

### 4. Connect the Local MCP Server to Cursor or Claude Desktop
```bash
cargo build --release -p cortex-mcp
```
Point your MCP client at `./target/release/cortex-mcp --db /path/to/cortex_kgb.sqlite --vault /path/to/ObsidianVault`.
Exposes `kgb.search_concepts`, `kgb.get_neighborhood`, `kgb.get_active_session`, `kgb.find_learning_path`, `kgb.get_knowledge_debt`, and `kgb.promote_concept`.

### 5. Build the Obsidian Companion Plugin
```bash
cd obsidian-plugin
npm install && npm run build
```
Copy `manifest.json`, `main.js`, and `styles.css` into `<YourVault>/.obsidian/plugins/cortex-os/`.

### 6. Build the Native macOS App (on macOS 14+ Apple Silicon)
```bash
cd macos-app/CortexOS
swift build        # or `xcodegen generate` to open CortexOS.xcodeproj in Xcode
```
