//! Two-zone sacred human Markdown engine (PRD §6.2–§6.3).
//!
//! A Cortex note is three regions:
//!
//! 1. YAML frontmatter. On update, only `cortex_*` keys are rewritten. Every
//!    other key is preserved. Malformed YAML is left byte-for-byte alone.
//! 2. Zone 1, the human zone: every byte outside frontmatter and outside the
//!    managed fence. Its BLAKE3 is recorded and must match after a rewrite.
//! 3. Zone 2, strictly between `<!-- cortex:managed:start v1 -->` and
//!    `<!-- cortex:managed:end -->`. This is the only region the writer replaces.
//!
//! `render_or_update_note` re-parses its own output and returns
//! [`CortexError::VaultSafetyViolation`] instead of a string when Zone 1's
//! hash would change. Fenced code is not a managed fence and is not a wikilink
//! source, so a comment inside a Dataview or LaTeX block cannot swallow prose.

use crate::error::{CortexError, CortexResult};
use crate::types::{
    EdgeRecord, GraphNeighborhood, NodeRecord, ObservationRecord, ReadingItemRecord, ReadingRung,
    RelationType,
};
use chrono::{TimeZone, Utc};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_yaml::Value;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Prefix shared by every managed-zone open comment, including future versions.
pub const MANAGED_START_PREFIX: &str = "<!-- cortex:managed:start";
/// Open comment written by this version of the engine.
pub const MANAGED_START: &str = "<!-- cortex:managed:start v1 -->";
/// Close comment. Zone 2 is strictly between the two comments.
pub const MANAGED_END: &str = "<!-- cortex:managed:end -->";

const REWRITTEN_ORDER: &[&str] = &[
    "cortex_id",
    "cortex_pig_score",
    "cortex_mastery",
    "cortex_half_life_days",
    "cortex_first_seen",
    "cortex_last_seen",
    "cortex_edges",
];

static WIKILINK_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\[\[([^\[\]\r\n]{0,500})\]\]").expect("wikilink regex"));

static EDGE_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?P<rel>[A-Za-z_][A-Za-z0-9_]*)::\[\[(?P<target>[^\[\]\r\n]{1,500})\]\]")
        .expect("typed-edge regex")
});

/// Parsed Obsidian note. `zone1_human` is exactly the bytes outside frontmatter
/// and outside a closed managed fence; `zone1_hash` is their BLAKE3 hex digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedNote {
    pub frontmatter_raw: Option<String>,
    pub cortex_id: Option<String>,
    pub aliases: Vec<String>,
    pub tags: Vec<String>,
    pub wikilinks: Vec<String>,
    /// `(relation, target)` pairs from `cortex_edges` (`relation::[[Target]]`).
    pub typed_edges: Vec<(String, String)>,
    pub zone1_human: String,
    pub zone2_managed: Option<String>,
    pub zone1_hash: String,
    pub has_managed_markers: bool,
}

struct NoteParts {
    note: ParsedNote,
    body_start: usize,
    preserve_prefix: bool,
    zone1_pre: String,
    zone1_post: String,
    unclosed_managed: bool,
}

enum FmClass {
    Absent,
    Empty,
    Mapping,
    Preserve,
}

enum MarkerScan {
    Absent,
    Unclosed,
    Closed {
        start: usize,
        zone2_start: usize,
        zone2_end: usize,
        after: usize,
    },
}

struct EdgeView {
    relation: String,
    outgoing: bool,
    arrow: &'static str,
    other_name: String,
    why: String,
}

/// Parse Obsidian Markdown. Malformed or missing YAML never panics; the body
/// is still split into Zone 1 / Zone 2 and wikilinks outside fenced code are
/// collected. `[[Target|Alias]]` and `[[Target#Heading]]` yield `Target`.
pub fn parse_obsidian_markdown(content: &str) -> ParsedNote {
    analyze(content).note
}

/// Render the PRD §6.2 managed block, including the start and end markers.
pub fn render_managed_zone(neighborhood: &GraphNeighborhood) -> String {
    let mut out = String::new();
    out.push_str(MANAGED_START);
    out.push('\n');
    out.push_str("---\n");
    out.push_str(&render_anchor(neighborhood.center.summary_short.as_deref()));
    out.push('\n');
    out.push_str("### Bridge to Your Vault\n");
    out.push_str(&render_bridges(neighborhood));
    out.push('\n');
    out.push_str("### Typed Graph Neighborhood\n");
    out.push_str(&render_neighborhood(neighborhood));
    out.push('\n');
    out.push_str("### Verified Reading Ladder\n");
    out.push_str(&render_ladder(neighborhood));
    out.push('\n');
    out.push_str("### Episodic Provenance\n");
    out.push_str(&render_provenance(neighborhood));
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(MANAGED_END);
    out.push('\n');
    out
}

/// Create or surgically update a note.
///
/// Returns `(full_markdown, zone1_hash, zone2_hash)`.
///
/// - `existing_content == None` writes a fresh note: YAML, `# Display Name`,
///   a blank line, and Zone 2.
/// - `Some` merges `cortex_*` keys into existing YAML (human keys stay),
///   keeps Zone 1 byte-for-byte, and splices Zone 2 between the managed
///   markers. When the file has never had markers, Zone 2 is appended.
/// - An unclosed managed start is refused. A Zone 1 BLAKE3 mismatch is
///   refused with [`CortexError::VaultSafetyViolation`].
pub fn render_or_update_note(
    existing_content: Option<&str>,
    neighborhood: &GraphNeighborhood,
) -> CortexResult<(String, String, String)> {
    match existing_content {
        None => render_fresh(neighborhood),
        Some(existing) => render_update(existing, neighborhood),
    }
}

/// Write `content` via a same-directory temp file, `fsync`, and `rename`.
///
/// The temp name is `.cortex-tmp-<ulid>` so Obsidian never observes a partial
/// note (PRD §6.3). Parent directories are created. A failed write removes the
/// temp file.
pub fn atomic_write_file(path: &Path, content: &str) -> CortexResult<()> {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    std::fs::create_dir_all(&parent)?;
    let tmp_path = parent.join(format!(".cortex-tmp-{}", ulid::Ulid::new()));
    let outcome = write_tmp_and_rename(&tmp_path, path, &parent, content);
    if outcome.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    outcome
}

