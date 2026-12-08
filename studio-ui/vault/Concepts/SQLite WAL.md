---
title: "SQLite WAL"
rarity_score: 0.84
sightings: 1
ai_enriched: true
tags: [cortex, concept]
---

# SQLite WAL

Write-Ahead Logging in SQLite appends changes to a separate log file so readers never block writers and local apps stay fast and crash-safe.

## Connected Concepts
- [[CRDT]]

## Reading Materials
- [SQLite Write-Ahead Logging Docs](https://www.sqlite.org/wal.html) — Official guide to WAL mode and checkpointing.

## Recent Window Sightings
- **Terminal** — _sqlite3 cortex.sqlite_: "Enabling PRAGMA journal_mode = WAL lets the web UI read while the desktop watcher writes."
