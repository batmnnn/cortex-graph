use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Common English stopwords and high-frequency filler words we never want in the graph.
const STOPWORDS: &[&str] = &[
    "a", "about", "above", "across", "after", "again", "against", "all", "almost", "alone",
    "along", "already", "also", "although", "always", "am", "among", "an", "and", "another",
    "any", "anyone", "anything", "are", "around", "as", "at", "back", "be", "became", "because",
    "become", "becomes", "been", "before", "being", "below", "between", "both", "but", "by",
    "can", "cannot", "could", "did", "do", "does", "doing", "done", "down", "during", "each",
    "either", "else", "enough", "even", "ever", "every", "few", "first", "for", "from", "further",
    "get", "gets", "getting", "give", "given", "go", "goes", "going", "good", "got", "great",
    "had", "has", "have", "having", "he", "her", "here", "hers", "herself", "him", "himself",
    "his", "how", "however", "i", "if", "in", "into", "is", "it", "its", "itself", "just", "keep",
    "know", "last", "least", "less", "let", "like", "likely", "long", "look", "made", "make",
    "makes", "many", "may", "me", "might", "more", "most", "mostly", "much", "must", "my",
    "myself", "need", "never", "new", "next", "no", "none", "nor", "not", "nothing", "now", "of",
    "off", "often", "oh", "ok", "on", "once", "one", "only", "onto", "or", "other", "others",
    "our", "ours", "out", "over", "own", "part", "per", "perhaps", "put", "quite", "rather",
    "really", "right", "said", "same", "say", "see", "seem", "seems", "seen", "several", "shall",
    "she", "should", "show", "since", "so", "some", "someone", "something", "still", "such",
    "take", "taken", "than", "that", "the", "their", "theirs", "them", "themselves", "then",
    "there", "these", "they", "thing", "things", "think", "this", "those", "though", "through",
    "thus", "time", "to", "today", "together", "too", "toward", "towards", "try", "two", "under",
    "until", "up", "upon", "us", "use", "used", "using", "usually", "very", "want", "was", "way",
    "we", "well", "were", "what", "when", "where", "whether", "which", "while", "who", "whom",
    "whose", "why", "will", "with", "within", "without", "work", "working", "would", "year",
    "years", "yes", "yet", "you", "your", "yours", "yourself",
    // Everyday UI & web boilerplate words
    "click", "page", "file", "edit", "view", "help", "window", "open", "close", "save", "copy",
    "paste", "search", "menu", "settings", "tab", "tabs", "home", "button", "link", "links",
    "read", "write", "text", "note", "notes", "code", "data", "system", "model", "using",
    "example", "section", "paper", "article", "chapter", "figure", "table", "results", "method",
    "approach", "problem", "solution", "based", "simple", "different", "important", "large",
    "small", "high", "low", "fast", "slow", "better", "best", "first", "second", "third",
    "http", "https", "www", "com", "org", "html", "json", "true", "false", "null", "none",
    // Common verbs and general modifiers that shouldn't glue into concept phrases
    "uses", "avoid", "avoids", "reduce", "reduces", "improve", "improves", "check", "checks",
    "preserve", "preserves", "track", "tracks", "split", "splits", "divide", "divides", "writes",
    "writing", "reading", "create", "creates", "keeps", "store", "stores", "runs", "running",
    "call", "calls", "send", "sends", "shows", "build", "builds", "helps", "allow", "allows",
    "enable", "enables", "provide", "provides", "require", "requires", "contain", "contains",
    "include", "includes", "support", "supports", "mean", "means", "instead", "full", "faster",
    "better", "each", "before", "after", "during", "through", "without", "within", "multiple",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedTerm {
    pub name: String,
    pub slug: String,
    pub rarity_score: f64,
    pub occurrences: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterReport {
    pub total_tokens: usize,
    pub stopwords_removed: usize,
    pub terms: Vec<ExtractedTerm>,
}

pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

fn is_stopword(word: &str, stops: &HashSet<&str>) -> bool {
    stops.contains(word) || word.len() < 3 || word.chars().all(|c| c.is_ascii_digit())
}

fn is_technical_token(raw: &str) -> bool {
    let has_internal_upper = raw
        .chars()
        .skip(1)
        .any(|c| c.is_ascii_uppercase())
        && raw.chars().any(|c| c.is_ascii_lowercase());
    let is_acronym = raw.len() >= 2
        && raw.len() <= 6
        && raw.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && raw.chars().any(|c| c.is_ascii_alphabetic());
    let has_hyphen = raw.contains('-') && raw.len() >= 5;
    has_internal_upper || is_acronym || has_hyphen
}

fn clean_token(raw: &str) -> String {
    raw.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .to_string()
}

fn title_case(phrase: &str) -> String {
    phrase
        .split_whitespace()
        .map(|w| {
            // Preserve intentional CamelCase or acronyms like "PagedAttention" or "KV"
            if w.chars().any(|c| c.is_ascii_uppercase()) && is_technical_token(w) {
                return w.to_string();
            }
            w.split('-')
                .map(|part| {
                    let mut chars = part.chars();
                    match chars.next() {
                        None => String::new(),
                        Some(first) => {
                            first.to_uppercase().collect::<String>()
                                + &chars.as_str().to_lowercase()
                        }
                    }
                })
                .collect::<Vec<_>>()
                .join("-")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Extracts high-value, low-frequency terms and 2-word technical phrases from raw window text.
pub fn extract_rare_terms(text: &str, max_terms: usize) -> FilterReport {
    let stops: HashSet<&str> = STOPWORDS.iter().copied().collect();

    let raw_tokens: Vec<String> = text
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ':' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '/' | '\\' | '|'))
        .map(clean_token)
        .filter(|t| !t.is_empty())
        .collect();

    let total_tokens = raw_tokens.len();
    let mut stopwords_removed = 0usize;

    // Count normalized unigrams and technical bigrams
    let mut counts: HashMap<String, (String, usize, bool)> = HashMap::new();
    let mut filtered_stream: Vec<(String, String, bool)> = Vec::new();

    for raw in &raw_tokens {
        // Split trailing sentence punctuation if any remained
        let trimmed = raw.trim_end_matches('.');
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        let tech = is_technical_token(trimmed);
        if !tech && is_stopword(&lower, &stops) {
            stopwords_removed += 1;
            // Insert a boundary marker so bigrams do not span across stopwords
            filtered_stream.push((String::new(), String::new(), false));
            continue;
        }
        filtered_stream.push((lower.clone(), trimmed.to_string(), tech));

        // Longer or technical single words are strong candidates
        if tech || lower.len() >= 7 {
            let entry = counts
                .entry(lower.clone())
                .or_insert_with(|| (title_case(trimmed), 0, tech));
            entry.1 += 1;
        }
    }

    // Build 2-word domain phrases (e.g., "rejection sampling", "kv cache", "vector clock")
    for pair in filtered_stream.windows(2) {
        let (a_low, a_raw, a_tech) = &pair[0];
        let (b_low, b_raw, b_tech) = &pair[1];
        if a_low.is_empty() || b_low.is_empty() || a_low == b_low {
            continue;
        }
        let key = format!("{} {}", a_low, b_low);
        let display = title_case(&format!("{} {}", a_raw, b_raw));
        let tech = *a_tech || *b_tech;
        let entry = counts.entry(key).or_insert_with(|| (display, 0, tech));
        entry.1 += 1;
    }

    // Score each candidate transparently in [0.0, 1.0]
    let mut scored: Vec<ExtractedTerm> = counts
        .into_iter()
        .filter_map(|(key, (display, occ, tech))| {
            let is_bigram = key.contains(' ');
            let len_score = ((key.len() as f64 - 4.0) / 14.0).clamp(0.0, 0.30);
            let phrase_bonus = if is_bigram { 0.24 } else { 0.0 };
            let tech_bonus = if tech { 0.22 } else { 0.0 };
            let freq_bonus = ((occ as f64).ln_1p() * 0.14).clamp(0.0, 0.20);
            let base = 0.30;
            let rarity = (base + len_score + phrase_bonus + tech_bonus + freq_bonus).min(0.99);

            // Keep only high-value terms above threshold
            if rarity < 0.62 {
                return None;
            }
            let slug = slugify(&display);
            if slug.is_empty() {
                return None;
            }
            Some(ExtractedTerm {
                name: display,
                slug,
                rarity_score: (rarity * 100.0).round() / 100.0,
                occurrences: occ,
            })
        })
        .collect();

    scored.sort_by(|a, b| {
        b.rarity_score
            .partial_cmp(&a.rarity_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.occurrences.cmp(&a.occurrences))
            .then_with(|| a.name.cmp(&b.name))
    });

    // Drop single words that are already contained inside a higher-ranked 2-word phrase
    let mut deduped: Vec<ExtractedTerm> = Vec::new();
    for term in scored {
        let lower = term.name.to_lowercase();
        let redundant = !lower.contains(' ')
            && deduped
                .iter()
                .any(|kept| kept.name.to_lowercase().contains(&lower));
        if !redundant {
            deduped.push(term);
        }
        if deduped.len() >= max_terms {
            break;
        }
    }

    FilterReport {
        total_tokens,
        stopwords_removed,
        terms: deduped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_stopwords_and_keeps_rare_technical_terms() {
        let sample = "This is a quick note. I am reading about PagedAttention and Speculative Decoding. \
                      The KV-cache uses Modified Rejection Sampling to verify draft tokens.";
        let report = extract_rare_terms(sample, 8);
        assert!(report.stopwords_removed >= 8);
        let names: Vec<String> = report.terms.iter().map(|t| t.name.to_lowercase()).collect();
        assert!(names.iter().any(|n| n.contains("pagedattention")));
        assert!(names.iter().any(|n| n.contains("speculative decoding")));
        assert!(!names.iter().any(|n| n == "is" || n == "am" || n == "the"));
    }
}
