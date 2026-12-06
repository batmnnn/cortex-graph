//! JSON Canvas 1.0 generator (PRD §6.4 and Appendix B).
//!
//! Session maps and learning paths are plain `.canvas` files Obsidian opens
//! natively. Vault-backed concepts are `file` nodes; frontier and radar
//! concepts (and anything without a vault path) are `text` nodes. Colors follow
//! the JSON Canvas palette:
//!
//! - `"4"` green — mastered
//! - `"5"` blue — promoted
//! - `"3"` yellow — frontier / radar
//! - `"6"` purple — project
//!
//! Coordinates are a non-overlapping layered grid. A group frame surrounds the
//! map; multi-domain sessions also get one frame per `domain_tag`.

use crate::error::{CortexError, CortexResult};
use crate::types::{
    EdgeRecord, LifecycleState, MasteryState, NodeRecord, NodeType, WorkSessionRecord,
};
use chrono::{TimeZone, Utc};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Component, Path, PathBuf};

const NODE_W: i64 = 280;
const FILE_H: i64 = 120;
const TEXT_H: i64 = 140;
const COL_STRIDE: i64 = NODE_W + 80;
const ROW_STRIDE: i64 = TEXT_H + 48;
const DOMAIN_PAD: i64 = 28;
const OUTER_PAD_SINGLE: i64 = 40;
const OUTER_PAD_MULTI: i64 = 64;
const BAND_GAP: i64 = DOMAIN_PAD * 2 + 32;

#[derive(Debug, Clone, Copy)]
struct Rect {
    x: i64,
    y: i64,
    w: i64,
    h: i64,
}

#[derive(Debug, Clone)]
struct Placement {
    node_id: String,
    rect: Rect,
    domain: String,
}

#[derive(Debug, Serialize)]
struct CanvasDocument {
    nodes: Vec<CanvasNode>,
    edges: Vec<CanvasEdge>,
}

#[derive(Debug, Serialize)]
struct CanvasNode {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    x: i64,
    y: i64,
    width: i64,
    height: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
}

#[derive(Debug, Serialize)]
struct CanvasEdge {
    id: String,
    #[serde(rename = "fromNode")]
    from_node: String,
    #[serde(rename = "fromSide")]
    from_side: String,
    #[serde(rename = "toNode")]
    to_node: String,
    #[serde(rename = "toSide")]
    to_side: String,
    label: String,
}

/// Session map: group container, file/text cards, labeled directed edges.
///
/// `nodes` are the concepts active in the session. Edges whose endpoints are
/// both present are drawn from source to target with `relation_type` as the
/// label. Layout is layered inside per-domain bands so boxes never overlap.
pub fn generate_session_canvas(
    session: &WorkSessionRecord,
    nodes: &[NodeRecord],
    edges: &[EdgeRecord],
) -> CortexResult<String> {
    let nodes = dedupe_nodes(nodes);
    let placements = layout_banded(&nodes, edges);
    let label = session_label(session);
    serialize_canvas("grp-session", &label, &nodes, &placements, edges, true)
}

/// Left-to-right prerequisite study canvas.
///
/// `path_nodes` is ordered from the mastered anchor (index 0) to the target
/// concept (last index). Cards step along +x with a constant y. Directed edges
/// carry `relation_type` labels.
pub fn generate_learning_path_canvas(
    target_name: &str,
    path_nodes: &[NodeRecord],
    edges: &[EdgeRecord],
) -> CortexResult<String> {
    let nodes = dedupe_nodes(path_nodes);
    let anchor = nodes
        .first()
        .map(|node| node.display_name.as_str())
        .unwrap_or("Anchor");
    let label = format!("Learning Path: {anchor} → {target_name}");
    let placements = layout_row(&nodes);
    serialize_canvas(
        "grp-learning-path",
        &label,
        &nodes,
        &placements,
        edges,
        false,
    )
}

