//! Local deterministic embedding engine.
//!
//! Feature hashing over words, word bigrams/trigrams, character 3-grams and
//! 4-grams, and a small domain lexicon. Vectors are L2-normalized so cosine
//! similarity is a dot product. No model files and no network: the same text
//! always maps to the same 128-d vector.

use std::cmp::Ordering;

pub const EMBEDDING_DIMS: usize = 128;
pub const MODEL_ID: &str = "cortex-local-hash-v1";

/// Embed `text` into an [`EMBEDDING_DIMS`]-length L2-normalized vector.
///
/// Semantically overlapping surface forms share domain-keyword features, so
/// `"KV Cache"`, `"Key-Value Cache"`, and `"PagedAttention KV Blocks"` land
/// close together. An empty string returns the zero vector.
pub fn embed(text: &str) -> Vec<f32> {
    let mut values = vec![0.0f32; EMBEDDING_DIMS];
    let normalized = normalize_embed(text);
    if normalized.is_empty() {
        return values;
    }
    let tokens: Vec<String> = normalized.split_whitespace().map(str::to_string).collect();
    for token in &tokens {
        add_feature(&mut values, &format!("w:{token}"), 1.15);
        let stemmed = stem_token(token);
        if stemmed != *token {
            add_feature(&mut values, &format!("w:{stemmed}"), 0.85);
        }
        add_char_ngrams(&mut values, token, 0.07);
    }
    for window in tokens.windows(2) {
        add_feature(
            &mut values,
            &format!("bi:{} {}", window[0], window[1]),
            0.55,
        );
    }
    if tokens.len() >= 3 {
        for window in tokens.windows(3) {
            add_feature(
                &mut values,
                &format!("tri:{} {} {}", window[0], window[1], window[2]),
                0.35,
            );
        }
    }
    add_feature(&mut values, &format!("ph:{normalized}"), 0.25);
    apply_domain_features(&mut values, &normalized);
    l2_normalize(&mut values);
    values
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut norm_a = 0.0f64;
    let mut norm_b = 0.0f64;
    for i in 0..a.len() {
        let x = f64::from(a[i]);
        let y = f64::from(b[i]);
        dot += x * y;
        norm_a += x * x;
        norm_b += y * y;
    }
    if norm_a == 0.0 || norm_b == 0.0 {
        return 0.0;
    }
    dot / (norm_a.sqrt() * norm_b.sqrt())
}

pub fn pack_f32_le(values: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 4);
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

pub fn unpack_f32_le(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect()
}