fn write_tmp_and_rename(
    tmp_path: &Path,
    dest: &Path,
    parent: &Path,
    content: &str,
) -> CortexResult<()> {
    {
        let mut file = std::fs::File::create(tmp_path)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
    }
    std::fs::rename(tmp_path, dest)?;
    if let Ok(dir) = std::fs::File::open(parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}

fn render_fresh(neighborhood: &GraphNeighborhood) -> CortexResult<(String, String, String)> {
    let zone1 = fresh_zone1(&neighborhood.center.display_name);
    let rendered = format!(
        "{}{zone1}{}",
        render_frontmatter_block(&fresh_yaml(neighborhood)),
        render_managed_zone(neighborhood)
    );
    let after = analyze(&rendered);
    if after.note.zone1_human != zone1 || after.note.zone1_hash != blake3_hex(&zone1) {
        let msg = format!(
            "fresh note Zone 1 was not preserved (expected {} bytes, parsed {} bytes)",
            zone1.len(),
            after.note.zone1_human.len()
        );
        tracing::warn!("{msg}");
        return Err(CortexError::VaultSafetyViolation(msg));
    }
    Ok((
        rendered,
        after.note.zone1_hash,
        blake3_hex(after.note.zone2_managed.as_deref().unwrap_or("")),
    ))
}

fn render_update(
    original: &str,
    neighborhood: &GraphNeighborhood,
) -> CortexResult<(String, String, String)> {
    let before = analyze(original);
    if before.unclosed_managed {
        let msg = "unclosed managed zone; refusing to rewrite so human prose cannot be swallowed"
            .to_string();
        tracing::warn!("{msg}");
        return Err(CortexError::VaultSafetyViolation(msg));
    }
    let frontmatter = if before.preserve_prefix {
        None
    } else {
        Some(render_frontmatter_block(&yaml_for_update(
            before.note.frontmatter_raw.as_deref(),
            neighborhood,
        )))
    };
    let managed = render_managed_zone(neighborhood);
    let rendered = assemble(original, &before, frontmatter.as_deref(), &managed);
    let after = analyze(&rendered);
    if before.note.zone1_human != after.note.zone1_human
        || before.note.zone1_hash != after.note.zone1_hash
    {
        let msg = format!(
            "Zone 1 changed under managed rewrite (before {} / after {}, {} bytes -> {} bytes)",
            before.note.zone1_hash,
            after.note.zone1_hash,
            before.note.zone1_human.len(),
            after.note.zone1_human.len()
        );
        tracing::warn!("{msg}");
        return Err(CortexError::VaultSafetyViolation(msg));
    }
    Ok((
        rendered,
        after.note.zone1_hash,
        blake3_hex(after.note.zone2_managed.as_deref().unwrap_or("")),
    ))
}

fn assemble(original: &str, parts: &NoteParts, frontmatter: Option<&str>, managed: &str) -> String {
    let mut out = String::with_capacity(original.len() + managed.len() + 256);
    if let Some(frontmatter) = frontmatter {
        if parts.body_start > 0 && original.starts_with('\u{feff}') {
            out.push('\u{feff}');
        }
        out.push_str(frontmatter);
    } else if let Some(prefix) = safe_slice(original, 0, parts.body_start) {
        out.push_str(prefix);
    }
    out.push_str(&parts.zone1_pre);
    out.push_str(managed);
    out.push_str(&parts.zone1_post);
    out
}

fn analyze(content: &str) -> NoteParts {
    let (raw, body_start) = split_frontmatter(content);
    let (class, cortex_id, aliases, tags, typed_edges) = fields_from_frontmatter(raw.as_deref());
    let preserve_prefix = matches!(class, FmClass::Preserve);
    let body = content.get(body_start..).unwrap_or("");
    let fences = fences_covering_body(content, body_start);
    let (zone1_pre, zone1_post, zone2, has_markers, unclosed) = match scan_markers(body, &fences) {
        MarkerScan::Closed {
            start,
            zone2_start,
            zone2_end,
            after,
        } => match (
            safe_slice(body, 0, start),
            safe_slice(body, after, body.len()),
            safe_slice(body, zone2_start, zone2_end),
        ) {
            (Some(pre), Some(post), Some(zone2)) => (
                pre.to_string(),
                post.to_string(),
                Some(zone2.to_string()),
                true,
                false,
            ),
            _ => (body.to_string(), String::new(), None, false, true),
        },
        MarkerScan::Unclosed => (body.to_string(), String::new(), None, false, true),
        MarkerScan::Absent => (body.to_string(), String::new(), None, false, false),
    };
    let zone1_human = format!("{zone1_pre}{zone1_post}");
    let zone1_hash = blake3_hex(&zone1_human);
    NoteParts {
        note: ParsedNote {
            frontmatter_raw: raw,
            cortex_id,
            aliases,
            tags,
            wikilinks: extract_wikilinks(content),
            typed_edges,
            zone1_human,
            zone2_managed: zone2,
            zone1_hash,
            has_managed_markers: has_markers,
        },
        body_start,
        preserve_prefix,
        zone1_pre,
        zone1_post,
        unclosed_managed: unclosed,
    }
}

fn split_frontmatter(content: &str) -> (Option<String>, usize) {
    let bom_len = if content.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };
    let Some(rest) = content.get(bom_len..) else {
        return (None, 0);
    };
    let after_open = if rest.starts_with("---\r\n") {
        bom_len + 5
    } else if rest.starts_with("---\n") {
        bom_len + 4
    } else {
        return (None, 0);
    };
    let Some(tail) = content.get(after_open..) else {
        return (None, 0);
    };
    let mut rel = 0usize;
    for line in tail.split_inclusive('\n') {
        let line_body = line.trim_end_matches(['\n', '\r']);
        if line_body == "---" {
            let interior_end = after_open + rel;
            let body_start = interior_end + line.len();
            let interior = safe_slice(content, after_open, interior_end)
                .unwrap_or("")
                .to_string();
            return (Some(interior), body_start);
        }
        rel += line.len();
    }
    (None, 0)
}

fn fields_from_frontmatter(
    raw: Option<&str>,
) -> (
    FmClass,
    Option<String>,
    Vec<String>,
    Vec<String>,
    Vec<(String, String)>,
) {
    let Some(raw) = raw else {
        return (FmClass::Absent, None, Vec::new(), Vec::new(), Vec::new());
    };
    if raw.trim().is_empty() {
        return (FmClass::Empty, None, Vec::new(), Vec::new(), Vec::new());
    }
    match serde_yaml::from_str::<Value>(raw) {
        Ok(Value::Mapping(map)) => {
            let (id, aliases, tags, edges) = extract_structured(&map);
            (FmClass::Mapping, id, aliases, tags, edges)
        }
        Ok(Value::Null) => {
            if raw.lines().any(|line| line.trim_start().starts_with('#')) {
                let (id, aliases, tags, edges) = loose_extract(raw);
                (FmClass::Preserve, id, aliases, tags, edges)
            } else {
                (FmClass::Empty, None, Vec::new(), Vec::new(), Vec::new())
            }
        }
        _ => {
            let (id, aliases, tags, edges) = loose_extract(raw);
            (FmClass::Preserve, id, aliases, tags, edges)
        }
    }
}

fn extract_structured(
    map: &serde_yaml::Mapping,
) -> (
    Option<String>,
    Vec<String>,
    Vec<String>,
    Vec<(String, String)>,
) {
    let cortex_id = map_get(map, "cortex_id").and_then(yaml_scalar_string);
    let aliases = dedup_strings(
        map_get(map, "aliases")
            .map(yaml_string_list)
            .unwrap_or_default(),
    );
    let tags = dedup_strings(
        map_get(map, "tags")
            .map(yaml_string_list)
            .unwrap_or_default(),
    );
    let edges = map_get(map, "cortex_edges")
        .map(|value| {
            yaml_string_list(value)
                .into_iter()
                .filter_map(|token| parse_edge_token(&token))
                .collect()
        })
        .unwrap_or_default();
    (cortex_id, aliases, tags, edges)
}

fn loose_extract(
    raw: &str,
) -> (
    Option<String>,
    Vec<String>,
    Vec<String>,
    Vec<(String, String)>,
) {
    let cortex_id = loose_key(raw, "cortex_id");
    let aliases = dedup_strings(loose_list(raw, "aliases"));
    let tags = dedup_strings(loose_list(raw, "tags"));
    let mut edges = Vec::new();
    let mut seen = HashSet::new();
    for caps in EDGE_RE.captures_iter(raw) {
        let Some(rel) = caps.name("rel").map(|m| m.as_str().to_string()) else {
            continue;
        };
        let Some(target) = caps.name("target").and_then(|m| clean_wikilink(m.as_str())) else {
            continue;
        };
        if seen.insert((rel.clone(), target.clone())) {
            edges.push((rel, target));
        }
    }
    (cortex_id, aliases, tags, edges)
}

fn loose_key(raw: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}:");
    for line in raw.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix(&prefix) else {
            continue;
        };
        let value = rest.trim().trim_matches('"').trim_matches('\'').trim();
        if value.is_empty() || value.starts_with('[') || value.starts_with('{') {
            return None;
        }
        return Some(value.to_string());
    }
    None
}

fn loose_list(raw: &str, key: &str) -> Vec<String> {
    let prefix = format!("{key}:");
    let mut out = Vec::new();
    let mut capturing = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(&prefix) {
            let rest = rest.trim();
            if let Some(inner) = rest.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                for part in inner.split(',') {
                    push_loose_item(&mut out, part);
                }
                return out;
            }
            if rest.is_empty() {
                capturing = true;
                continue;
            }
            push_loose_item(&mut out, rest);
            return out;
        }
        if capturing {
            if let Some(item) = trimmed.strip_prefix("- ") {
                push_loose_item(&mut out, item);
            } else if !trimmed.is_empty() && !trimmed.starts_with('#') {
                break;
            }
        }
    }
    out
}

fn push_loose_item(out: &mut Vec<String>, item: &str) {
    let cleaned = item.trim().trim_matches('"').trim_matches('\'').trim();
    if !cleaned.is_empty() {
        out.push(cleaned.to_string());
    }
}

fn extract_wikilinks(content: &str) -> Vec<String> {
    let fences = fence_ranges(content);
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for caps in WIKILINK_RE.captures_iter(content) {
        let Some(whole) = caps.get(0) else {
            continue;
        };
        if in_ranges(whole.start(), &fences) {
            continue;
        }
        let Some(inner) = caps.get(1) else {
            continue;
        };
        let Some(target) = clean_wikilink(inner.as_str()) else {
            continue;
        };
        if seen.insert(target.clone()) {
            out.push(target);
        }
    }
    out
}

fn clean_wikilink(inner: &str) -> Option<String> {
    let inner = inner.trim();
    if inner.is_empty() {
        return None;
    }
    let target = inner.split_once('|').map(|(head, _)| head).unwrap_or(inner);
    let target = target
        .split_once('#')
        .map(|(head, _)| head)
        .unwrap_or(target);
    let target = target.trim();
    if target.is_empty() {
        None
    } else {
        Some(target.to_string())
    }
}

fn parse_edge_token(token: &str) -> Option<(String, String)> {
    let token = token.trim().trim_matches('"').trim_matches('\'').trim();
    let (rel, rest) = token.split_once("::")?;
    let rel = rel.trim();
    if rel.is_empty()
        || !rel
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        return None;
    }
    let open = rest.find("[[")? + 2;
    let close = rest.get(open..)?.find("]]")?;
    let target = clean_wikilink(rest.get(open..open + close)?)?;
    Some((rel.to_string(), target))
}

fn fence_ranges(content: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut offset = 0usize;
    let mut in_fence = false;
    let mut fence_char = b'`';
    let mut fence_len = 0usize;
    let mut fence_start = 0usize;

    for line in content.split_inclusive('\n') {
        let line_start = offset;
        let line_end = offset + line.len();
        offset = line_end;
        let line_body = line.trim_end_matches(['\n', '\r']);
        let Some((ch, count, rest_empty)) = fence_marker(line_body) else {
            continue;
        };
        if !in_fence {
            in_fence = true;
            fence_char = ch;
            fence_len = count;
            fence_start = line_start;
        } else if ch == fence_char && count >= fence_len && rest_empty {
            in_fence = false;
            ranges.push((fence_start, line_end));
        }
    }
    if in_fence {
        ranges.push((fence_start, content.len()));
    }
    ranges
}