/// Atomically write `canvas_json` under `vault_root` at a vault-relative path.
///
/// `..` segments and absolute paths are rejected so a canvas cannot escape the
/// vault. Parent directories are created. The bytes hit disk via the same
/// temp-file + fsync + rename path as Markdown notes.
pub fn write_canvas_file(
    vault_root: &Path,
    rel_path: &str,
    canvas_json: &str,
) -> CortexResult<PathBuf> {
    let path = safe_vault_join(vault_root, rel_path)?;
    let value: Value = serde_json::from_str(canvas_json)?;
    let has_nodes = value.get("nodes").and_then(Value::as_array).is_some();
    let has_edges = value.get("edges").and_then(Value::as_array).is_some();
    if !has_nodes || !has_edges {
        return Err(CortexError::InvalidInput(
            "canvas JSON must contain nodes and edges arrays".into(),
        ));
    }
    super::markdown::atomic_write_file(&path, canvas_json)?;
    Ok(path)
}

fn serialize_canvas(
    group_id: &str,
    label: &str,
    nodes: &[NodeRecord],
    placements: &[Placement],
    edges: &[EdgeRecord],
    domain_groups: bool,
) -> CortexResult<String> {
    let by_id: HashMap<&str, &NodeRecord> = nodes
        .iter()
        .map(|node| (node.node_id.as_str(), node))
        .collect();
    let mut canvas_nodes = Vec::new();
    let mut built: Vec<Built> = Vec::new();

    if placements.is_empty() {
        canvas_nodes.push(group_node(
            group_id,
            label,
            Rect {
                x: -40,
                y: -40,
                w: 520,
                h: 280,
            },
        ));
    } else {
        let content_rects: Vec<Rect> = placements.iter().map(|p| p.rect).collect();
        let domains: BTreeMap<&str, Vec<&Placement>> = {
            let mut map: BTreeMap<&str, Vec<&Placement>> = BTreeMap::new();
            for placement in placements {
                map.entry(placement.domain.as_str())
                    .or_default()
                    .push(placement);
            }
            map
        };
        let multi = domain_groups && domains.len() >= 2;
        let outer_pad = if multi {
            OUTER_PAD_MULTI
        } else {
            OUTER_PAD_SINGLE
        };
        canvas_nodes.push(group_node(
            group_id,
            label,
            bounds(&content_rects, outer_pad),
        ));
        if multi {
            for (index, (domain, members)) in domains.iter().enumerate() {
                let rects: Vec<Rect> = members.iter().map(|p| p.rect).collect();
                let id = format!("grp-domain-{}-{index}", domain_slug(domain));
                canvas_nodes.push(group_node(&id, domain, bounds(&rects, DOMAIN_PAD)));
            }
        }
        for placement in placements {
            let Some(record) = by_id.get(placement.node_id.as_str()) else {
                continue;
            };
            let canvas_id = canvas_node_id(&record.node_id);
            let text_node = is_text_node(record);
            canvas_nodes.push(CanvasNode {
                id: canvas_id.clone(),
                kind: if text_node { "text" } else { "file" }.to_string(),
                file: if text_node {
                    None
                } else {
                    record.vault_rel_path.clone()
                },
                text: if text_node {
                    Some(text_body(record))
                } else {
                    None
                },
                x: placement.rect.x,
                y: placement.rect.y,
                width: placement.rect.w,
                height: placement.rect.h,
                color: Some(canvas_color(record).to_string()),
                label: None,
            });
            built.push(Built {
                canvas_id,
                node_id: record.node_id.clone(),
                rect: placement.rect,
            });
        }
    }

    let canvas_edges = build_edges(&built, edges);
    let doc = CanvasDocument {
        nodes: canvas_nodes,
        edges: canvas_edges,
    };
    let mut json = serde_json::to_string_pretty(&doc)?;
    if !json.ends_with('\n') {
        json.push('\n');
    }
    Ok(json)
}

struct Built {
    canvas_id: String,
    node_id: String,
    rect: Rect,
}

