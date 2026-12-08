---
title: "Speculative Decoding"
rarity_score: 0.91
sightings: 1
ai_enriched: true
tags: [cortex, concept]
---

# Speculative Decoding

An inference speedup where a small draft model guesses several tokens ahead and the large target model verifies them in one parallel forward pass without changing output quality.

## Connected Concepts
- [[KV Cache]]
- [[Rejection Sampling]]

## Reading Materials
- [Fast Inference via Speculative Decoding](https://arxiv.org/abs/2211.17192) — Foundational paper with acceptance rule proof.
- [Hugging Face Assisted Generation](https://huggingface.co/blog/assisted-generation) — Visual walkthrough of draft-and-verify decoding.

## Recent Window Sightings
- **Arc** — _Accelerating LLM Decoding with Speculative Sampling — arXiv_: "Speculative decoding drafts multiple tokens cheaply and verifies them in parallel."