fn fence_marker(line_body: &str) -> Option<(u8, usize, bool)> {
    let spaces = line_body.bytes().take_while(|byte| *byte == b' ').count();
    if spaces > 3 {
        return None;
    }
    let probe = line_body.get(spaces..)?;
    let bytes = probe.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let ch = bytes[0];
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let mut count = 0usize;
    while count < bytes.len() && bytes[count] == ch {
        count += 1;
    }
    if count < 3 {
        return None;
    }
    let rest_empty = probe.get(count..).unwrap_or("").trim().is_empty();
    Some((ch, count, rest_empty))
}

fn fences_covering_body(content: &str, body_start: usize) -> Vec<(usize, usize)> {
    fence_ranges(content)
        .into_iter()
        .filter_map(|(start, end)| {
            if end <= body_start {
                None
            } else {
                let rel_start = start.saturating_sub(body_start);
                let rel_end = end.saturating_sub(body_start);
                (rel_start < rel_end).then_some((rel_start, rel_end))
            }
        })
        .collect()
}

fn in_ranges(index: usize, ranges: &[(usize, usize)]) -> bool {
    ranges
        .iter()
        .any(|&(start, end)| index >= start && index < end)
}

fn scan_markers(body: &str, fences: &[(usize, usize)]) -> MarkerScan {
    let mut search = 0usize;
    while search < body.len() {
        let Some(rel) = body
            .get(search..)
            .and_then(|tail| tail.find(MANAGED_START_PREFIX))
        else {
            return MarkerScan::Absent;
        };
        let start = search + rel;
        if in_ranges(start, fences) {
            search = start.saturating_add(MANAGED_START_PREFIX.len());
            continue;
        }
        let after_prefix = start.saturating_add(MANAGED_START_PREFIX.len());
        let Some(comment_end) = find_comment_close(body, after_prefix, 64) else {
            search = after_prefix;
            continue;
        };
        let zone2_start = consume_one_newline(body, comment_end);
        return match find_end_marker(body, zone2_start, fences) {
            Some((zone2_end, after)) => MarkerScan::Closed {
                start,
                zone2_start,
                zone2_end,
                after,
            },
            None => MarkerScan::Unclosed,
        };
    }
    MarkerScan::Absent
}

fn find_end_marker(body: &str, from: usize, fences: &[(usize, usize)]) -> Option<(usize, usize)> {
    let needle = "<!-- cortex:managed:end";
    let mut search = from;
    while search < body.len() {
        let rel = body.get(search..)?.find(needle)?;
        let index = search + rel;
        if in_ranges(index, fences) {
            search = index.saturating_add(needle.len());
            continue;
        }
        let after_prefix = index.saturating_add(needle.len());
        if let Some(comment_end) = find_comment_close(body, after_prefix, 24) {
            return Some((index, consume_one_newline(body, comment_end)));
        }
        search = after_prefix;
    }
    None
}

/// `-->` must close on the same line and within `max_bytes`. Returns the index
/// just after `-->`.
fn find_comment_close(text: &str, from: usize, max_bytes: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if from > bytes.len() {
        return None;
    }
    let limit = (from + max_bytes).min(bytes.len());
    let mut index = from;
    while index + 2 < limit {
        if bytes[index] == b'\n' || bytes[index] == b'\r' {
            return None;
        }
        if bytes[index] == b'-' && bytes[index + 1] == b'-' && bytes[index + 2] == b'>' {
            return Some(index + 3);
        }
        index += 1;
    }
    None
}

fn consume_one_newline(text: &str, index: usize) -> usize {
    let Some(tail) = text.get(index..) else {
        return index.min(text.len());
    };
    if tail.starts_with("\r\n") {
        index + 2
    } else if tail.starts_with('\n') || tail.starts_with('\r') {
        index + 1
    } else {
        index
    }
}

fn safe_slice(text: &str, start: usize, end: usize) -> Option<&str> {
    if start <= end
        && end <= text.len()
        && text.is_char_boundary(start)
        && text.is_char_boundary(end)
    {
        text.get(start..end)
    } else {
        None
    }
}

fn fresh_zone1(display_name: &str) -> String {
    let mut name = safe_text(display_name);
    if name.trim().is_empty() {
        name = "Untitled".to_string();
    }
    format!("# {name}\n\n")
}

fn fresh_yaml(neighborhood: &GraphNeighborhood) -> String {
    let center = &neighborhood.center;
    let mut out = String::new();
    out.push_str(&format!(
        "cortex_id: {}\n",
        yaml_double_quote(&center.node_id)
    ));
    out.push_str(&format!("type: {}\n", center.node_type.as_str()));
    if let Some(domain) = center
        .domain_tag
        .as_deref()
        .map(str::trim)
        .filter(|domain| !domain.is_empty())
    {
        out.push_str(&format!("domain: {}\n", yaml_plain(domain)));
    }
    let aliases = dedup_strings(
        neighborhood
            .aliases
            .iter()
            .map(|alias| alias.alias_display.trim().to_string())
            .filter(|alias| !alias.is_empty())
            .collect(),
    );
    out.push_str(&emit_list("aliases", &aliases, false));
    out.push_str(&emit_list("tags", &fresh_tags(center), false));
    out.push_str(&format!(
        "cortex_pig_score: {}\n",
        format_score(center.pig_score)
    ));
    out.push_str(&format!(
        "cortex_mastery: {}\n",
        center.mastery_state.as_str()
    ));
    out.push_str(&format!(
        "cortex_half_life_days: {}\n",
        format_score(center.mastery_stability)
    ));
    out.push_str(&format!(
        "cortex_first_seen: {}\n",
        yaml_double_quote(&format_rfc3339(center.first_seen_at))
    ));
    out.push_str(&format!(
        "cortex_last_seen: {}\n",
        yaml_double_quote(&format_rfc3339(center.last_seen_at))
    ));
    out.push_str(&emit_list(
        "cortex_edges",
        &cortex_edge_items(neighborhood),
        true,
    ));
    out
}

fn fresh_tags(center: &NodeRecord) -> Vec<String> {
    let mut tags = vec![format!("cortex/{}", center.node_type.as_str())];
    if let Some(domain) = center
        .domain_tag
        .as_deref()
        .map(str::trim)
        .filter(|domain| !domain.is_empty())
    {
        tags.push(format!("domain/{}", domain.replace(' ', "-")));
    }
    tags.push(format!("mastery/{}", center.mastery_state.as_str()));
    tags
}

fn yaml_for_update(existing_raw: Option<&str>, neighborhood: &GraphNeighborhood) -> String {
    match existing_raw {
        None => cortex_keys_only(neighborhood),
        Some(raw) if raw.trim().is_empty() => cortex_keys_only(neighborhood),
        Some(raw) => merge_yaml(raw, neighborhood),
    }
}

fn cortex_keys_only(neighborhood: &GraphNeighborhood) -> String {
    let empty = serde_yaml::Mapping::new();
    let mut out = String::new();
    for key in REWRITTEN_ORDER {
        out.push_str(&emit_one_cortex_key(key, neighborhood, &empty));
    }
    out
}

fn merge_yaml(existing_raw: &str, neighborhood: &GraphNeighborhood) -> String {
    let map = match serde_yaml::from_str::<Value>(existing_raw) {
        Ok(Value::Mapping(map)) => map,
        Ok(Value::Null) => serde_yaml::Mapping::new(),
        _ => return cortex_keys_only(neighborhood),
    };
    let mut seen = HashSet::new();
    let mut out = String::new();
    for (key, value) in &map {
        let Some(key_str) = key.as_str() else {
            out.push_str(&emit_yaml_entry(key, value));
            continue;
        };
        if is_rewritten(key_str) {
            out.push_str(&emit_one_cortex_key(key_str, neighborhood, &map));
            seen.insert(key_str.to_string());
        } else {
            out.push_str(&emit_yaml_entry(key, value));
        }
    }
    for key in REWRITTEN_ORDER {
        if !seen.contains(*key) {
            out.push_str(&emit_one_cortex_key(key, neighborhood, &map));
        }
    }
    out
}

fn is_rewritten(key: &str) -> bool {
    REWRITTEN_ORDER.contains(&key)
}

fn emit_one_cortex_key(
    key: &str,
    neighborhood: &GraphNeighborhood,
    existing: &serde_yaml::Mapping,
) -> String {
    let center = &neighborhood.center;
    match key {
        "cortex_id" => {
            let id = map_get(existing, "cortex_id")
                .and_then(yaml_scalar_string)
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| center.node_id.clone());
            format!("cortex_id: {}\n", yaml_double_quote(&id))
        }
        "cortex_pig_score" => format!("cortex_pig_score: {}\n", format_score(center.pig_score)),
        "cortex_mastery" => format!("cortex_mastery: {}\n", center.mastery_state.as_str()),
        "cortex_half_life_days" => {
            format!(
                "cortex_half_life_days: {}\n",
                format_score(center.mastery_stability)
            )
        }
        "cortex_first_seen" => {
            let stamp = map_get(existing, "cortex_first_seen")
                .and_then(yaml_scalar_string)
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| format_rfc3339(center.first_seen_at));
            format!("cortex_first_seen: {}\n", yaml_double_quote(&stamp))
        }
        "cortex_last_seen" => format!(
            "cortex_last_seen: {}\n",
            yaml_double_quote(&format_rfc3339(center.last_seen_at))
        ),
        "cortex_edges" => emit_list("cortex_edges", &cortex_edge_items(neighborhood), true),
        _ => String::new(),
    }
}