fn build_edges(built: &[Built], edges: &[EdgeRecord]) -> Vec<CanvasEdge> {
    let lookup: HashMap<&str, (&str, Rect)> = built
        .iter()
        .map(|item| (item.node_id.as_str(), (item.canvas_id.as_str(), item.rect)))
        .collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (index, edge) in edges.iter().enumerate() {
        if edge.source_node_id == edge.target_node_id {
            continue;
        }
        let Some(&(from_id, from_rect)) = lookup.get(edge.source_node_id.as_str()) else {
            continue;
        };
        let Some(&(to_id, to_rect)) = lookup.get(edge.target_node_id.as_str()) else {
            continue;
        };
        let (from_side, to_side) = anchor_sides(from_rect, to_rect);
        let mut edge_id = if edge.edge_id.is_empty() {
            format!("e{index}")
        } else {
            format!("e-{}", edge.edge_id)
        };
        if !seen.insert(edge_id.clone()) {
            edge_id = format!("{edge_id}-{index}");
        }
        out.push(CanvasEdge {
            id: edge_id,
            from_node: from_id.to_string(),
            from_side: from_side.to_string(),
            to_node: to_id.to_string(),
            to_side: to_side.to_string(),
            label: edge.relation_type.as_str().to_string(),
        });
    }
    out
}

fn group_node(id: &str, label: &str, rect: Rect) -> CanvasNode {
    CanvasNode {
        id: id.to_string(),
        kind: "group".to_string(),
        file: None,
        text: None,
        x: rect.x,
        y: rect.y,
        width: rect.w,
        height: rect.h,
        color: None,
        label: Some(label.to_string()),
    }
}

fn layout_banded(nodes: &[NodeRecord], edges: &[EdgeRecord]) -> Vec<Placement> {
    let mut by_domain: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, node) in nodes.iter().enumerate() {
        let domain = node
            .domain_tag
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("General")
            .to_string();
        by_domain.entry(domain).or_default().push(index);
    }

    let mut placements = Vec::with_capacity(nodes.len());
    let mut y_origin = 0i64;
    for (domain, idxs) in by_domain {
        let subset: Vec<&NodeRecord> = idxs.iter().map(|&index| &nodes[index]).collect();
        let layers = assign_layers(&subset, edges);
        let mut columns: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &index in &idxs {
            let layer = layers.get(&nodes[index].node_id).copied().unwrap_or(0);
            columns.entry(layer).or_default().push(index);
        }
        let mut band_bottom = y_origin;
        for (col, (_layer, mut members)) in columns.into_iter().enumerate() {
            members.sort_by(|&left, &right| {
                nodes[left]
                    .display_name
                    .cmp(&nodes[right].display_name)
                    .then(nodes[left].node_id.cmp(&nodes[right].node_id))
            });
            for (row, index) in members.into_iter().enumerate() {
                let rect = Rect {
                    x: col as i64 * COL_STRIDE,
                    y: y_origin + row as i64 * ROW_STRIDE,
                    w: NODE_W,
                    h: node_height(&nodes[index]),
                };
                band_bottom = band_bottom.max(rect.y + rect.h);
                placements.push(Placement {
                    node_id: nodes[index].node_id.clone(),
                    rect,
                    domain: domain.clone(),
                });
            }
        }
        y_origin = if band_bottom == y_origin {
            y_origin + ROW_STRIDE
        } else {
            band_bottom + BAND_GAP
        };
    }
    placements
}

fn layout_row(nodes: &[NodeRecord]) -> Vec<Placement> {
    nodes
        .iter()
        .enumerate()
        .map(|(index, node)| Placement {
            node_id: node.node_id.clone(),
            rect: Rect {
                x: index as i64 * COL_STRIDE,
                y: 0,
                w: NODE_W,
                h: node_height(node),
            },
            domain: node
                .domain_tag
                .clone()
                .unwrap_or_else(|| "General".to_string()),
        })
        .collect()
}

