---
title: "Rejection Sampling"
rarity_score: 0.87
sightings: 1
ai_enriched: true
tags: [cortex, concept]
---

# Rejection Sampling

A Monte Carlo method for sampling from a hard target distribution using proposals from an easier distribution; speculative decoding adapts it so accepted tokens match the target model exactly.

## Connected Concepts
- [[Speculative Decoding]]

## Reading Materials
- [Rejection Sampling — Wikipedia](https://en.wikipedia.org/wiki/Rejection_sampling) — Short geometric intuition and algorithm.

## Recent Window Sightings
- **Arc** — _Accelerating LLM Decoding with Speculative Sampling — arXiv_: "Modified rejection sampling accepts a draft token with probability min(1, p(x)/q(x))."
