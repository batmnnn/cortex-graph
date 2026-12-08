use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

use crate::db::Database;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderStatus {
    pub id: String,
    pub label: String,
    pub has_key: bool,
    pub key_preview: Option<String>,
    pub from_env: bool,
    pub model: String,
    pub default_model: String,
    pub suggested_models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiSettingsPublic {
    pub enabled: bool,
    pub provider: String,
    pub active_ready: bool,
    pub providers: Vec<ProviderStatus>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateAiSettingsRequest {
    pub enabled: Option<bool>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub api_key: Option<String>,
    #[serde(default)]
    pub clear_key: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiTestResponse {
    pub ok: bool,
    pub provider: String,
    pub model: String,
    pub latency_ms: u64,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct ActiveAiConfig {
    pub enabled: bool,
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
}

const PROVIDERS: &[(&str, &str, &str, &str, &str, &[&str])] = &[
    (
        "groq",
        "Groq",
        "https://api.groq.com/openai/v1",
        "GROQ_API_KEY",
        "openai/gpt-oss-120b",
        &[
            "openai/gpt-oss-120b",
            "openai/gpt-oss-20b",
            "qwen/qwen3.8-27b",
            "llama-3.3-70b-versatile",
        ],
    ),
    (
        "openrouter",
        "OpenRouter",
        "https://openrouter.ai/api/v1",
        "OPENROUTER_API_KEY",
        "openai/gpt-4o-mini",
        &[
            "openai/gpt-4o-mini",
            "anthropic/claude-3.5-haiku",
            "google/gemini-2.0-flash-001",
            "meta-llama/llama-3.3-70b-instruct",
        ],
    ),
    (
        "openai",
        "OpenAI",
        "https://api.openai.com/v1",
        "OPENAI_API_KEY",
        "gpt-4o-mini",
        &["gpt-4o-mini", "gpt-4.1-mini", "gpt-4o"],
    ),
];

pub fn normalize_provider(raw: &str) -> &'static str {
    match raw.trim().to_lowercase().as_str() {
        "groq" => "groq",
        "openrouter" => "openrouter",
        "openai" => "openai",
        _ => "groq",
    }
}

fn provider_meta(id: &str) -> (&'static str, &'static str, &'static str, &'static str, &'static str, &'static [&'static str]) {
    let norm = normalize_provider(id);
    PROVIDERS
        .iter()
        .copied()
        .find(|p| p.0 == norm)
        .unwrap_or(PROVIDERS[0])
}

fn mask_key(key: &str) -> String {
    let trimmed = key.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "••••••••".to_string();
    }
    let prefix: String = chars.iter().take(4).collect();
    let suffix: String = chars.iter().skip(chars.len() - 4).collect();
    format!("{}••••{}", prefix, suffix)
}

fn resolve_provider_key(db: &Database, provider_id: &str) -> (Option<String>, bool) {
    let db_key_name = format!("ai_key_{}", provider_id);
    if let Ok(Some(saved)) = db.get_setting(&db_key_name) {
        let trimmed = saved.trim().to_string();
        if !trimmed.is_empty() {
            return (Some(trimmed), false);
        }
    }
    let (_, _, _, env_var, _, _) = provider_meta(provider_id);
    if let Ok(env_val) = std::env::var(env_var) {
        let trimmed = env_val.trim().to_string();
        if !trimmed.is_empty() {
            return (Some(trimmed), true);
        }
    }
    (None, false)
}

fn resolve_provider_model(db: &Database, provider_id: &str) -> String {
    let db_model_name = format!("ai_model_{}", provider_id);
    if let Ok(Some(saved)) = db.get_setting(&db_model_name) {
        let trimmed = saved.trim().to_string();
        if !trimmed.is_empty() {
            return trimmed;
        }
    }
    let (_, _, _, _, default_model, _) = provider_meta(provider_id);
    default_model.to_string()
}

pub fn load_active_config(db: &Database) -> ActiveAiConfig {
    let provider = db
        .get_setting("ai_provider")
        .ok()
        .flatten()
        .map(|s| normalize_provider(&s).to_string())
        .unwrap_or_else(|| {
            // Pick whichever env var is configured if DB hasn't chosen yet
            for &(id, _, _, env_var, _, _) in PROVIDERS {
                if std::env::var(env_var)
                    .map(|v| !v.trim().is_empty())
                    .unwrap_or(false)
                {
                    return id.to_string();
                }
            }
            "groq".to_string()
        });

    let (api_key, from_env) = resolve_provider_key(db, &provider);
    let enabled = match db.get_setting("ai_enabled").ok().flatten().as_deref() {
        Some("1") | Some("true") => true,
        Some("0") | Some("false") => false,
        _ => from_env && api_key.is_some(),
    };

    let (_, _, base_url, _, _, _) = provider_meta(&provider);
    let model = resolve_provider_model(db, &provider);

    ActiveAiConfig {
        enabled,
        provider,
        base_url: base_url.to_string(),
        model,
        api_key,
    }
}

pub fn get_public_settings(db: &Database) -> AiSettingsPublic {
    let active = load_active_config(db);
    let providers = PROVIDERS
        .iter()
        .map(|&(id, label, _, _, default_model, suggested)| {
            let (key, from_env) = resolve_provider_key(db, id);
            let model = resolve_provider_model(db, id);
            ProviderStatus {
                id: id.to_string(),
                label: label.to_string(),
                has_key: key.is_some(),
                key_preview: key.as_deref().map(mask_key),
                from_env,
                model,
                default_model: default_model.to_string(),
                suggested_models: suggested.iter().map(|s| (*s).to_string()).collect(),
            }
        })
        .collect();

    AiSettingsPublic {
        enabled: active.enabled,
        provider: active.provider,
        active_ready: active.enabled && active.api_key.is_some(),
        providers,
    }
}

pub fn save_settings(db: &Database, req: &UpdateAiSettingsRequest) -> anyhow::Result<AiSettingsPublic> {
    let current = load_active_config(db);
    let target_provider = req
        .provider
        .as_deref()
        .map(normalize_provider)
        .unwrap_or_else(|| normalize_provider(&current.provider));

    if req.provider.is_some() {
        db.set_setting("ai_provider", target_provider)?;
    }

    if let Some(enabled) = req.enabled {
        db.set_setting("ai_enabled", if enabled { "1" } else { "0" })?;
    }

    if let Some(model) = req.model.as_deref() {
        let trimmed = model.trim();
        if !trimmed.is_empty() {
            db.set_setting(&format!("ai_model_{}", target_provider), trimmed)?;
        }
    }

    if req.clear_key {
        db.set_setting(&format!("ai_key_{}", target_provider), "")?;
    } else if let Some(key) = req.api_key.as_deref() {
        let trimmed = key.trim();
        if !trimmed.is_empty() {
            db.set_setting(&format!("ai_key_{}", target_provider), trimmed)?;
            // Auto-enable AI when user saves a key if they didn't explicitly toggle off
            if req.enabled.is_none() && db.get_setting("ai_enabled")?.is_none() {
                db.set_setting("ai_enabled", "1")?;
            }
        }
    }

    Ok(get_public_settings(db))
}

pub fn ai_configured(db: &Database) -> bool {
    let cfg = load_active_config(db);
    cfg.enabled && cfg.api_key.is_some()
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
    key_points: Vec<String>,
    #[serde(default)]
    related_concepts: Vec<String>,
    #[serde(default)]
    reading_links: Vec<AiReadingItem>,
}

fn extract_json_object(raw: &str) -> &str {
    let mut s = raw.trim();
    // Strip <think>...</think> blocks produced by reasoning models (e.g. Qwen3 / OSS reasoning)
    if let Some(end_think) = s.rfind("</think>") {
        s = s[end_think + "</think>".len()..].trim();
    }
    if let Some(rest) = s.strip_prefix("```json") {
        s = rest.trim().strip_suffix("```").unwrap_or(rest).trim();
    } else if let Some(rest) = s.strip_prefix("```") {
        s = rest.trim().strip_suffix("```").unwrap_or(rest).trim();
    }
    if let (Some(start), Some(end)) = (s.find('{'), s.rfind('}')) {
        if end > start {
            return &s[start..=end];
        }
    }
    s
}

#[derive(Deserialize)]
struct ModelsListResponse {
    #[serde(default)]
    data: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    id: String,
}

/// Fetches available chat models directly from the active provider's `/models` endpoint.
pub async fn list_live_models(config: &ActiveAiConfig) -> anyhow::Result<Vec<String>> {
    let api_key = config
        .api_key
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("Save an API key for {} first.", config.provider))?;
    let client = build_client()?;
    let url = format!("{}/models", config.base_url.trim_end_matches('/'));
    let resp = apply_provider_headers(client.get(&url), &config.provider, api_key)
        .send()
        .await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        let brief: String = text.chars().take(160).collect();
        anyhow::bail!("HTTP {}: {}", status.as_u16(), brief);
    }
    let parsed = resp.json::<ModelsListResponse>().await?;
    let mut ids: Vec<String> = parsed
        .data
        .into_iter()
        .map(|m| m.id)
        .filter(|id| {
            let low = id.to_lowercase();
            !low.contains("whisper")
                && !low.contains("tts")
                && !low.contains("orpheus")
                && !low.contains("embed")
                && !low.contains("guard")
                && !low.contains("safeguard")
                && !low.contains("moderation")
                && !low.contains("dall-e")
                && !low.contains("image")
        })
        .collect();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

fn build_client() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .build()?)
}