fn assign_layers(nodes: &[&NodeRecord], edges: &[EdgeRecord]) -> HashMap<String, usize> {
    let ids: HashSet<&str> = nodes.iter().map(|node| node.node_id.as_str()).collect();
    let mut outgoing: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut indeg: HashMap<&str, usize> = HashMap::new();
    for node in nodes {
        outgoing.entry(node.node_id.as_str()).or_default();
        indeg.entry(node.node_id.as_str()).or_insert(0);
    }
    for edge in edges {
        if edge.source_node_id == edge.target_node_id {
            continue;
        }
        let src = edge.source_node_id.as_str();
        let dst = edge.target_node_id.as_str();
        if ids.contains(src) && ids.contains(dst) {
            outgoing.entry(src).or_default().push(dst);
            *indeg.entry(dst).or_insert(0) += 1;
        }
    }

    let mut layer: HashMap<String, usize> = HashMap::new();
    let mut remaining = indeg.clone();
    let mut ready: Vec<&str> = indeg
        .iter()
        .filter(|(_, degree)| **degree == 0)
        .map(|(id, _)| *id)
        .collect();
    ready.sort_unstable();
    let mut queue: VecDeque<&str> = ready.into();
    let mut queued: HashSet<&str> = queue.iter().copied().collect();
    for id in &queued {
        layer.insert((*id).to_string(), 0);
    }

    while let Some(id) = queue.pop_front() {
        let base = layer.get(id).copied().unwrap_or(0);
        let targets = outgoing.get(id).cloned().unwrap_or_default();
        for target in targets {
            let next = base + 1;
            layer
                .entry(target.to_string())
                .and_modify(|value| *value = (*value).max(next))
                .or_insert(next);
            if let Some(degree) = remaining.get_mut(target) {
                *degree = degree.saturating_sub(1);
                if *degree == 0 && queued.insert(target) {
                    queue.push_back(target);
                }
            }
        }
    }
    for node in nodes {
        layer.entry(node.node_id.clone()).or_insert(0);
    }
    layer
}

fn bounds(rects: &[Rect], pad: i64) -> Rect {
    let min_x = rects.iter().map(|rect| rect.x).min().unwrap_or(0) - pad;
    let min_y = rects.iter().map(|rect| rect.y).min().unwrap_or(0) - pad;
    let max_x = rects
        .iter()
        .map(|rect| rect.x + rect.w)
        .max()
        .unwrap_or(pad)
        + pad;
    let max_y = rects
        .iter()
        .map(|rect| rect.y + rect.h)
        .max()
        .unwrap_or(pad)
        + pad;
    Rect {
        x: min_x,
        y: min_y,
        w: (max_x - min_x).max(1),
        h: (max_y - min_y).max(1),
    }
}

fn anchor_sides(from: Rect, to: Rect) -> (&'static str, &'static str) {
    let dx = (to.x + to.w / 2) - (from.x + from.w / 2);
    let dy = (to.y + to.h / 2) - (from.y + from.h / 2);
    if dx.abs() >= dy.abs() {
        if dx >= 0 {
            ("right", "left")
        } else {
            ("left", "right")
        }
    } else if dy >= 0 {
        ("bottom", "top")
    } else {
        ("top", "bottom")
    }
}

fn dedupe_nodes(nodes: &[NodeRecord]) -> Vec<NodeRecord> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for node in nodes {
        if seen.insert(node.node_id.clone()) {
            out.push(node.clone());
        }
    }
    out
}

fn is_text_node(node: &NodeRecord) -> bool {
    match node.lifecycle_state {
        LifecycleState::Frontier | LifecycleState::Radar => true,
        _ => node
            .vault_rel_path
            .as_ref()
            .map(|path| path.trim().is_empty())
            .unwrap_or(true),
    }
}

fn node_height(node: &NodeRecord) -> i64 {
    if is_text_node(node) {
        TEXT_H
    } else {
        FILE_H
    }
}

