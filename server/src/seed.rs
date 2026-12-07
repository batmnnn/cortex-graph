use anyhow::Result;
use std::collections::HashMap;
use std::path::Path;

use crate::db::Database;
use crate::filter::slugify;
use crate::obsidian::sync_all_notes;

struct SeedConcept<'a> {
    name: &'a str,
    rarity: f64,
    summary: &'a str,
    app: &'a str,
    window: &'a str,
    snippet: &'a str,
    links: &'a [(&'a str, &'a str, &'a str)],
}

const DEMO_CONCEPTS: &[SeedConcept<'static>] = &[
    SeedConcept {
        name: "PagedAttention",
        rarity: 0.94,
        summary: "An attention memory layout inspired by OS virtual memory paging that splits a transformer's KV cache into non-contiguous fixed-size blocks so memory is not wasted on fragmentation.",
        app: "Safari",
        window: "Efficient Memory Management for Large Language Model Serving — arXiv",
        snippet: "PagedAttention divides each sequence's KV cache into blocks that can live anywhere in GPU memory.",
        links: &[
            ("vLLM: PagedAttention Paper", "https://arxiv.org/abs/2309.06180", "Original paper introducing paged KV blocks."),
            ("vLLM Architecture Docs", "https://docs.vllm.ai/en/latest/", "How block tables map logical tokens to physical GPU memory."),
        ],
    },
    SeedConcept {
        name: "KV Cache",
        rarity: 0.88,
        summary: "Cached key and value tensors from earlier transformer tokens so autoregressive decoding does not recompute attention over the full prompt at every step.",
        app: "VS Code",
        window: "kv_cache.rs — inference-engine",
        snippet: "Each generated token appends one key-value pair per layer into the KV cache.",
        links: &[
            ("Transformer Inference Arithmetic", "https://kipp.ly/transformer-inference-arithmetic/", "Clear memory-bandwidth math for KV caching."),
        ],
    },
    SeedConcept {
        name: "Speculative Decoding",
        rarity: 0.91,
        summary: "An inference speedup where a small draft model guesses several tokens ahead and the large target model verifies them in one parallel forward pass without changing output quality.",
        app: "Arc",
        window: "Accelerating LLM Decoding with Speculative Sampling — arXiv",
        snippet: "Speculative decoding drafts multiple tokens cheaply and verifies them in parallel.",
        links: &[
            ("Fast Inference via Speculative Decoding", "https://arxiv.org/abs/2211.17192", "Foundational paper with acceptance rule proof."),
            ("Hugging Face Assisted Generation", "https://huggingface.co/blog/assisted-generation", "Visual walkthrough of draft-and-verify decoding."),
        ],
    },
    SeedConcept {
        name: "Rejection Sampling",
        rarity: 0.87,
        summary: "A Monte Carlo method for sampling from a hard target distribution using proposals from an easier distribution; speculative decoding adapts it so accepted tokens match the target model exactly.",
        app: "Arc",
        window: "Accelerating LLM Decoding with Speculative Sampling — arXiv",
        snippet: "Modified rejection sampling accepts a draft token with probability min(1, p(x)/q(x)).",
        links: &[
            ("Rejection Sampling — Wikipedia", "https://en.wikipedia.org/wiki/Rejection_sampling", "Short geometric intuition and algorithm."),
        ],
    },
    SeedConcept {
        name: "Virtual Memory",
        rarity: 0.82,
        summary: "An operating system abstraction that maps contiguous virtual addresses onto non-contiguous physical pages via a page table.",
        app: "Preview",
        window: "Operating Systems: Three Easy Pieces — Chapter 18 Paging",
        snippet: "Paging splits virtual memory into fixed-size pages mapped by a per-process page table.",
        links: &[
            ("OSTEP: Paging Introduction", "https://pages.cs.wisc.edu/~remzi/OSTEP/vm-paging.pdf", "Classic textbook chapter explaining page tables."),
        ],
    },
    SeedConcept {
        name: "Vector Clock",
        rarity: 0.89,
        summary: "A logical timestamp array maintained by each node in a distributed system to detect causality and concurrent conflicts without relying on synchronized wall clocks.",
        app: "Safari",
        window: "Designing Data-Intensive Applications — Chapter 5 Replication",
        snippet: "Vector clocks track causal history across replicas so concurrent writes are never silently dropped.",
        links: &[
            ("Vector Clock — Wikipedia", "https://en.wikipedia.org/wiki/Vector_clock", "Algorithm and partial-order rules."),
        ],
    },
    SeedConcept {
        name: "CRDT",
        rarity: 0.86,
        summary: "Conflict-Free Replicated Data Types are data structures that can be edited independently on multiple devices and merged automatically without coordination.",
        app: "VS Code",
        window: "sync_notes.rs — local-first-sync",
        snippet: "CRDTs guarantee strong eventual consistency when offline edits merge.",
        links: &[
            ("crdt.tech", "https://crdt.tech/", "Curated papers, talks, and implementations for CRDTs."),
        ],
    },
    SeedConcept {
        name: "SQLite WAL",
        rarity: 0.84,
        summary: "Write-Ahead Logging in SQLite appends changes to a separate log file so readers never block writers and local apps stay fast and crash-safe.",
        app: "Terminal",
        window: "sqlite3 cortex.sqlite",
        snippet: "Enabling PRAGMA journal_mode = WAL lets the web UI read while the desktop watcher writes.",
        links: &[
            ("SQLite Write-Ahead Logging Docs", "https://www.sqlite.org/wal.html", "Official guide to WAL mode and checkpointing."),
        ],
    },
];

const DEMO_EDGES: &[(&str, &str, &str)] = &[
    ("PagedAttention", "KV Cache", "optimizes"),
    ("PagedAttention", "Virtual Memory", "inspired-by"),
    ("Speculative Decoding", "Rejection Sampling", "uses"),
    ("Speculative Decoding", "KV Cache", "co-occurred"),
    ("Vector Clock", "CRDT", "co-occurred"),
    ("CRDT", "SQLite WAL", "local-first"),
];

pub fn seed_demo(db: &Database, vault_dir: &Path) -> Result<usize> {
    let mut ids: HashMap<String, i64> = HashMap::new();

    for item in DEMO_CONCEPTS {
        let concept = db.upsert_concept(item.name, &slugify(item.name), item.rarity)?;
        db.add_sighting(concept.id, item.app, item.window, item.snippet)?;
        let links: Vec<(String, String, String)> = item
            .links
            .iter()
            .map(|(t, u, n)| ((*t).to_string(), (*u).to_string(), (*n).to_string()))
            .collect();
        db.save_enrichment(concept.id, item.summary, &links)?;
        ids.insert(item.name.to_string(), concept.id);
    }

    for (a, b, rel) in DEMO_EDGES {
        if let (Some(&id_a), Some(&id_b)) = (ids.get(*a), ids.get(*b)) {
            db.add_or_bump_link(id_a, id_b, rel)?;
        }
    }

    sync_all_notes(db, vault_dir)?;
    Ok(DEMO_CONCEPTS.len())
}