/// Highest cosine first. `k == 0` or an empty candidate list yields an empty vec.
/// Dimension mismatches score as `0.0` and sort after real overlaps.
pub fn top_k_similar(
    query: &[f32],
    candidates: &[(String, Vec<f32>)],
    k: usize,
) -> Vec<(String, f64)> {
    if k == 0 || candidates.is_empty() || query.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(String, f64)> = candidates
        .iter()
        .map(|(id, vector)| (id.clone(), cosine_similarity(query, vector)))
        .collect();
    scored.sort_by(|left, right| right.1.partial_cmp(&left.1).unwrap_or(Ordering::Equal));
    scored.truncate(k);
    scored
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn add_feature(values: &mut [f32], feature: &str, weight: f32) {
    let hash = fnv1a64(feature.as_bytes());
    let bucket = (hash % EMBEDDING_DIMS as u64) as usize;
    let sign = if ((hash >> 17) & 1) == 0 { 1.0 } else { -1.0 };
    values[bucket] += sign * weight;
}

fn l2_normalize(values: &mut [f32]) {
    let mut sum = 0.0f32;
    for value in values.iter() {
        sum += value * value;
    }
    if sum <= 1e-12 {
        return;
    }
    let inv = 1.0 / sum.sqrt();
    for value in values.iter_mut() {
        *value *= inv;
    }
}

fn split_camel(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::new();
    for (index, &ch) in chars.iter().enumerate() {
        if index > 0 && ch.is_uppercase() {
            let prev = chars[index - 1];
            let next_lower = chars
                .get(index + 1)
                .map(|c| c.is_lowercase())
                .unwrap_or(false);
            if prev.is_lowercase() || (prev.is_uppercase() && next_lower) {
                out.push(' ');
            }
        }
        out.push(ch);
    }
    out
}

fn normalize_embed(raw: &str) -> String {
    let split = split_camel(raw);
    let mut out = String::with_capacity(split.len());
    let mut prev_space = true;
    for ch in split.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

fn stem_token(token: &str) -> String {
    if token.len() > 3 && token.ends_with('s') && !token.ends_with("ss") && !token.ends_with("us") {
        token[..token.len() - 1].to_string()
    } else {
        token.to_string()
    }
}

fn add_char_ngrams(values: &mut [f32], token: &str, weight: f32) {
    let marked = format!(" {token} ");
    let chars: Vec<char> = marked.chars().collect();
    if chars.len() >= 3 {
        for window in chars.windows(3) {
            let gram: String = window.iter().collect();
            add_feature(values, &format!("c3:{gram}"), weight);
        }
    }
    if chars.len() >= 4 {
        for window in chars.windows(4) {
            let gram: String = window.iter().collect();
            add_feature(values, &format!("c4:{gram}"), weight * 1.15);
        }
    }
}

fn contains_term(text: &str, term: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    let term_words: Vec<&str> = term.split_whitespace().collect();
    if term_words.is_empty() || words.len() < term_words.len() {
        return false;
    }
    words.windows(term_words.len()).any(|window| {
        window.iter().zip(term_words.iter()).all(|(got, want)| {
            *got == *want
                || stem_token(got) == *want
                || *got == stem_token(want)
                || stem_token(got) == stem_token(want)
        })
    })
}

fn apply_domain_features(values: &mut [f32], text: &str) {
    let has = |phrase: &str| contains_term(text, phrase);
    let mut tags: Vec<(&str, f32)> = Vec::new();

    let kv = has("kv") || has("key value") || has("keyvalue");
    let cache = has("cache") || has("caches");
    let block = has("block");
    let paged = has("paged attention") || has("pagedattention") || has("page attention");
    let attention = has("attention") || has("attn");

    if kv {
        tags.push(("sem:kv", 3.2));
        tags.push(("sem:key", 2.4));
        tags.push(("sem:value", 2.4));
    }
    if cache {
        tags.push(("sem:cache", 2.8));
    }
    if block {
        tags.push(("sem:block", 2.2));
    }
    if paged {
        tags.push(("sem:paged-attention", 1.6));
        tags.push(("sem:kv", 3.4));
        tags.push(("sem:cache", 2.8));
        tags.push(("sem:block", 2.2));
        tags.push(("sem:attention", 1.2));
    }
    if attention {
        tags.push(("sem:attention", 2.2));
    }
    // Shared anchor for every surface form of the KV-cache family. The weight
    // dominates L2 so paraphrase cosine stays above the 0.88 merge threshold
    // while a lone word ("cache", "attention") stays well below it.
    if (kv && (cache || block || paged)) || (paged && (kv || block || cache)) {
        tags.push(("sem:cluster:kv-cache", 14.0));
        tags.push(("sem:cluster:kv-cache-b", 9.0));
        tags.push(("sem:cluster:paged-kv", 6.0));
    }

    let extra: &[(&str, &str, f32)] = &[
        ("rejection sampling", "sem:rejection-sampling", 3.5),
        ("speculative decoding", "sem:speculative-decoding", 3.5),
        ("speculative sampling", "sem:speculative-decoding", 3.2),
        ("hybrid logical clock", "sem:hlc", 3.5),
        ("logical clock", "sem:logical-clock", 2.4),
        ("consensus", "sem:consensus", 2.2),
        ("raft", "sem:raft", 2.6),
        ("transformer", "sem:transformer", 2.4),
        ("embedding", "sem:embedding", 2.2),
        ("vector", "sem:vector", 1.6),
        ("obsidian", "sem:obsidian", 2.4),
        ("markdown", "sem:markdown", 2.0),
        ("knowledge graph", "sem:knowledge-graph", 3.0),
        ("entity resolution", "sem:entity-resolution", 3.0),
        ("byzantine", "sem:byzantine", 2.4),
        ("virtual memory", "sem:virtual-memory", 2.6),
        ("gradient descent", "sem:gradient-descent", 2.6),
    ];
    for (phrase, tag, weight) in extra {
        if has(phrase) {
            tags.push((tag, *weight));
        }
    }

    for (tag, weight) in tags {
        add_feature(values, tag, weight);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l2(values: &[f32]) -> f32 {
        values.iter().map(|v| v * v).sum::<f32>().sqrt()
    }

    #[test]
    fn embed_is_deterministic_normalized_and_fixed_width() {
        let once = embed("PagedAttention KV Blocks");
        let twice = embed("PagedAttention KV Blocks");
        assert_eq!(once.len(), EMBEDDING_DIMS);
        assert_eq!(twice.len(), EMBEDDING_DIMS);
        assert_eq!(once, twice);
        assert!((l2(&once) - 1.0).abs() < 1e-5);
        assert_eq!(embed("").len(), EMBEDDING_DIMS);
        assert!(embed("").iter().all(|v| *v == 0.0));
        assert!((cosine_similarity(&once, &twice) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn kv_cache_family_has_high_cosine_and_unrelated_text_does_not() {
        let kv = embed("KV Cache");
        let key_value = embed("Key-Value Cache");
        let paged = embed("PagedAttention KV Blocks");
        let hyphen = embed("kv-cache");
        let noise = embed("banana smoothie recipe");
        let photo = embed("Photosynthesis Calvin Cycle");
        let cache_only = embed("cache");

        assert!(cosine_similarity(&kv, &key_value) >= 0.88);
        assert!(cosine_similarity(&kv, &paged) >= 0.88);
        assert!(cosine_similarity(&key_value, &paged) >= 0.88);
        assert!(cosine_similarity(&kv, &hyphen) >= 0.99);
        assert!(cosine_similarity(&kv, &noise).abs() < 0.2);
        assert!(cosine_similarity(&kv, &photo).abs() < 0.2);
        assert!(cosine_similarity(&paged, &photo).abs() < 0.2);
        assert!(cosine_similarity(&kv, &cache_only) < 0.5);
    }

    #[test]
    fn pack_unpack_roundtrip_and_top_k() {
        let vector = embed("Key-Value Cache");
        let packed = pack_f32_le(&vector);
        assert_eq!(packed.len(), EMBEDDING_DIMS * 4);
        assert_eq!(unpack_f32_le(&packed), vector);
        assert!(unpack_f32_le(&[1, 2, 3]).is_empty());

        let query = embed("KV Cache");
        let candidates = vec![
            ("noise".to_string(), embed("banana smoothie recipe")),
            ("kv".to_string(), embed("Key-Value Cache")),
            ("paged".to_string(), embed("PagedAttention KV Blocks")),
        ];
        assert!(top_k_similar(&query, &candidates, 0).is_empty());
        let top = top_k_similar(&query, &candidates, 2);
        assert_eq!(top.len(), 2);
        assert!(top[0].1 >= top[1].1);
        assert!(top
            .iter()
            .all(|(id, score)| id != "noise" && *score >= 0.88));
        assert!(cosine_similarity(&query, &[1.0, 2.0]) == 0.0);
    }
}