/// Project wins over mastery, mastery wins over lifecycle.
fn canvas_color(node: &NodeRecord) -> &'static str {
    if node.node_type == NodeType::Project {
        return "6";
    }
    if node.mastery_state == MasteryState::Mastered {
        return "4";
    }
    match node.lifecycle_state {
        LifecycleState::Frontier | LifecycleState::Radar => "3",
        LifecycleState::Promoted => "5",
        LifecycleState::Archived | LifecycleState::Suppressed => "3",
    }
}

fn text_body(node: &NodeRecord) -> String {
    let summary = node.summary_short.as_deref().unwrap_or("").trim();
    match node.lifecycle_state {
        LifecycleState::Frontier => {
            if summary.is_empty() {
                format!("**Missing Prerequisite (Frontier)**\n{}", node.display_name)
            } else {
                format!(
                    "**Missing Prerequisite (Frontier)**\n{} — {summary}",
                    node.display_name
                )
            }
        }
        LifecycleState::Radar => {
            if summary.is_empty() {
                format!("**Radar**\n{}", node.display_name)
            } else {
                format!("**Radar**\n{} — {summary}", node.display_name)
            }
        }
        _ => {
            if summary.is_empty() {
                format!("**{}**", node.display_name)
            } else {
                format!("**{}**\n{summary}", node.display_name)
            }
        }
    }
}

fn canvas_node_id(node_id: &str) -> String {
    if node_id.is_empty() {
        "n-empty".to_string()
    } else {
        format!("n-{node_id}")
    }
}

fn domain_slug(domain: &str) -> String {
    let mut out = String::new();
    for ch in domain.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "general".to_string()
    } else {
        trimmed.to_string()
    }
}

fn session_label(session: &WorkSessionRecord) -> String {
    let topic = session
        .inferred_topic
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("Deep Work");
    format!("Session: {topic} ({})", format_utc_date(session.started_at))
}

fn format_utc_date(ms: i64) -> String {
    Utc.timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".to_string())
}