fn emit_yaml_entry(key: &Value, value: &Value) -> String {
    if let Some(key) = key.as_str() {
        if is_safe_key(key) {
            if let Some(rendered) = emit_simple_value(key, value) {
                return rendered;
            }
        }
    }
    let mut map = serde_yaml::Mapping::new();
    map.insert(key.clone(), value.clone());
    match serde_yaml::to_string(&map) {
        Ok(rendered) => normalize_yaml_snippet(&rendered),
        Err(_) => String::new(),
    }
}

fn emit_simple_value(key: &str, value: &Value) -> Option<String> {
    match value {
        Value::Null => Some(format!("{key}:\n")),
        Value::Bool(flag) => Some(format!("{key}: {flag}\n")),
        Value::Number(number) => Some(format!("{key}: {number}\n")),
        Value::String(text) => Some(format!("{key}: {}\n", yaml_plain(text))),
        Value::Sequence(seq) => {
            let mut items = Vec::new();
            for item in seq {
                match item {
                    Value::String(text) => items.push(text.clone()),
                    Value::Number(number) => items.push(number.to_string()),
                    Value::Bool(flag) => items.push(flag.to_string()),
                    _ => return None,
                }
            }
            Some(emit_list(key, &items, false))
        }
        _ => None,
    }
}

fn is_safe_key(key: &str) -> bool {
    is_safe_plain(key) && !key.contains(' ') && !key.contains('/')
}

fn normalize_yaml_snippet(rendered: &str) -> String {
    let mut text = rendered.trim_start_matches('\u{feff}');
    if let Some(rest) = text.strip_prefix("---\n") {
        text = rest;
    } else if let Some(rest) = text.strip_prefix("---\r\n") {
        text = rest;
    }
    let text = text.trim_start_matches('\n');
    if text.is_empty() {
        String::new()
    } else if text.ends_with('\n') {
        text.to_string()
    } else {
        format!("{text}\n")
    }
}

fn render_frontmatter_block(yaml_body: &str) -> String {
    if yaml_body.is_empty() {
        "---\n---\n".to_string()
    } else if yaml_body.ends_with('\n') {
        format!("---\n{yaml_body}---\n")
    } else {
        format!("---\n{yaml_body}\n---\n")
    }
}

fn emit_list(key: &str, items: &[String], always_quote: bool) -> String {
    if items.is_empty() {
        return format!("{key}: []\n");
    }
    let mut out = format!("{key}:\n");
    for item in items {
        out.push_str("  - ");
        if always_quote {
            out.push_str(&yaml_double_quote(item));
        } else {
            out.push_str(&yaml_plain(item));
        }
        out.push('\n');
    }
    out
}

fn yaml_double_quote(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn yaml_plain(value: &str) -> String {
    if is_safe_plain(value) {
        value.to_string()
    } else {
        yaml_double_quote(value)
    }
}

fn is_safe_plain(value: &str) -> bool {
    if value.is_empty() || value.len() > 240 {
        return false;
    }
    let Some(first) = value.as_bytes().first().copied() else {
        return false;
    };
    if matches!(
        first,
        b'-' | b'?'
            | b':'
            | b','
            | b'['
            | b']'
            | b'{'
            | b'}'
            | b'#'
            | b'&'
            | b'*'
            | b'!'
            | b'|'
            | b'>'
            | b'\''
            | b'"'
            | b'%'
            | b'@'
            | b'`'
            | b' '
            | b'~'
    ) {
        return false;
    }
    if value.chars().any(|ch| {
        ch.is_control()
            || matches!(
                ch,
                ':' | '#'
                    | ','
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '&'
                    | '*'
                    | '!'
                    | '|'
                    | '>'
                    | '\''
                    | '"'
                    | '%'
                    | '@'
                    | '`'
            )
    }) {
        return false;
    }
    if value.ends_with(' ') {
        return false;
    }
    let lower = value.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "~" | "y" | "n"
    ) {
        return false;
    }
    value.parse::<f64>().is_err()
}

fn format_score(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let scaled_f = (value * 10_000.0).round();
    if !scaled_f.is_finite() || scaled_f.abs() > i64::MAX as f64 {
        return "0".to_string();
    }
    let negative = scaled_f < 0.0;
    let scaled = scaled_f.abs() as i64;
    let whole = scaled / 10_000;
    let frac = scaled % 10_000;
    let mut text = if frac == 0 {
        format!("{whole}")
    } else {
        let mut frac_str = format!("{frac:04}");
        while frac_str.ends_with('0') {
            frac_str.pop();
        }
        format!("{whole}.{frac_str}")
    };
    if negative && text != "0" {
        text.insert(0, '-');
    }
    text
}

fn format_rfc3339(ms: i64) -> String {
    Utc.timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string())
}

fn format_table_time(ms: i64) -> String {
    Utc.timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "1970-01-01 00:00".to_string())
}

fn format_dwell(total_sec: i64) -> String {
    let total = total_sec.max(0);
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}h {mins:02}m")
    } else if mins > 0 {
        format!("{mins}m {secs:02}s")
    } else {
        format!("{secs}s")
    }
}

fn render_anchor(summary: Option<&str>) -> String {
    let mut out = String::from("> [!abstract] 10-Second Anchor\n");
    let text = summary.unwrap_or("").trim();
    if text.is_empty() {
        out.push_str("> _No 10-second anchor yet._\n");
        return out;
    }
    for line in neutralize_markers(text).split('\n') {
        out.push_str("> ");
        out.push_str(line.trim_end_matches('\r'));
        out.push('\n');
    }
    out
}

fn render_bridges(neighborhood: &GraphNeighborhood) -> String {
    if let Some(md) = neighborhood.center.vault_bridge_md.as_deref() {
        if !md.trim().is_empty() {
            let mut block = neutralize_markers(md.trim_end());
            block.push('\n');
            return block;
        }
    }
    let mut out = String::new();
    for view in edge_views(neighborhood) {
        match view.relation.as_str() {
            "bridges_vault" => {
                let why = if view.why.is_empty() {
                    "Connects this concept to an existing note in your vault.".to_string()
                } else {
                    view.why.clone()
                };
                out.push_str(&format!(
                    "- **Resolves open gap in [[{}]]:** {why}\n",
                    view.other_name
                ));
            }
            "applied_in" if view.outgoing => {
                let why = if view.why.is_empty() {
                    "Active project connection.".to_string()
                } else {
                    view.why.clone()
                };
                out.push_str(&format!(
                    "- **Active Project Connection ([[{}]]):** {why}\n",
                    view.other_name
                ));
            }
            _ => {}
        }
    }
    if out.is_empty() {
        out.push_str("- _No vault bridges recorded yet._\n");
    }
    out
}

fn render_neighborhood(neighborhood: &GraphNeighborhood) -> String {
    let views = edge_views(neighborhood);
    if views.is_empty() {
        return "- _No typed edges yet._\n".to_string();
    }
    let mut out = String::new();
    for view in views {
        if view.why.is_empty() {
            out.push_str(&format!(
                "- `{}` {} [[{}]]\n",
                view.relation, view.arrow, view.other_name
            ));
        } else {
            let why = view.why.replace('*', "");
            out.push_str(&format!(
                "- `{}` {} [[{}]] — *{why}*\n",
                view.relation, view.arrow, view.other_name
            ));
        }
    }
    out
}

fn render_ladder(neighborhood: &GraphNeighborhood) -> String {
    let mut items: Vec<&ReadingItemRecord> = neighborhood.reading_items.iter().collect();
    items.sort_by(|left, right| {
        rung_rank(left.rung)
            .cmp(&rung_rank(right.rung))
            .then(left.title.cmp(&right.title))
            .then(left.url.cmp(&right.url))
    });
    if items.is_empty() {
        return "_No verified reading items yet._\n".to_string();
    }
    let mut out = String::new();
    for (index, item) in items.iter().enumerate() {
        out.push_str(&reading_line(index + 1, item));
    }
    out
}

fn reading_line(index: usize, item: &ReadingItemRecord) -> String {
    let label = item.rung.display_label();
    let title = safe_text(&item.title).replace(['[', ']'], "");
    let title = if title.trim().is_empty() {
        "Untitled".to_string()
    } else {
        title
    };
    let link = if item.url.trim().is_empty() {
        title
    } else {
        format!("[{title}]({})", md_url(item.url.trim()))
    };
    let venue = {
        let venue = safe_text(&item.venue);
        if venue.trim().is_empty() {
            String::new()
        } else {
            format!(" *({venue})*")
        }
    };
    let why = safe_text(&item.why_relevant);
    if why.is_empty() {
        format!("{index}. **{label}:** {link}{venue}\n")
    } else {
        format!("{index}. **{label}:** {link}{venue} — {why}\n")
    }
}