fn apply_provider_headers(
    req: reqwest::RequestBuilder,
    provider: &str,
    api_key: &str,
) -> reqwest::RequestBuilder {
    let req = req.bearer_auth(api_key);
    if provider == "openrouter" {
        req.header("HTTP-Referer", "http://127.0.0.1:14780")
            .header("X-Title", "Cortex Knowledge Graph")
    } else {
        req
    }
}

/// Tests the currently selected provider + key with a minimal completion request.
pub async fn test_connection(config: &ActiveAiConfig) -> AiTestResponse {
    let Some(api_key) = config.api_key.as_deref() else {
        return AiTestResponse {
            ok: false,
            provider: config.provider.clone(),
            model: config.model.clone(),
            latency_ms: 0,
            message: format!("No API key saved for {}.", config.provider),
        };
    };

    let started = Instant::now();
    let client = match build_client() {
        Ok(c) => c,
        Err(e) => {
            return AiTestResponse {
                ok: false,
                provider: config.provider.clone(),
                model: config.model.clone(),
                latency_ms: 0,
                message: e.to_string(),
            }
        }
    };

    let url = format!("{}/chat/completions", config.base_url.trim_end_matches('/'));
    let resp = apply_provider_headers(client.post(&url), &config.provider, api_key)
        .json(&serde_json::json!({
            "model": config.model,
            "max_tokens": 64,
            "temperature": 0,
            "messages": [
                { "role": "user", "content": "Reply with OK." }
            ]
        }))
        .send()
        .await;

    let latency_ms = started.elapsed().as_millis() as u64;
    match resp {
        Ok(r) if r.status().is_success() => AiTestResponse {
            ok: true,
            provider: config.provider.clone(),
            model: config.model.clone(),
            latency_ms,
            message: format!("Connected to {} ({}) in {}ms", config.provider, config.model, latency_ms),
        },
        Ok(r) => {
            let status = r.status();
            let body = r.text().await.unwrap_or_default();
            let brief: String = body.chars().take(180).collect();
            AiTestResponse {
                ok: false,
                provider: config.provider.clone(),
                model: config.model.clone(),
                latency_ms,
                message: format!("HTTP {}: {}", status.as_u16(), brief),
            }
        }
        Err(e) => AiTestResponse {
            ok: false,
            provider: config.provider.clone(),
            model: config.model.clone(),
            latency_ms,
            message: format!("Request failed: {}", e),
        },
    }
}

