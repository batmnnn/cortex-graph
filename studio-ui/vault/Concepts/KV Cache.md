---
title: "KV Cache"
rarity_score: 0.88
sightings: 1
ai_enriched: true
tags: [cortex, concept]
---

# KV Cache

Cached key and value tensors from earlier transformer tokens so autoregressive decoding does not recompute attention over the full prompt at every step.

## Connected Concepts
- [[PagedAttention]]
- [[Speculative Decoding]]

## Reading Materials
- [Transformer Inference Arithmetic](https://kipp.ly/transformer-inference-arithmetic/) — Clear memory-bandwidth math for KV caching.

## Recent Window Sightings
- **VS Code** — _kv_cache.rs — inference-engine_: "Each generated token appends one key-value pair per layer into the KV cache."
