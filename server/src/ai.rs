use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiReadingItem {
    pub title: String,
    pub url: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnrichmentResult {
    pub summary: String,
    pub related_concepts: Vec<String>,
    pub reading_links: Vec<AiReadingItem>,
    pub source: String,
}

pub fn ai_configured() -> bool {
    std::env::var("OPENAI_API_KEY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

#[derive(Deserialize)]
struct OpenAiResponse {
    choices: Vec<OpenAiChoice>,
}

#[derive(Deserialize)]
struct OpenAiChoice {
    message: OpenAiMessage,
}

#[derive(Deserialize)]
struct OpenAiMessage {
    content: String,
}

#[derive(Deserialize)]
struct AiJsonPayload {
    summary: String,
    #[serde(default)]
    related_concepts: Vec<String>,
    #[serde(default)]
    reading_links: Vec<AiReadingItem>,
}

/// Calls an OpenAI-compatible API when `OPENAI_API_KEY` is set; otherwise returns a clean offline study card.
pub async fn enrich_concept(concept_name: &str, context_snippet: &str) -> EnrichmentResult {
    if let Ok(api_key) = std::env::var("OPENAI_API_KEY") {
        let key = api_key.trim();
        if !key.is_empty() {
            if let Ok(live) = call_openai(key, concept_name, context_snippet).await {
                return live;
            }
        }
    }
    offline_fallback(concept_name, context_snippet)
}

async fn call_openai(
    api_key: &str,
    concept_name: &str,
    context_snippet: &str,
) -> anyhow::Result<EnrichmentResult> {
    let base_url = std::env::var("OPENAI_BASE_URL")
        .unwrap_or_else(|_| "https://api.openai.com/v1".to_string());
    let model = std::env::var("OPENAI_MODEL").unwrap_or_else(|_| "gpt-4o-mini".to_string());

    let prompt = format!(
        "Explain the technical concept \"{}\" clearly in 2-3 plain sentences for a personal knowledge base. \
         Context where the user saw it: \"{}\". \
         Respond ONLY as JSON with keys: \
         \"summary\" (string), \"related_concepts\" (array of 2 short concept names), \
         and \"reading_links\" (array of 3 objects with \"title\", \"url\", \"note\" pointing to reputable docs/papers/guides).",
        concept_name, context_snippet
    );

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()?;

    let res = client
        .post(format!("{}/chat/completions", base_url.trim_end_matches('/')))
        .bearer_auth(api_key)
        .json(&serde_json::json!({
            "model": model,
            "temperature": 0.2,
            "response_format": { "type": "json_object" },
            "messages": [
                { "role": "system", "content": "You return concise, accurate JSON study notes for a knowledge graph." },
                { "role": "user", "content": prompt }
            ]
        }))
        .send()
        .await?
        .error_for_status()?
        .json::<OpenAiResponse>()
        .await?;

    let raw = res
        .choices
        .first()
        .map(|c| c.message.content.as_str())
        .unwrap_or("{}");
    let parsed: AiJsonPayload = serde_json::from_str(raw)?;

    let safe_links: Vec<AiReadingItem> = parsed
        .reading_links
        .into_iter()
        .filter(|l| l.url.starts_with("https://") || l.url.starts_with("http://"))
        .take(3)
        .collect();

    Ok(EnrichmentResult {
        summary: parsed.summary,
        related_concepts: parsed.related_concepts.into_iter().take(2).collect(),
        reading_links: if safe_links.is_empty() {
            default_links(concept_name)
        } else {
            safe_links
        },
        source: format!("openai:{}", model),
    })
}

fn default_links(concept_name: &str) -> Vec<AiReadingItem> {
    let encoded: String = concept_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '+' })
        .collect();
    vec![
        AiReadingItem {
            title: format!("{} — Wikipedia Overview", concept_name),
            url: format!("https://en.wikipedia.org/w/index.php?search={}", encoded),
            note: "Quick conceptual definition and background.".to_string(),
        },
        AiReadingItem {
            title: format!("{} — arXiv Papers", concept_name),
            url: format!("https://arxiv.org/search/?query={}&searchtype=all", encoded),
            note: "Primary research papers and formal derivations.".to_string(),
        },
        AiReadingItem {
            title: format!("{} — GitHub Implementations", concept_name),
            url: format!("https://github.com/search?q={}&type=repositories", encoded),
            note: "Open-source code examples to inspect hands-on.".to_string(),
        },
    ]
}

fn truncate_words(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let slice: String = trimmed.chars().take(max_chars).collect();
    match slice.rfind(' ') {
        Some(idx) if idx > max_chars / 2 => format!("{}…", &slice[..idx]),
        _ => format!("{}…", slice),
    }
}

fn offline_fallback(concept_name: &str, context_snippet: &str) -> EnrichmentResult {
    let summary = if context_snippet.trim().is_empty() {
        format!(
            "{} is a technical concept captured from your desktop workflow. Set OPENAI_API_KEY to generate live AI summaries automatically.",
            concept_name
        )
    } else {
        format!(
            "{} appeared in your active window: \"{}\". Set OPENAI_API_KEY to replace this local summary with live AI synthesis.",
            concept_name,
            truncate_words(context_snippet, 160)
        )
    };

    EnrichmentResult {
        summary,
        related_concepts: Vec::new(),
        reading_links: default_links(concept_name),
        source: "local-fallback".to_string(),
    }
}