fn md_url(url: &str) -> String {
    url.replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
}

fn rung_rank(rung: ReadingRung) -> u8 {
    match rung {
        ReadingRung::Intuition5m => 0,
        ReadingRung::CanonicalSource => 1,
        ReadingRung::HandsOnCode => 2,
    }
}

fn render_provenance(neighborhood: &GraphNeighborhood) -> String {
    let mut rows: Vec<&ObservationRecord> = neighborhood.recent_observations.iter().collect();
    rows.sort_by(|left, right| {
        left.observed_at
            .cmp(&right.observed_at)
            .then(left.obs_id.cmp(&right.obs_id))
    });
    let mut out = String::from("| Time | App | Context | Dwell |\n|---|---|---|---|\n");
    for obs in rows {
        out.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            table_cell(&format_table_time(obs.observed_at)),
            table_cell(&obs.app_name),
            observation_context(obs),
            format_dwell(obs.dwell_sec)
        ));
    }
    out
}

fn observation_context(obs: &ObservationRecord) -> String {
    let mut parts = Vec::new();
    if let Some(locator) = obs
        .source_locator
        .as_deref()
        .map(str::trim)
        .filter(|locator| !locator.is_empty())
    {
        let cleaned = table_cell(locator).replace('`', "'");
        parts.push(format!("`{cleaned}`"));
    }
    if !obs.window_title_redacted.trim().is_empty() {
        parts.push(table_cell(&obs.window_title_redacted));
    }
    let mut ctx = if parts.is_empty() {
        "—".to_string()
    } else {
        parts.join(" — ")
    };
    if obs.was_highlighted {
        ctx.push_str(" *(highlighted)*");
    }
    ctx
}

fn table_cell(text: &str) -> String {
    safe_text(text).replace('|', "\\|")
}

fn edge_views(neighborhood: &GraphNeighborhood) -> Vec<EdgeView> {
    let center = neighborhood.center.node_id.as_str();
    let mut views = Vec::new();
    for edge in &neighborhood.edges {
        let (outgoing, other_id) = if edge.source_node_id == center {
            (true, edge.target_node_id.as_str())
        } else if edge.target_node_id == center {
            (false, edge.source_node_id.as_str())
        } else {
            continue;
        };
        views.push(EdgeView {
            relation: edge.relation_type.as_str().to_string(),
            outgoing,
            arrow: relation_arrow(edge.relation_type, outgoing),
            other_name: wiki_label(&display_of(neighborhood, other_id)),
            why: edge_why(neighborhood, edge, other_id),
        });
    }
    views.sort_by(|left, right| {
        relation_rank(&left.relation)
            .cmp(&relation_rank(&right.relation))
            .then(left.other_name.cmp(&right.other_name))
            .then(left.outgoing.cmp(&right.outgoing))
    });
    let mut deduped = Vec::new();
    for view in views {
        let duplicate = deduped.iter().any(|kept: &EdgeView| {
            kept.relation == view.relation
                && kept.other_name == view.other_name
                && kept.outgoing == view.outgoing
        });
        if !duplicate {
            deduped.push(view);
        }
    }
    deduped
}

fn cortex_edge_items(neighborhood: &GraphNeighborhood) -> Vec<String> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for view in edge_views(neighborhood) {
        let item = format!("{}::[[{}]]", view.relation, view.other_name);
        if seen.insert(item.clone()) {
            items.push(item);
        }
    }
    items
}

fn relation_rank(rel: &str) -> u8 {
    match rel {
        "bridges_vault" => 0,
        "applied_in" => 1,
        "prerequisite_of" => 2,
        "extends" => 3,
        "part_of" => 4,
        "generalizes" => 5,
        "instantiates" => 6,
        "answers" => 7,
        "contrasts_with" => 8,
        "co_occurred_with" => 9,
        "sourced_from" => 10,
        "authored_by" => 11,
        _ => 20,
    }
}

fn relation_arrow(rel: RelationType, outgoing: bool) -> &'static str {
    match rel {
        RelationType::ContrastsWith | RelationType::CoOccurredWith => "↔",
        _ if outgoing => "→",
        _ => "←",
    }
}

fn edge_why(neighborhood: &GraphNeighborhood, edge: &EdgeRecord, other_id: &str) -> String {
    if let Some(rationale) = edge
        .rationale
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        return safe_text(rationale);
    }
    node_by_id(neighborhood, other_id)
        .and_then(|node| node.summary_short.as_deref())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(safe_text)
        .unwrap_or_default()
}

fn display_of(neighborhood: &GraphNeighborhood, id: &str) -> String {
    node_by_id(neighborhood, id)
        .map(|node| node.display_name.clone())
        .unwrap_or_else(|| id.to_string())
}

fn node_by_id<'a>(neighborhood: &'a GraphNeighborhood, id: &str) -> Option<&'a NodeRecord> {
    if neighborhood.center.node_id == id {
        Some(&neighborhood.center)
    } else {
        neighborhood
            .neighbors
            .iter()
            .find(|node| node.node_id == id)
    }
}

fn wiki_label(name: &str) -> String {
    let cleaned = safe_text(name)
        .replace(['[', ']', '|', '#'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if cleaned.is_empty() {
        "Untitled".to_string()
    } else {
        cleaned
    }
}

fn safe_text(input: &str) -> String {
    neutralize_markers(&input.replace(['\r', '\n'], " "))
}

fn neutralize_markers(input: &str) -> String {
    input.replace("<!-- cortex:managed:", "<!--- cortex:managed:")
}

fn map_get<'a>(map: &'a serde_yaml::Mapping, key: &str) -> Option<&'a Value> {
    map.get(Value::String(key.to_string()))
}

fn yaml_scalar_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Tagged(tagged) => yaml_scalar_string(&tagged.value),
        _ => None,
    }
}

fn yaml_string_list(value: &Value) -> Vec<String> {
    match value {
        Value::Sequence(seq) => seq.iter().filter_map(yaml_scalar_string).collect(),
        Value::String(text) => split_loose_list_string(text),
        Value::Null => Vec::new(),
        Value::Tagged(tagged) => yaml_string_list(&tagged.value),
        other => yaml_scalar_string(other).into_iter().collect(),
    }
}

fn split_loose_list_string(text: &str) -> Vec<String> {
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    if let Some(inner) = text.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return inner
            .split(',')
            .map(|part| part.trim().trim_matches('"').trim_matches('\'').to_string())
            .filter(|part| !part.is_empty())
            .collect();
    }
    if text.contains(',') {
        text.split(',')
            .map(|part| part.trim().trim_matches('"').trim_matches('\'').to_string())
            .filter(|part| !part.is_empty())
            .collect()
    } else {
        vec![text.trim_matches('"').trim_matches('\'').to_string()]
    }
}

