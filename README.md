# Cortex — Desktop Knowledge Graph & Obsidian Sync

Cortex captures high-value technical concepts from your active desktop windows, filters out common stopwords (`is`, `am`, `are`, `the`, ...), builds a linked **Knowledge Graph Base** in SQLite, writes plain Markdown notes (`[[wikilinks]]`) directly into an **Obsidian** vault, and uses an AI API to attach summaries and reading links.

## How It Works (4 Simple Features)

1. **Desktop Capture + Privacy Blocklist** (`mac-watcher/watch_mac.py`, `server/src/privacy.rs`)
   - Reads the active macOS app name, window title, and visible text every few seconds.
   - Immediately drops private windows (`1Password`, `Keychain`, `Incognito`, `Signal`, `.env`, or any custom rule you add).
2. **Rare-Term Filter** (`server/src/filter.rs`)
   - Strips common English stopwords and UI boilerplate.
   - Scores technical terms and 2-word phrases (`PagedAttention`, `KV Cache`, `Speculative Decoding`, `Vector Clock`) by rarity and keeps only high-value terms.
3. **Knowledge Graph Base + Obsidian Vault** (`server/src/db.rs`, `server/src/obsidian.rs`)
   - Stores `concepts`, `links`, `sightings`, and `reading_links` in a single SQLite database (`WAL` mode).
   - Concepts seen together in the same window are linked automatically.
   - Every concept is written as `vault/Concepts/<Concept>.md` with `[[wikilinks]]` so Obsidian displays the graph natively—no plugin required.
4. **AI Reading Companion** (`server/src/ai.rs`)
   - Click **Enrich with AI** on any concept to attach a plain-English summary and 3 reading links via an OpenAI-compatible API (`OPENAI_API_KEY`), with a clean built-in offline fallback when no key is set.

## Repository Layout

```text
.
├── Cargo.toml                  # Rust workspace
├── PRD.md                      # Concise product spec (current 4-feature app)
├── PRD-full-vision.md          # Original full-scale Cortex OS specification (long-term roadmap)
├── server/                     # Slim Rust backend (Axum + SQLite + Reqwest)
│   └── src/
│       ├── main.rs             # 9 REST endpoints + static UI serving
│       ├── privacy.rs          # Editable window/app blocklist
│       ├── filter.rs           # Stopword removal + rare-term scoring
│       ├── db.rs               # 4-table SQLite Knowledge Graph Base
│       ├── obsidian.rs         # Markdown + [[wikilinks]] vault writer
│       ├── ai.rs               # Optional AI API + offline fallback
│       └── seed.rs             # 8-concept demo dataset
├── mac-watcher/
│   └── watch_mac.py            # Tiny zero-dependency macOS window watcher
└── studio-ui/                  # 4-tab React + TypeScript + Tailwind UI
```

## Quickstart

### 1. Run Backend Tests
```bash
cargo test
```

### 2. Build the Web UI and Start the Local Server
```bash
cd studio-ui && npm install && npm run build && cd ..
cargo run -- --port 14780 --db ./cortex.sqlite --vault ./vault --static-dir ./studio-ui/dist
```
Open `http://127.0.0.1:14780` in your browser. Point Obsidian at the `./vault` folder to open the synced notes.

*(Optional)* Enable live AI reading notes by exporting your key before starting the server:
```bash
export OPENAI_API_KEY="sk-..."
# Optional overrides: OPENAI_BASE_URL, OPENAI_MODEL (defaults to gpt-4o-mini)
```

### 3. Run the macOS Desktop Watcher (macOS only)
Grant your Terminal Accessibility permission in **System Settings → Privacy & Security → Accessibility**, then run:
```bash
python3 mac-watcher/watch_mac.py
```

### 4. Static Web Demo Mode
When `studio-ui` is hosted without the Rust server (such as on Grok Build), it automatically switches to **Demo Mode** so Capture, Rare-Term Filtering, Knowledge Graph exploration, Obsidian Markdown preview, and Privacy rules all work right in the browser.