/// Calls the configured AI provider when AI is enabled and a key is set; otherwise returns a clean local study card.
pub async fn enrich_concept(
    config: &ActiveAiConfig,
    concept_name: &str,
    context_snippet: &str,
) -> anyhow::Result<EnrichmentResult> {
    if !config.enabled {
        return Ok(offline_fallback(
            concept_name,
            context_snippet,
            "AI enrichment is turned off in Settings.",
        ));
    }

    let Some(api_key) = config.api_key.as_deref() else {
        return Ok(offline_fallback(
            concept_name,
            context_snippet,
            &format!("Add a {} API key in Settings to generate live AI notes.", config.provider),
        ));
    };

    call_provider(config, api_key, concept_name, context_snippet).await
}

async fn call_provider(
    config: &ActiveAiConfig,
    api_key: &str,
    concept_name: &str,
    context_snippet: &str,
) -> anyhow::Result<EnrichmentResult> {
    let prompt = format!(
        "Write a crisp, high-signal technical study note for the concept \"{}\" in a personal Obsidian knowledge graph.\n\
         Context where the user saw it: \"{}\".\n\
         Respond ONLY with valid JSON matching this exact schema:\n\
         {{\n\
           \"summary\": \"2-3 clear sentences explaining what it is, how it works, and why it matters.\",\n\
           \"key_points\": [\"concise takeaway 1\", \"concise takeaway 2\", \"concise takeaway 3\"],\n\
           \"related_concepts\": [\"Related Concept 1\", \"Related Concept 2\"],\n\
           \"reading_links\": [\n\
             {{\"title\": \"Resource title\", \"url\": \"https://...\", \"note\": \"1-line why it helps\"}}\n\
           ]\n\
         }}\n\
         Provide 2-3 short, standard technical names for related_concepts and 2-3 reputable reading_links (official docs, arXiv, Wikipedia, or standard engineering guides).",
        concept_name, context_snippet
    );

    let client = build_client()?;
    let url = format!("{}/chat/completions", config.base_url.trim_end_matches('/'));

    let mut body = serde_json::json!({
        "model": config.model,
        "temperature": 0.2,
        "messages": [
            { "role": "system", "content": "You return concise, accurate JSON study notes for a technical knowledge graph. Output valid JSON only." },
            { "role": "user", "content": prompt }
        ]
    });

    // Request JSON object mode on Groq & OpenAI, with clean retry without response_format if a model rejects it
    let try_json_mode = config.provider == "groq" || config.provider == "openai";
    if try_json_mode {
        body["response_format"] = serde_json::json!({ "type": "json_object" });
    }

    let mut resp = apply_provider_headers(client.post(&url), &config.provider, api_key)
        .json(&body)
        .send()
        .await?;

    if !resp.status().is_success() && try_json_mode && resp.status().as_u16() == 400 {
        body.as_object_mut().map(|m| m.remove("response_format"));
        resp = apply_provider_headers(client.post(&url), &config.provider, api_key)
            .json(&body)
            .send()
            .await?;
    }

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        let brief: String = text.chars().take(220).collect();
        anyhow::bail!("{} returned HTTP {}: {}", config.provider, status.as_u16(), brief);
    }

    let parsed_resp = resp.json::<OpenAiResponse>().await?;
    let raw = parsed_resp
        .choices
        .first()
        .map(|c| c.message.content.as_str())
        .unwrap_or("{}");
    let cleaned = extract_json_object(raw);
    let parsed: AiJsonPayload = serde_json::from_str(cleaned)
        .map_err(|e| anyhow::anyhow!("{} returned non-JSON response: {}", config.provider, e))?;

    let mut full_summary = parsed.summary.trim().to_string();
    let points: Vec<String> = parsed
        .key_points
        .into_iter()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .take(3)
        .collect();
    if !points.is_empty() {
        full_summary.push_str("\n\n### Key Takeaways\n");
        for p in points {
            full_summary.push_str(&format!("- {}\n", p));
        }
    }

    let safe_links: Vec<AiReadingItem> = parsed
        .reading_links
        .into_iter()
        .filter(|l| l.url.starts_with("https://") || l.url.starts_with("http://"))
        .take(3)
        .collect();

    Ok(EnrichmentResult {
        summary: full_summary.trim().to_string(),
        related_concepts: parsed.related_concepts.into_iter().take(3).collect(),
        reading_links: if safe_links.is_empty() {
            default_links(concept_name)
        } else {
            safe_links
        },
        source: format!("{}:{}", config.provider, config.model),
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

fn offline_fallback(concept_name: &str, context_snippet: &str, hint: &str) -> EnrichmentResult {
    let summary = if context_snippet.trim().is_empty() {
        format!(
            "{} is a technical concept captured from your desktop workflow. {}",
            concept_name, hint
        )
    } else {
        format!(
            "{} appeared in your active window: \"{}\". {}",
            concept_name,
            truncate_words(context_snippet, 160),
            hint
        )
    };

    EnrichmentResult {
        summary,
        related_concepts: Vec::new(),
        reading_links: default_links(concept_name),
        source: "local-fallback".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_provider_keys_masked_and_toggle() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("ai.sqlite")).unwrap();

        let initial = get_public_settings(&db);
        assert_eq!(initial.providers.len(), 3);

        let updated = save_settings(
            &db,
            &UpdateAiSettingsRequest {
                enabled: Some(true),
                provider: Some("groq".to_string()),
                model: Some("llama-3.3-70b-versatile".to_string()),
                api_key: Some("gsk_test_1234567890abcd".to_string()),
                clear_key: false,
            },
        )
        .unwrap();

        assert!(updated.enabled);
        assert!(updated.active_ready);
        assert_eq!(updated.provider, "groq");
        let groq = updated.providers.iter().find(|p| p.id == "groq").unwrap();
        assert!(groq.has_key);
        assert_eq!(groq.key_preview.as_deref(), Some("gsk_••••abcd"));

        let disabled = save_settings(
            &db,
            &UpdateAiSettingsRequest {
                enabled: Some(false),
                provider: None,
                model: None,
                api_key: None,
                clear_key: false,
            },
        )
        .unwrap();
        assert!(!disabled.enabled);
        assert!(!disabled.active_ready);
    }
}