fn dedup_strings(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

fn blake3_hex(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

#[cfg(test)]
mod tests {
    use super::super::test_fixtures::node;
    use super::*;
    use crate::types::*;

    fn sample_neighborhood() -> GraphNeighborhood {
        let mut center = node(
            "01JEX9K4V2M8R3Q7W6N1P0B5C8",
            "Modified Rejection Sampling",
            NodeType::Algorithm,
        );
        center.domain_tag = Some("llm-inference".into());
        center.summary_short = Some(
            "Accepts draft tokens with probability min(1, p/q) and resamples on rejection.".into(),
        );
        center.lifecycle_state = LifecycleState::Promoted;
        center.mastery_state = MasteryState::Learning;
        center.pig_score = 0.91;
        center.mastery_stability = 14.0;
        center.vault_rel_path = Some("Concepts/Modified Rejection Sampling.md".into());
        center.first_seen_at = 1_765_099_200_000;
        center.last_seen_at = 1_765_099_800_000;

        let mut importance = node("imp", "Importance Sampling", NodeType::Concept);
        importance.summary_short = Some("Foundational density-ratio Monte Carlo estimator.".into());
        importance.mastery_state = MasteryState::Mastered;
        importance.vault_rel_path = Some("Notes/Importance Sampling.md".into());

        let mut medusa = node("medusa", "Medusa Heads", NodeType::Concept);
        medusa.summary_short =
            Some("Parallel decoding heads without a separate draft model.".into());

        let mut project = node("kv", "kv-cache-engine", NodeType::Project);
        project.vault_rel_path = Some("Projects/kv-cache-engine.md".into());
        project.mastery_state = MasteryState::Applied;

        let mut sampling = node("samp", "LLM Sampling Strategies", NodeType::VaultNote);
        sampling.mastery_state = MasteryState::Mastered;
        sampling.lifecycle_state = LifecycleState::Promoted;
        sampling.vault_rel_path = Some("Notes/LLM Sampling Strategies.md".into());

        let seen_at = center.first_seen_at;
        let edge = move |id: &str, src: &str, dst: &str, rel: RelationType, why: &str| EdgeRecord {
            edge_id: id.into(),
            source_node_id: src.into(),
            target_node_id: dst.into(),
            relation_type: rel,
            weight: 1.0,
            confidence: 0.9,
            provenance: EdgeProvenance::FrontierAi,
            rationale: Some(why.into()),
            co_occurrence_count: 2,
            first_seen_at: seen_at,
            last_seen_at: seen_at,
        };

        GraphNeighborhood {
            neighbors: vec![importance, medusa, project, sampling],
            edges: vec![
                edge(
                    "e-pre",
                    "imp",
                    &center.node_id,
                    RelationType::PrerequisiteOf,
                    "Foundational density-ratio Monte Carlo estimator.",
                ),
                edge(
                    "e-contrast",
                    &center.node_id,
                    "medusa",
                    RelationType::ContrastsWith,
                    "Parallel decoding heads without a separate draft model.",
                ),
                edge(
                    "e-applied",
                    &center.node_id,
                    "kv",
                    RelationType::AppliedIn,
                    "Co-active Cursor workspace during the reading session.",
                ),
                edge(
                    "e-bridge",
                    &center.node_id,
                    "samp",
                    RelationType::BridgesVault,
                    "Directly proves draft decoding adds no distributional drift.",
                ),
            ],
            reading_items: vec![
                reading(
                    "r3",
                    &center.node_id,
                    ReadingRung::HandsOnCode,
                    "vLLM Speculative Decoding Worker",
                    "GitHub",
                    "https://github.com/vllm-project/vllm",
                    "Production KV-cache block reclamation.",
                ),
                reading(
                    "r1",
                    &center.node_id,
                    ReadingRung::Intuition5m,
                    "Assisted Generation Visualized",
                    "Hugging Face Engineering",
                    "https://huggingface.co/blog/assisted-generation",
                    "Visual walk-through of the acceptance proof.",
                ),
                reading(
                    "r2",
                    &center.node_id,
                    ReadingRung::CanonicalSource,
                    "Speculative Sampling",
                    "Chen et al., DeepMind",
                    "https://arxiv.org/abs/2302.01318",
                    "Theorem 1 gives the lossless equivalence proof.",
                ),
            ],
            recent_observations: vec![
                observation(
                    "o2",
                    &center.node_id,
                    "Cursor",
                    "com.todesktop.cursor",
                    "rollback_paged_blocks",
                    Some("kv_cache.rs:142"),
                    false,
                    148,
                    1_765_099_540_000,
                ),
                observation(
                    "o1",
                    &center.node_id,
                    "Arc",
                    "company.thebrowser.Browser",
                    "Section 3.1",
                    Some("arXiv:2302.01318"),
                    true,
                    214,
                    1_765_099_240_000,
                ),
            ],
            aliases: vec![NodeAliasRecord {
                alias_id: "al1".into(),
                node_id: center.node_id.clone(),
                alias_norm: "speculative rejection sampling".into(),
                alias_display: "Speculative Rejection Sampling".into(),
                source: "frontier_ai".into(),
                confidence: 0.95,
                created_at: center.first_seen_at,
            }],
            center,
        }
    }

    fn reading(
        id: &str,
        node_id: &str,
        rung: ReadingRung,
        title: &str,
        venue: &str,
        url: &str,
        why: &str,
    ) -> ReadingItemRecord {
        ReadingItemRecord {
            item_id: id.into(),
            node_id: node_id.into(),
            rung,
            title: title.into(),
            venue: venue.into(),
            url: url.into(),
            why_relevant: why.into(),
            verification_status: "verified_live".into(),
            http_status: Some(200),
            verified_at: Some(1_765_099_200_000),
            user_read_state: "unread".into(),
            created_at: 1_765_099_200_000,
        }
    }

    fn observation(
        id: &str,
        node_id: &str,
        app: &str,
        bundle: &str,
        title: &str,
        locator: Option<&str>,
        highlighted: bool,
        dwell: i64,
        at: i64,
    ) -> ObservationRecord {
        ObservationRecord {
            obs_id: id.into(),
            node_id: node_id.into(),
            session_id: "sess".into(),
            app_bundle_id: bundle.into(),
            app_name: app.into(),
            window_title_redacted: title.into(),
            source_locator: locator.map(str::to_string),
            capture_tier: CaptureTier::AxTree,
            attention_role: AttentionRole::Focused,
            dwell_sec: dwell,
            switch_count: 1,
            was_highlighted: highlighted,
            context_sentence: None,
            observed_at: at,
        }
    }

    fn frontmatter_value(markdown: &str) -> serde_yaml::Value {
        let raw = parse_obsidian_markdown(markdown)
            .frontmatter_raw
            .expect("frontmatter");
        serde_yaml::from_str(&raw).expect("yaml")
    }

    #[test]
    fn marker_constants_match_the_contract() {
        assert_eq!(MANAGED_START_PREFIX, "<!-- cortex:managed:start");
        assert_eq!(MANAGED_START, "<!-- cortex:managed:start v1 -->");
        assert_eq!(MANAGED_END, "<!-- cortex:managed:end -->");
        assert!(MANAGED_START.starts_with(MANAGED_START_PREFIX));
    }

    #[test]
    fn fresh_note_renders_prd_sections_and_roundtrips_zone1() {
        let nb = sample_neighborhood();
        let (markdown, zone1_hash, zone2_hash) = render_or_update_note(None, &nb).unwrap();
        let parsed = parse_obsidian_markdown(&markdown);
        assert_eq!(parsed.zone1_human, "# Modified Rejection Sampling\n\n");
        assert_eq!(parsed.zone1_hash, zone1_hash);
        assert_eq!(zone1_hash.len(), 64);
        assert!(!parsed.zone1_human.contains("10-Second Anchor"));
        let zone2 = parsed.zone2_managed.clone().unwrap();
        assert_eq!(zone2_hash, blake3_hex(&zone2));
        assert!(zone2.starts_with("---\n"));
        assert!(zone2.contains("> [!abstract] 10-Second Anchor"));
        assert!(zone2.contains("### Bridge to Your Vault"));
        assert!(zone2.contains("### Typed Graph Neighborhood"));
        assert!(zone2.contains("### Verified Reading Ladder"));
        assert!(zone2.contains("### Episodic Provenance"));
        assert!(zone2.contains("| Time | App | Context | Dwell |"));
        assert!(zone2.contains("|---|---|---|---|"));
        assert!(!zone2.contains(MANAGED_START_PREFIX));
        assert!(!zone2.contains("cortex:managed:end"));
        assert!(markdown.contains(MANAGED_START));
        assert!(markdown.contains(MANAGED_END));
        assert!(zone2.contains("Resolves open gap in [[LLM Sampling Strategies]]"));
        assert!(zone2.contains("Active Project Connection ([[kv-cache-engine]])"));
        assert!(zone2.contains("`prerequisite_of` ← [[Importance Sampling]]"));
        assert!(zone2.contains("`contrasts_with` ↔ [[Medusa Heads]]"));
        assert!(zone2.contains("`applied_in` → [[kv-cache-engine]]"));
        let intuition = zone2.find("**5-Min Intuition:**").unwrap();
        let canonical = zone2.find("**Canonical Source:**").unwrap();
        let hands = zone2.find("**Hands-On / Code:**").unwrap();
        assert!(intuition < canonical && canonical < hands);
        assert!(zone2.contains("`arXiv:2302.01318` — Section 3.1 *(highlighted)*"));
        assert!(zone2.contains("3m 34s"));
        assert!(zone2.contains("2m 28s"));
        let arc_row = zone2.find("| Arc |").unwrap();
        let cursor_row = zone2.find("| Cursor |").unwrap();
        assert!(arc_row < cursor_row);

        let yaml = frontmatter_value(&markdown);
        assert_eq!(
            yaml["cortex_id"].as_str(),
            Some("01JEX9K4V2M8R3Q7W6N1P0B5C8")
        );
        assert_eq!(yaml["type"].as_str(), Some("algorithm"));
        assert_eq!(yaml["domain"].as_str(), Some("llm-inference"));
        assert_eq!(
            yaml["aliases"][0].as_str(),
            Some("Speculative Rejection Sampling")
        );
        let tags: Vec<&str> = yaml["tags"]
            .as_sequence()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert!(tags.contains(&"cortex/algorithm"));
        assert!(tags.contains(&"domain/llm-inference"));
        assert!(tags.contains(&"mastery/learning"));
        assert!((yaml["cortex_pig_score"].as_f64().unwrap() - 0.91).abs() < 1e-9);
        assert_eq!(yaml["cortex_mastery"].as_str(), Some("learning"));
        assert!((yaml["cortex_half_life_days"].as_f64().unwrap() - 14.0).abs() < 1e-9);
        let edges: Vec<&str> = yaml["cortex_edges"]
            .as_sequence()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert!(edges
            .iter()
            .any(|edge| edge.contains("bridges_vault::[[LLM Sampling Strategies]]")));
        assert!(edges
            .iter()
            .any(|edge| edge.contains("prerequisite_of::[[Importance Sampling]]")));
        assert!(parsed
            .typed_edges
            .iter()
            .any(|(rel, target)| rel == "bridges_vault" && target == "LLM Sampling Strategies"));
    }

    #[test]
    fn update_preserves_human_yaml_and_is_idempotent() {
        let nb = sample_neighborhood();
        let existing = "\
---\ntitle: \"Keep: this\"\ncssclasses:\n  - wide-page\nrating: 5\naliases:\n  - Original Alias\ntags:\n  - human/tag\ncortex_id: \"KEEP-ID\"\ncortex_pig_score: 0.05\ncortex_custom: keep-me\n---\n\n# My Research\n\nHuman sentence that must survive. [[Original Alias]]\n";
        let before = parse_obsidian_markdown(existing);
        let (once, hash, _) = render_or_update_note(Some(existing), &nb).unwrap();
        let parsed = parse_obsidian_markdown(&once);
        assert_eq!(parsed.zone1_human, before.zone1_human);
        assert_eq!(hash, before.zone1_hash);
        assert!(parsed
            .zone1_human
            .contains("Human sentence that must survive."));
        assert!(!parsed.zone1_human.contains("10-Second Anchor"));
        let yaml = frontmatter_value(&once);
        assert_eq!(yaml["title"].as_str(), Some("Keep: this"));
        assert_eq!(yaml["rating"].as_i64(), Some(5));
        assert_eq!(yaml["cssclasses"][0].as_str(), Some("wide-page"));
        assert_eq!(yaml["aliases"][0].as_str(), Some("Original Alias"));
        assert_eq!(yaml["tags"][0].as_str(), Some("human/tag"));
        assert_eq!(yaml["cortex_id"].as_str(), Some("KEEP-ID"));
        assert_eq!(yaml["cortex_custom"].as_str(), Some("keep-me"));
        assert!((yaml["cortex_pig_score"].as_f64().unwrap() - 0.91).abs() < 1e-9);
        assert_eq!(once.matches("cortex_pig_score:").count(), 1);
        assert_eq!(once.matches("cortex_custom:").count(), 1);
        assert!(once.find("title:").unwrap() < once.find("cortex_pig_score:").unwrap());

        let (twice, _, _) = render_or_update_note(Some(&once), &nb).unwrap();
        assert_eq!(
            parse_obsidian_markdown(&twice).zone1_human,
            before.zone1_human
        );
        let (thrice, _, _) = render_or_update_note(Some(&twice), &nb).unwrap();
        assert_eq!(twice, thrice);
    }

    #[test]
    fn fresh_note_second_render_is_idempotent() {
        let nb = sample_neighborhood();
        let (once, hash, _) = render_or_update_note(None, &nb).unwrap();
        let (twice, hash2, _) = render_or_update_note(Some(&once), &nb).unwrap();
        assert_eq!(hash, hash2);
        assert_eq!(
            parse_obsidian_markdown(&once).zone1_human,
            parse_obsidian_markdown(&twice).zone1_human
        );
        assert_eq!(once, twice);
    }

    #[test]
    fn wikilinks_ignore_fences_and_clean_targets() {
        let markdown = concat!(
            "See [[Alpha]] and [[Beta|Alias]] and [[Gamma#Heading|Show]].\n",
            "[[Delta#^block]]\n",
            "![[Echo]]\n",
            "[[  Padded  ]]\n",
            "[[]]\n",
            "[[#local]]\n",
            "```dataviewjs\n",
            "const x = \"[[Hidden Link]]\";\n",
            "```\n",
            "~~~\n",
            "[[Also Hidden]]\n",
            "~~~\n",
            "    ```\n",
            "[[Indented Code Is Not A Fence]]\n",
            "    ```\n",
            "[[Zeta]]\n",
        );
        let parsed = parse_obsidian_markdown(markdown);
        assert_eq!(
            parsed.wikilinks,
            vec![
                "Alpha".to_string(),
                "Beta".to_string(),
                "Gamma".to_string(),
                "Delta".to_string(),
                "Echo".to_string(),
                "Padded".to_string(),
                "Indented Code Is Not A Fence".to_string(),
                "Zeta".to_string(),
            ]
        );
    }

    #[test]
    fn typed_edges_survive_quotes_aliases_and_flow_tags() {
        let markdown = "\
---\n\
cortex_id: \"abc\"\n\
aliases:\n\
  - One\n\
  - Two\n\
tags: [cortex/concept, domain/ml]\n\
cortex_edges:\n\
  - \"bridges_vault::[[LLM Sampling Strategies]]\"\n\
  - \"prerequisite_of::[[Importance Sampling|IS]]\"\n\
  - \"extends::[[Target#Heading]]\"\n\
---\n\
Body [[Inline]]\n";
        let parsed = parse_obsidian_markdown(markdown);
        assert_eq!(parsed.cortex_id.as_deref(), Some("abc"));
        assert_eq!(parsed.aliases, vec!["One".to_string(), "Two".to_string()]);
        assert!(parsed.tags.iter().any(|tag| tag == "cortex/concept"));
        assert!(parsed.tags.iter().any(|tag| tag == "domain/ml"));
        assert_eq!(
            parsed.typed_edges,
            vec![
                ("bridges_vault".into(), "LLM Sampling Strategies".into()),
                ("prerequisite_of".into(), "Importance Sampling".into()),
                ("extends".into(), "Target".into()),
            ]
        );
        assert!(parsed.wikilinks.iter().any(|link| link == "Inline"));
    }

    #[test]
    fn malformed_yaml_does_not_panic_and_zone1_survives() {
        let nb = sample_neighborhood();
        let samples = [
            "---\n[}\n---\n# Hi ⟦HUMAN⟧\n",
            "---\n:\n---\nprose ⟦HUMAN⟧\n",
            "---\n\"unterminated\n---\nkeep ⟦HUMAN⟧\n",
            "---\n@not-yaml\n---\n# Stay ⟦HUMAN⟧\n",
            "---\nno closer\n# body ⟦HUMAN⟧\n",
            "",
            "---",
            "---\n",
            "\u{feff}# bom note ⟦HUMAN⟧\n",
            "[[",
            "```\n[[x]]\n",
        ];
        for sample in samples {
            let before = parse_obsidian_markdown(sample);
            match render_or_update_note(Some(sample), &nb) {
                Ok((rendered, _, _)) => {
                    let after = parse_obsidian_markdown(&rendered);
                    assert_eq!(before.zone1_human, after.zone1_human, "sample {sample:?}");
                }
                Err(CortexError::VaultSafetyViolation(_)) => {}
                Err(other) => panic!("unexpected error for {sample:?}: {other}"),
            }
        }
    }

    #[test]
    fn unclosed_managed_zone_is_refused() {
        let nb = sample_neighborhood();
        let sample = "<!-- cortex:managed:start v1 -->\nhuman after unclosed\n⟦HUMAN⟧\n";
        let err = render_or_update_note(Some(sample), &nb).unwrap_err();
        assert!(matches!(err, CortexError::VaultSafetyViolation(_)));
        let parsed = parse_obsidian_markdown(sample);
        assert!(!parsed.has_managed_markers);
        assert!(parsed.zone1_human.contains("human after unclosed"));
    }

    #[test]
    fn fenced_fake_markers_do_not_eat_human_prose() {
        let nb = sample_neighborhood();
        let content = "# Title\n\n⟦HUMAN⟧\n```latex\n$x <!-- cortex:managed:start v1 --> y$\n<!-- cortex:managed:end -->\n```\nAfter fence [[Visible]]\n";
        let before = parse_obsidian_markdown(content);
        assert!(!before.has_managed_markers);
        assert!(before.wikilinks.iter().any(|link| link == "Visible"));
        assert!(!before.zone1_human.contains("10-Second Anchor"));
        let (rendered, _, _) = render_or_update_note(Some(content), &nb).unwrap();
        let after = parse_obsidian_markdown(&rendered);
        assert_eq!(before.zone1_human, after.zone1_human);
        assert!(after.has_managed_markers);
        assert!(after.zone2_managed.unwrap().contains("10-Second Anchor"));
        assert!(rendered.contains("$x <!-- cortex:managed:start v1 --> y$"));
        assert_eq!(rendered.matches(MANAGED_START).count(), 2);
    }

    #[test]
    fn initial_attach_appends_zone2_without_touching_prose() {
        let nb = sample_neighborhood();
        let existing = "No frontmatter.\n\nJust [[Human Link]] and a table.\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";
        let before = parse_obsidian_markdown(existing);
        assert!(!before.has_managed_markers);
        let (rendered, _, _) = render_or_update_note(Some(existing), &nb).unwrap();
        let after = parse_obsidian_markdown(&rendered);
        assert_eq!(before.zone1_human, after.zone1_human);
        assert!(after.has_managed_markers);
        assert!(rendered.ends_with('\n'));
        assert_eq!(rendered.matches(MANAGED_START).count(), 1);
        assert!(after
            .zone2_managed
            .unwrap()
            .contains("### Episodic Provenance"));
    }

    #[test]
    fn existing_markers_are_spliced_and_trailing_prose_stays() {
        let nb = sample_neighborhood();
        let existing = "\
# Heading\n\
\n\
Prose before. ⟦HUMAN⟧\n\
<!-- cortex:managed:start v1 -->\n\
OLD ZONE that must disappear\n\
<!-- cortex:managed:end -->\n\
\n\
Footnote after [[Tail]].\n";
        let before = parse_obsidian_markdown(existing);
        assert!(before.has_managed_markers);
        assert!(before.zone2_managed.unwrap().contains("OLD ZONE"));
        let (rendered, _, _) = render_or_update_note(Some(existing), &nb).unwrap();
        let after = parse_obsidian_markdown(&rendered);
        assert_eq!(before.zone1_human, after.zone1_human);
        assert!(after.zone1_human.contains("Prose before."));
        assert!(after.zone1_human.contains("Footnote after [[Tail]]."));
        let zone2 = after.zone2_managed.unwrap();
        assert!(!zone2.contains("OLD ZONE"));
        assert!(zone2.contains("10-Second Anchor"));
        assert_eq!(rendered.matches(MANAGED_START).count(), 1);
    }

    #[test]
    fn injected_marker_inside_summary_cannot_close_zone2_early() {
        let mut nb = sample_neighborhood();
        nb.center.summary_short = Some("hello <!-- cortex:managed:end --> world".into());
        nb.center.vault_bridge_md =
            Some("- **Custom bridge:** keep me <!-- cortex:managed:end -->\n".into());
        let (markdown, _, _) = render_or_update_note(None, &nb).unwrap();
        let parsed = parse_obsidian_markdown(&markdown);
        assert_eq!(parsed.zone1_human, "# Modified Rejection Sampling\n\n");
        let zone2 = parsed.zone2_managed.unwrap();
        assert!(zone2.contains("hello"));
        assert!(zone2.contains("world"));
        assert!(zone2.contains("Custom bridge"));
        assert!(!zone2.contains("<!-- cortex:managed:end"));
        assert!(!parsed.zone1_human.contains("hello"));
    }

    #[test]
    fn empty_neighborhood_still_emits_every_section() {
        let mut nb = sample_neighborhood();
        nb.edges.clear();
        nb.reading_items.clear();
        nb.recent_observations.clear();
        nb.center.summary_short = None;
        nb.center.vault_bridge_md = None;
        let zone = render_managed_zone(&nb);
        assert!(zone.contains("> _No 10-second anchor yet._"));
        assert!(zone.contains("- _No vault bridges recorded yet._"));
        assert!(zone.contains("- _No typed edges yet._"));
        assert!(zone.contains("_No verified reading items yet._"));
        assert!(zone.contains("| Time | App | Context | Dwell |"));
    }

    #[test]
    fn atomic_write_replaces_via_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("note.md");
        atomic_write_file(&path, "hello ⟦HUMAN⟧\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello ⟦HUMAN⟧\n");
        atomic_write_file(&path, "replaced\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "replaced\n");
        let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".cortex-tmp-")
            })
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn crlf_unicode_and_callouts_keep_zone1_bytes() {
        let nb = sample_neighborhood();
        let lf =
            "# 深度学习 😊\n\n> [!note] Outer\n> > [!warning] Inner\n> > [[内链]]\n\n⟦HUMAN⟧ نص\n";
        let crlf = lf.replace('\n', "\r\n");
        for sample in [lf, &crlf] {
            let before = parse_obsidian_markdown(sample);
            let (rendered, hash, _) = render_or_update_note(Some(sample), &nb).unwrap();
            let after = parse_obsidian_markdown(&rendered);
            assert_eq!(before.zone1_human, after.zone1_human);
            assert_eq!(hash, before.zone1_hash);
            assert!(before.zone1_human.contains("深度学习"));
            assert!(before.zone1_human.contains('😊'));
        }
    }

    #[test]
    fn fuzz_wellformed_corpus_never_changes_zone1() {
        let nb = sample_neighborhood();
        let corpus = wellformed_corpus();
        assert!(
            corpus.len() >= 100,
            "expected at least 100 adversarial notes, got {}",
            corpus.len()
        );
        for (index, case) in corpus.iter().enumerate() {
            let before = parse_obsidian_markdown(case);
            let sentinel = case.matches("⟦HUMAN⟧").count();
            let rendered = match render_or_update_note(Some(case), &nb) {
                Ok(value) => value,
                Err(err) => {
                    let preview: String = case.chars().take(90).collect();
                    panic!("case {index} refused: {err}\npreview: {preview:?}");
                }
            };
            let after = parse_obsidian_markdown(&rendered.0);
            assert_eq!(
                before.zone1_human, after.zone1_human,
                "zone1 bytes changed at case {index}"
            );
            assert_eq!(
                before.zone1_hash, after.zone1_hash,
                "zone1 hash changed at case {index}"
            );
            assert_eq!(
                rendered.1, after.zone1_hash,
                "returned hash mismatch at case {index}"
            );
            assert_eq!(
                before.zone1_hash,
                blake3_hex(&before.zone1_human),
                "hash is not BLAKE3(zone1) at case {index}"
            );
            assert_eq!(
                sentinel,
                rendered.0.matches("⟦HUMAN⟧").count(),
                "sentinel duplicated or dropped at case {index}"
            );
            if case.contains("⟦HUMAN⟧") {
                assert!(
                    after.zone1_human.contains("⟦HUMAN⟧"),
                    "sentinel left zone1 at case {index}"
                );
            }
        }
    }

    #[test]
    fn adversarial_inputs_either_preserve_zone1_or_refuse() {
        let nb = sample_neighborhood();
        let mut samples = adversarial_may_refuse();
        samples.push(format!("---\n# {}\n⟦HUMAN⟧\n", "x".repeat(2000)));
        samples.push("\0[[a]]\n⟦HUMAN⟧\n".into());
        samples.push("a".repeat(4000) + "⟦HUMAN⟧");
        for (index, sample) in samples.iter().enumerate() {
            let before = parse_obsidian_markdown(sample);
            match render_or_update_note(Some(sample), &nb) {
                Ok((rendered, _, _)) => {
                    let after = parse_obsidian_markdown(&rendered);
                    assert_eq!(before.zone1_human, after.zone1_human, "case {index}");
                }
                Err(CortexError::VaultSafetyViolation(_)) => {}
                Err(other) => panic!("case {index} unexpected error: {other}"),
            }
        }
    }

    fn wellformed_corpus() -> Vec<String> {
        let fronts = [
            "",
            "---\ntitle: Human Title\naliases:\n  - Kept Alias\ntags:\n  - human/tag\n---\n",
            "---\ncortex_id: \"KEEP-ID\"\ntitle: Keep Me\ncortex_custom: keep-me\n---\n",
            "---\n[}\n---\n",
            "---\n---\n",
        ];
        let bodies = [
            "# Title\n\n⟦HUMAN⟧ simple prose.\n",
            "⟦HUMAN⟧ see [[Alpha]] and [[Beta|Alias]] and [[Gamma#Head|Show]].\n",
            "# 深度学习 😊\n\n⟦HUMAN⟧ 保留中文。[[注意力]]\n",
            "# عنوان\n\n⟦HUMAN⟧ نص عربي يجب أن يبقى.\n",
            "⟦HUMAN⟧\n> [!note] Outer\n> > [!warning] Inner\n> > nested [[Inner Link]]\n>\n",
            "⟦HUMAN⟧ before\n```latex\n$x <!-- cortex:managed:start v1 --> y$\n<!-- cortex:managed:end -->\n```\nafter fence [[Visible]]\n",
            "⟦HUMAN⟧\n```dataviewjs\nconst x = \"[[Hidden Link]]\";\n```\n[[Shown Link]]\n",
            "⟦HUMAN⟧\n| a | b |\n|---|---|\n| [[Cell]] | 1 |\n\n$$E = mc^2$$\n",
        ];
        let zones = [
            None,
            Some("previous managed block\n"),
            Some("```\n<!-- cortex:managed:end -->\n```\nstill managed\n"),
        ];
        let mut out = Vec::new();
        for front in fronts {
            for body in bodies {
                for zone in zones {
                    for crlf in [false, true] {
                        for bom in [false, true] {
                            out.push(compose_case(front, body, zone, crlf, bom));
                        }
                    }
                }
            }
        }
        out.push(compose_case(
            "",
            &format!(
                "<!-- cortex:managed:start but not real {}\n⟦HUMAN⟧\n",
                "x".repeat(80)
            ),
            None,
            false,
            false,
        ));
        out.push(compose_case(
            "---\ntitle: CRLF human\n---\n",
            "line one ⟦HUMAN⟧\r\nline two\n",
            Some("old\n"),
            true,
            true,
        ));
        out
    }

    fn compose_case(front: &str, body: &str, zone: Option<&str>, crlf: bool, bom: bool) -> String {
        let mut file = String::new();
        file.push_str(front);
        file.push_str(body);
        if let Some(zone2) = zone {
            file.push_str(MANAGED_START);
            file.push('\n');
            file.push_str(zone2);
            if !zone2.ends_with('\n') {
                file.push('\n');
            }
            file.push_str(MANAGED_END);
            file.push('\n');
        }
        if crlf {
            file = file.replace('\n', "\r\n");
        }
        if bom {
            file.insert(0, '\u{feff}');
        }
        file
    }

    fn adversarial_may_refuse() -> Vec<String> {
        vec![
            "<!-- cortex:managed:start v1 -->\nhuman after unclosed\n⟦HUMAN⟧\n".into(),
            "prose\n<!-- cortex:managed:start -->\nno end ⟦HUMAN⟧\n".into(),
            "```\n[[x]]\n⟦HUMAN⟧\n".into(),
            "~~~\nnot closed ⟦HUMAN⟧\n".into(),
            "<!-- cortex:managed:end -->\nbefore any start ⟦HUMAN⟧\n".into(),
            format!("---\n{}\n---\n⟦HUMAN⟧\n", ": ["),
        ]
    }
}