fn safe_vault_join(vault_root: &Path, rel_path: &str) -> CortexResult<PathBuf> {
    if rel_path.trim().is_empty() || rel_path.contains('\0') {
        return Err(CortexError::InvalidInput(
            "canvas path must be a non-empty vault-relative path".into(),
        ));
    }
    let rel = Path::new(rel_path);
    if rel.is_absolute() {
        return Err(CortexError::InvalidInput(
            "canvas path must be vault-relative".into(),
        ));
    }
    if rel
        .components()
        .any(|component| matches!(component, Component::ParentDir | Component::Prefix(_)))
    {
        return Err(CortexError::InvalidInput(
            "canvas path escapes the vault".into(),
        ));
    }
    Ok(vault_root.join(rel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::CortexError;
    use crate::types::{EdgeProvenance, LifecycleState, MasteryState, NodeType, RelationType};
    use serde_json::Value;

    fn edge(id: &str, src: &str, dst: &str, rel: RelationType) -> EdgeRecord {
        EdgeRecord {
            edge_id: id.to_string(),
            source_node_id: src.to_string(),
            target_node_id: dst.to_string(),
            relation_type: rel,
            weight: 1.0,
            confidence: 0.9,
            provenance: EdgeProvenance::FrontierAi,
            rationale: Some("linked".into()),
            co_occurrence_count: 2,
            first_seen_at: 0,
            last_seen_at: 0,
        }
    }

    fn session() -> WorkSessionRecord {
        WorkSessionRecord {
            session_id: "sess-1".into(),
            inferred_topic: Some("Speculative Decoding".into()),
            primary_project_id: None,
            started_at: 1_765_099_200_000,
            ended_at: Some(1_765_099_800_000),
            total_active_sec: 600,
            canvas_rel_path: None,
        }
    }

    fn sample_nodes() -> Vec<NodeRecord> {
        let mut promoted = super::super::test_fixtures::node("a", "Alpha", NodeType::Concept);
        promoted.domain_tag = Some("ml".into());
        promoted.lifecycle_state = LifecycleState::Promoted;
        promoted.mastery_state = MasteryState::Learning;
        promoted.vault_rel_path = Some("Concepts/Alpha.md".into());

        let mut frontier =
            super::super::test_fixtures::node("b", "Importance Sampling", NodeType::Concept);
        frontier.domain_tag = Some("systems".into());
        frontier.lifecycle_state = LifecycleState::Frontier;
        frontier.mastery_state = MasteryState::Unseen;
        frontier.summary_short = Some("Density-ratio estimator.".into());
        frontier.vault_rel_path = None;

        let mut project =
            super::super::test_fixtures::node("c", "kv-cache-engine", NodeType::Project);
        project.domain_tag = Some("ml".into());
        project.lifecycle_state = LifecycleState::Promoted;
        project.mastery_state = MasteryState::Mastered;
        project.vault_rel_path = Some("Projects/kv-cache-engine.md".into());

        let mut mastered =
            super::super::test_fixtures::node("d", "LLM Sampling Strategies", NodeType::VaultNote);
        mastered.domain_tag = Some("ml".into());
        mastered.lifecycle_state = LifecycleState::Promoted;
        mastered.mastery_state = MasteryState::Mastered;
        mastered.vault_rel_path = Some("Notes/LLM Sampling Strategies.md".into());

        let mut radar = super::super::test_fixtures::node("e", "Shadow Term", NodeType::Concept);
        radar.domain_tag = Some("systems".into());
        radar.lifecycle_state = LifecycleState::Radar;
        radar.vault_rel_path = Some("Concepts/Shadow Term.md".into());

        vec![promoted, frontier, project, mastered, radar]
    }

    #[test]
    fn session_canvas_matches_json_canvas_contract() {
        let nodes = sample_nodes();
        let edges = vec![
            edge("e-applied", "a", "c", RelationType::AppliedIn),
            edge("e-pre", "b", "a", RelationType::PrerequisiteOf),
            edge("e-bridge", "a", "d", RelationType::BridgesVault),
            edge("e-self", "a", "a", RelationType::CoOccurredWith),
            edge("e-missing", "a", "nope", RelationType::Extends),
        ];
        let json = generate_session_canvas(&session(), &nodes, &edges).unwrap();
        let again = generate_session_canvas(&session(), &nodes, &edges).unwrap();
        assert_eq!(json, again, "layout must be deterministic");

        let value: Value = serde_json::from_str(&json).unwrap();
        let canvas_nodes = value["nodes"].as_array().unwrap();
        let canvas_edges = value["edges"].as_array().unwrap();
        assert!(canvas_nodes.iter().any(|node| node["type"] == "group"));
        let session_group = canvas_nodes
            .iter()
            .find(|node| node["id"] == "grp-session")
            .expect("session group");
        assert!(session_group["label"]
            .as_str()
            .unwrap()
            .contains("Speculative Decoding"));
        assert!(session_group["label"]
            .as_str()
            .unwrap()
            .contains("Session:"));

        let content: Vec<&Value> = canvas_nodes
            .iter()
            .filter(|node| node["type"] != "group")
            .collect();
        assert_eq!(content.len(), 5);
        assert_node(&content, "n-a", "file", "5", Some("Concepts/Alpha.md"));
        assert_node(&content, "n-b", "text", "3", None);
        assert_node(
            &content,
            "n-c",
            "file",
            "6",
            Some("Projects/kv-cache-engine.md"),
        );
        assert_node(
            &content,
            "n-d",
            "file",
            "4",
            Some("Notes/LLM Sampling Strategies.md"),
        );
        assert_node(&content, "n-e", "text", "3", None);
        let frontier_text = content.iter().find(|node| node["id"] == "n-b").unwrap()["text"]
            .as_str()
            .unwrap();
        assert!(frontier_text.contains("Missing Prerequisite (Frontier)"));
        assert!(frontier_text.contains("Importance Sampling"));

        assert_no_overlap(&content);
        let domain_groups: Vec<&Value> = canvas_nodes
            .iter()
            .filter(|node| {
                node["type"] == "group" && node["id"].as_str().unwrap().starts_with("grp-domain-")
            })
            .collect();
        assert!(domain_groups.len() >= 2);
        assert_no_overlap(&domain_groups);
        for node in &content {
            assert!(
                contains_rect(session_group, node),
                "content escapes session group"
            );
        }
        for group in &domain_groups {
            assert!(
                contains_rect(session_group, group),
                "domain group escapes session group"
            );
        }

        let labels: Vec<&str> = canvas_edges
            .iter()
            .map(|edge| edge["label"].as_str().unwrap())
            .collect();
        assert!(labels.contains(&"applied_in"));
        assert!(labels.contains(&"prerequisite_of"));
        assert!(labels.contains(&"bridges_vault"));
        assert!(!labels.iter().any(|label| *label == "extends"));
        assert_eq!(canvas_edges.len(), 3);
        for edge in canvas_edges {
            for side in ["fromSide", "toSide"] {
                let value = edge[side].as_str().unwrap();
                assert!(matches!(value, "top" | "right" | "bottom" | "left"));
            }
        }
    }

    #[test]
    fn learning_path_is_left_to_right() {
        let mut anchor =
            super::super::test_fixtures::node("anc", "LLM Sampling Strategies", NodeType::Concept);
        anchor.mastery_state = MasteryState::Mastered;
        anchor.lifecycle_state = LifecycleState::Promoted;
        anchor.vault_rel_path = Some("Notes/LLM Sampling Strategies.md".into());

        let mut mid =
            super::super::test_fixtures::node("mid", "Importance Sampling", NodeType::Concept);
        mid.mastery_state = MasteryState::Learning;
        mid.lifecycle_state = LifecycleState::Promoted;
        mid.vault_rel_path = Some("Concepts/Importance Sampling.md".into());

        let mut target = super::super::test_fixtures::node(
            "tgt",
            "Modified Rejection Sampling",
            NodeType::Algorithm,
        );
        target.mastery_state = MasteryState::Unseen;
        target.lifecycle_state = LifecycleState::Frontier;
        target.vault_rel_path = None;

        let edges = vec![
            edge("p1", "anc", "mid", RelationType::PrerequisiteOf),
            edge("p2", "mid", "tgt", RelationType::PrerequisiteOf),
        ];
        let path = vec![anchor, mid, target];
        let json =
            generate_learning_path_canvas("Modified Rejection Sampling", &path, &edges).unwrap();
        let value: Value = serde_json::from_str(&json).unwrap();
        let nodes = value["nodes"].as_array().unwrap();
        let group = nodes
            .iter()
            .find(|node| node["id"] == "grp-learning-path")
            .unwrap();
        assert!(group["label"]
            .as_str()
            .unwrap()
            .contains("LLM Sampling Strategies"));
        assert!(group["label"]
            .as_str()
            .unwrap()
            .contains("Modified Rejection Sampling"));

        let mut cards: Vec<&Value> = nodes
            .iter()
            .filter(|node| node["type"] != "group")
            .collect();
        cards.sort_by_key(|node| node["x"].as_i64().unwrap());
        assert_eq!(cards.len(), 3);
        assert!(cards[0]["x"].as_i64().unwrap() < cards[1]["x"].as_i64().unwrap());
        assert!(cards[1]["x"].as_i64().unwrap() < cards[2]["x"].as_i64().unwrap());
        assert_eq!(cards[0]["y"], cards[1]["y"]);
        assert_eq!(cards[1]["y"], cards[2]["y"]);
        assert_eq!(cards[0]["id"], "n-anc");
        assert_eq!(cards[0]["color"], "4");
        assert_eq!(cards[0]["type"], "file");
        assert_eq!(cards[1]["color"], "5");
        assert_eq!(cards[2]["type"], "text");
        assert_eq!(cards[2]["color"], "3");
        assert_no_overlap(&cards);

        let canvas_edges = value["edges"].as_array().unwrap();
        assert_eq!(canvas_edges.len(), 2);
        for edge in canvas_edges {
            assert_eq!(edge["label"], "prerequisite_of");
            assert_eq!(edge["fromSide"], "right");
            assert_eq!(edge["toSide"], "left");
        }
    }

    #[test]
    fn empty_session_is_valid_canvas() {
        let json = generate_session_canvas(&session(), &[], &[]).unwrap();
        let value: Value = serde_json::from_str(&json).unwrap();
        assert!(value["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["type"] == "group"));
        assert!(value["edges"].as_array().unwrap().is_empty());
    }

    #[test]
    fn write_canvas_file_and_reject_escape() {
        let dir = tempfile::tempdir().unwrap();
        let json = generate_session_canvas(&session(), &sample_nodes(), &[]).unwrap();
        let written = write_canvas_file(
            dir.path(),
            "Cortex/Canvases/2026-12-07 Session Map.canvas",
            &json,
        )
        .unwrap();
        assert!(written.ends_with("2026-12-07 Session Map.canvas"));
        let disk = std::fs::read_to_string(&written).unwrap();
        let _: Value = serde_json::from_str(&disk).unwrap();

        let err = write_canvas_file(dir.path(), "../escape.canvas", &json).unwrap_err();
        assert!(matches!(err, CortexError::InvalidInput(_)));
        let err = write_canvas_file(dir.path(), "/tmp/absolute.canvas", &json).unwrap_err();
        assert!(matches!(err, CortexError::InvalidInput(_)));
        let err = write_canvas_file(dir.path(), "", &json).unwrap_err();
        assert!(matches!(err, CortexError::InvalidInput(_)));
    }

    fn assert_node(nodes: &[&Value], id: &str, kind: &str, color: &str, file: Option<&str>) {
        let node = nodes
            .iter()
            .find(|node| node["id"] == id)
            .unwrap_or_else(|| panic!("missing {id}"));
        assert_eq!(node["type"], kind, "{id}");
        assert_eq!(node["color"], color, "{id}");
        if let Some(expected) = file {
            assert_eq!(node["file"], expected, "{id}");
        } else {
            assert!(node.get("file").is_none() || node["file"].is_null(), "{id}");
            assert!(node["text"].as_str().unwrap().len() > 0);
        }
        assert!(node["width"].as_i64().unwrap() > 0);
        assert!(node["height"].as_i64().unwrap() > 0);
    }

    fn assert_no_overlap(nodes: &[&Value]) {
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                assert!(
                    !rects_overlap(nodes[i], nodes[j]),
                    "overlap between {} and {}",
                    nodes[i]["id"],
                    nodes[j]["id"]
                );
            }
        }
    }

    fn rects_overlap(left: &Value, right: &Value) -> bool {
        let (ax, ay, aw, ah) = rect_of(left);
        let (bx, by, bw, bh) = rect_of(right);
        ax < bx + bw && ax + aw > bx && ay < by + bh && ay + ah > by
    }

    fn contains_rect(outer: &Value, inner: &Value) -> bool {
        let (ox, oy, ow, oh) = rect_of(outer);
        let (ix, iy, iw, ih) = rect_of(inner);
        ix >= ox && iy >= oy && ix + iw <= ox + ow && iy + ih <= oy + oh
    }

    fn rect_of(node: &Value) -> (i64, i64, i64, i64) {
        (
            node["x"].as_i64().unwrap(),
            node["y"].as_i64().unwrap(),
            node["width"].as_i64().unwrap(),
            node["height"].as_i64().unwrap(),
        )
    }
}
