---
title: "PagedAttention"
rarity_score: 0.94
sightings: 1
ai_enriched: true
tags: [cortex, concept]
---

# PagedAttention

An attention memory layout inspired by OS virtual memory paging that splits a transformer's KV cache into non-contiguous fixed-size blocks so memory is not wasted on fragmentation.

## Connected Concepts
- [[KV Cache]]
- [[Virtual Memory]]

## Reading Materials
- [vLLM: PagedAttention Paper](https://arxiv.org/abs/2309.06180) — Original paper introducing paged KV blocks.
- [vLLM Architecture Docs](https://docs.vllm.ai/en/latest/) — How block tables map logical tokens to physical GPU memory.

## Recent Window Sightings
- **Safari** — _Efficient Memory Management for Large Language Model Serving — arXiv_: "PagedAttention divides each sequence's KV cache into blocks that can live anywhere in GPU memory."
