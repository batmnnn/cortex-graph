# Cortex — Product Requirements Document

## 1. Problem Statement
When studying papers, reading documentation, or writing code on a desktop, you constantly encounter high-value technical concepts (for example, `PagedAttention`, `Speculative Decoding`, `Vector Clock`, or `CRDT`) across browsers, editors, and PDFs. Most of those terms are forgotten because manually creating and linking notes in Obsidian breaks focus.

## 2. Product Goal
Build a lightweight, local-first desktop app and web dashboard that:
1. Captures text from the active macOS window while respecting a privacy blocklist.
2. Filters out everyday stopwords (`is`, `am`, `are`, `the`, ...) and extracts only high-value, low-frequency technical terms.
3. Stores concepts and their relationships in a local SQLite **Knowledge Graph Base** and syncs them directly as plain Markdown notes (`[[wikilinks]]`) in an Obsidian vault.
4. Uses an AI API to attach a concise explanation and reading links to any concept.

## 3. Core Features (4 Modules)

### Feature 1 — Desktop Window Capture & Privacy Blocklist
- **macOS Watcher (`mac-watcher/watch_mac.py`)**: Uses macOS Accessibility / AppleScript to read the frontmost app name, window title, and visible UI text every few seconds and sends it to `POST /api/capture`.
- **Privacy Filter (`server/src/privacy.rs`)**: Checks the app name and window title against a user-editable blocklist (`1password`, `keychain`, `bitwarden`, `signal`, `whatsapp`, `messages`, `incognito`, `private browsing`, `.env`). Blocked windows are dropped immediately before any text processing or storage.
- **Web Demo Simulator**: The **Capture** tab allows pasting any window text or running built-in presets (including a blocked `1Password` test) to demonstrate the pipeline live.

### Feature 2 — Rare-Term Filter (No Stopwords)
- **Implementation (`server/src/filter.rs`)**:
  - Tokenizes window text and drops common English stopwords, short words, numbers, and UI boilerplate.
  - Detects technical single words (CamelCase, acronyms, hyphenated terms) and 2-word domain phrases (e.g., `Speculative Decoding`, `KV Cache`).
  - Computes a transparent `rarity_score` in `[0.0, 1.0]` and saves only terms above `0.62`, while reporting how many stopwords were stripped.

### Feature 3 — Knowledge Graph Base & Obsidian Sync
- **SQLite Schema (`server/src/db.rs`)**:
  - `concepts`: canonical concept name, slug, rarity score, sighting count, summary, enrichment flag.
  - `links`: weighted edges between concepts that appear together in the same window (`co-occurred`) or are connected by AI (`ai-related`).
  - `sightings`: app name, window title, snippet, and timestamp for provenance.
  - `reading_links`: curated links attached to each concept.
  - `blocked_rules`: user-managed privacy rules.
- **Obsidian Sync (`server/src/obsidian.rs`)**: Writes one Markdown file per concept into `<vault>/Concepts/<Name>.md` with YAML frontmatter, `[[wikilinks]]` to connected concepts, reading materials, and recent sightings. Opening the vault folder in Obsidian renders the same graph natively.

### Feature 4 — AI Reading Companion
- **Implementation (`server/src/ai.rs`)**:
  - Triggered via `POST /api/concepts/:id/enrich` (from the **Enrich with AI** button in the Graph Inspector).
  - Calls an OpenAI-compatible API when `OPENAI_API_KEY` is configured to generate a plain-English summary, related concepts, and 3 reading links.
  - Falls back cleanly to a local study template + reference search links (Wikipedia, arXiv, GitHub) when no API key is set, so demos never fail offline.

## 4. Architecture Overview
```text
[macOS Active Window]
        │  (watch_mac.py, every 4s)
        ▼
POST /api/capture ──► [1. Privacy Blocklist] ──(blocked)──► Drop
                              │ (allowed)
                              ▼
                     [2. Rare-Term Filter]
                     (strip stopwords, score rarity)
                              │
                              ▼
                   [3. SQLite Knowledge Graph] ──► [Obsidian Vault .md files]
                              │
                              ▼
                   [4. AI Reading Companion] (optional OpenAI API)
                              │
                              ▼
                     [React Studio Web UI]
```

## 5. Non-Goals (Kept Out Intentionally)
- No background screen-recording or raw screenshots stored on disk.
- No cloud database or mandatory user accounts—everything lives locally in one SQLite file and one Obsidian folder.
- No heavy local LLM downloads or custom Obsidian plugin required.
