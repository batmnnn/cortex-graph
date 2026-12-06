//! Continuous Graph Intelligence for the Knowledge Graph Base.
//!
//! Pure algorithms over [`NodeRecord`] slices, [`EdgeRecord`] slices, and
//! embeddings. Nothing here touches the network or mutates the caller's graph.
//!
//! Wire this module from the crate root with `pub mod graph_intel;`.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

use crate::types::{
    BridgeOpportunity, EdgeRecord, KnowledgeDebtItem, LifecycleState, MasteryState, NodeRecord,
    RelationType,
};

// ============================================================================
// THRESHOLDS
// ============================================================================

/// Mastered-subgraph membership: `mastery_score` at or above this value.
pub const MASTERY_SCORE_THRESHOLD: f64 = 0.70;

/// Vault distance returned when the mastered subgraph has no usable embedding.
pub const COLD_START_VAULT_DISTANCE: f64 = 0.85;

/// Cold-start vault distance when the candidate's domain is already familiar.
pub const FAMILIAR_DOMAIN_VAULT_DISTANCE: f64 = 0.40;

/// Recall probability below which a studied node is fading.
pub const RECALL_FADING_THRESHOLD: f64 = 0.45;

/// Stability multiplier applied when a concept is used in real work.
pub const APPLIED_STABILITY_MULTIPLIER: f64 = 2.5;

/// Additive mastery-score boost on `applied_in_ide` / `human_note_edit`.
pub const APPLIED_SCORE_DELTA: f64 = 0.15;

/// Cap on the boosted score so only `mark_mastered` reaches 0.95.
pub const APPLIED_SCORE_CAP: f64 = 0.90;

/// Floor (days) on stability after `mark_mastered`. Higher values are kept.
pub const MASTERED_MIN_STABILITY_DAYS: f64 = 60.0;

/// Score written by `mark_mastered`.
pub const MASTERED_SCORE: f64 = 0.95;

/// Schema default half-life, used when a stored stability is non-finite.
pub const DEFAULT_STABILITY_DAYS: f64 = 7.0;

/// Minimum sightings before a node counts as knowledge debt.
pub const KNOWLEDGE_DEBT_MIN_SIGHTINGS: i64 = 3;

/// Sightings at or above this are described as high debt.
pub const KNOWLEDGE_DEBT_HIGH_SIGHTINGS: i64 = 5;

/// Debt requires the term to have shown up in at least this many apps.
pub const KNOWLEDGE_DEBT_MIN_APPS: i64 = 2;

/// Shadow-radar TTL when the caller does not pass one.
pub const RADAR_GC_DEFAULT_TTL_DAYS: i64 = 30;

/// Radar nodes at or above this PIG score are kept.
pub const RADAR_GC_MAX_PIG: f64 = 0.50;

/// Radar nodes with more sightings than this are kept.
pub const RADAR_GC_MAX_SIGHTINGS: i64 = 1;

/// Milliseconds in a day. Age math uses this exact constant.
pub const MS_PER_DAY: i64 = 86_400_000;

// ============================================================================
// PERSONAL LEXICAL HORIZON
// ============================================================================

/// A node belongs to the mastered subgraph when it is marked mastered or its
/// continuous score has crossed [`MASTERY_SCORE_THRESHOLD`].
pub fn is_in_mastered_subgraph(node: &NodeRecord) -> bool {
    node.mastery_state == MasteryState::Mastered || node.mastery_score >= MASTERY_SCORE_THRESHOLD
}

/// Cosine similarity in `[-1, 1]`.
///
/// Returns `None` when the vectors differ in length, are empty, or either has
/// a zero (or non-finite) norm.
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> Option<f64> {
    if a.is_empty() || a.len() != b.len() {
        return None;
    }
    let mut dot = 0.0f64;
    let mut norm_a = 0.0f64;
    let mut norm_b = 0.0f64;
    for i in 0..a.len() {
        let x = a[i] as f64;
        let y = b[i] as f64;
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        dot += x * y;
        norm_a += x * x;
        norm_b += y * y;
    }
    if norm_a <= f64::EPSILON || norm_b <= f64::EPSILON {
        return None;
    }
    let cosine = dot / (norm_a.sqrt() * norm_b.sqrt());
    if cosine.is_finite() {
        Some(cosine.clamp(-1.0, 1.0))
    } else {
        None
    }
}

/// Cold-start vault distance.
///
/// Unknown domains use [`COLD_START_VAULT_DISTANCE`] (0.85). A candidate whose
/// domain was declared familiar during onboarding uses
/// [`FAMILIAR_DOMAIN_VAULT_DISTANCE`] so intro material in a known field is
/// less novel.
pub fn cold_start_vault_baseline(candidate_domain: Option<&str>, familiar_domains: &[&str]) -> f64 {
    if let Some(domain) = candidate_domain.map(str::trim).filter(|d| !d.is_empty()) {
        let familiar = familiar_domains.iter().any(|known| {
            let known = known.trim();
            !known.is_empty() && known.eq_ignore_ascii_case(domain)
        });
        if familiar {
            return FAMILIAR_DOMAIN_VAULT_DISTANCE;
        }
    }
    COLD_START_VAULT_DISTANCE
}

/// Personal lexical horizon.
///
/// `D_vault(c) = 1 - max_{v in M}(cosine(e_c, e_v) * mastery_score(v))`,
/// clamped to `[0, 1]`. `M` is the mastered subgraph. Embeddings are keyed by
/// `node_id`. Nodes without a usable embedding are skipped. When no mastered
/// vector can be compared, the cold-start baseline `0.85` is returned.
pub fn compute_vault_distance(
    candidate_embedding: &[f32],
    nodes: &[NodeRecord],
    embeddings: &HashMap<String, Vec<f32>>,
) -> f64 {
    compute_vault_distance_with_context(candidate_embedding, None, nodes, embeddings, &[])
}

/// [`compute_vault_distance`] with an explicit domain-aware cold-start baseline.
///
/// The familiar-domain baseline is used only when the mastered subgraph is
/// empty (or none of its embeddings can be compared). A non-empty mastered
/// subgraph always uses the weighted-cosine formula.
pub fn compute_vault_distance_with_context(
    candidate_embedding: &[f32],
    candidate_domain: Option<&str>,
    nodes: &[NodeRecord],
    embeddings: &HashMap<String, Vec<f32>>,
    familiar_domains: &[&str],
) -> f64 {
    let mut best: Option<f64> = None;
    for node in nodes {
        if !is_in_mastered_subgraph(node) {
            continue;
        }
        let Some(embedding) = embeddings.get(&node.node_id) else {
            continue;
        };
        let Some(cosine) = cosine_similarity(candidate_embedding, embedding) else {
            continue;
        };
        let weighted = cosine * node.mastery_score;
        if !weighted.is_finite() {
            continue;
        }
        best = Some(match best {
            Some(current) => current.max(weighted),
            None => weighted,
        });
    }
    match best {
        Some(max_weighted) => clamp01(1.0 - max_weighted),
        None => cold_start_vault_baseline(candidate_domain, familiar_domains),
    }
}

// ============================================================================
// SHORTEST PREREQUISITE LEARNING PATH
// ============================================================================

#[derive(Clone, Copy)]
struct PathState {
    hops: u32,
    weight: f64,
    idx: usize,
}

impl PartialEq for PathState {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for PathState {}

impl PartialOrd for PathState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for PathState {
    fn cmp(&self, other: &Self) -> Ordering {
        // Max-heap pops the best candidate: fewer hops, then stronger edges,
        // then the smaller node index.
        other
            .hops
            .cmp(&self.hops)
            .then_with(|| self.weight.total_cmp(&other.weight))
            .then_with(|| other.idx.cmp(&self.idx))
    }
}

/// Shortest prerequisite study sequence ending at `target_node_id`.
///
/// Walks backward from the target along dependency edges:
/// - `prerequisite_of`: source is a prerequisite of target, so the walk steps
///   from target to source.
/// - `extends`: source extends target, so target is foundational for source
///   and the walk steps from source to target.
///
/// Search is unit-cost Dijkstra (equivalent to BFS) and stops at the mastered
/// subgraph. The returned chain runs from the closest mastered anchor — or,
/// when nothing mastered is reachable, the closest foundational root — through
/// the missing prerequisites to the target. Cycles are settled once and cannot
/// loop. A pure cycle with no root falls back to the farthest simple
/// prerequisite so the walk still terminates. An unknown target yields an
/// empty path. A target that is already mastered yields a one-node path.
pub fn find_learning_path(
    target_node_id: &str,
    nodes: &[NodeRecord],
    edges: &[EdgeRecord],
) -> Vec<NodeRecord> {
    if nodes.is_empty() {
        return Vec::new();
    }
    let mut id_to_idx: HashMap<&str, usize> = HashMap::with_capacity(nodes.len());
    for (idx, node) in nodes.iter().enumerate() {
        id_to_idx.entry(node.node_id.as_str()).or_insert(idx);
    }
    let Some(&target) = id_to_idx.get(target_node_id) else {
        return Vec::new();
    };
    if is_in_mastered_subgraph(&nodes[target]) {
        return vec![nodes[target].clone()];
    }

    let adj = build_prerequisite_adj(nodes.len(), &id_to_idx, edges);
    let n = nodes.len();
    let mut best_hops = vec![u32::MAX; n];
    let mut best_weight = vec![0.0f64; n];
    let mut parent: Vec<Option<usize>> = vec![None; n];
    let mut settled = vec![false; n];
    best_hops[target] = 0;

    let mut heap = BinaryHeap::new();
    heap.push(PathState {
        hops: 0,
        weight: 0.0,
        idx: target,
    });

    let mut mastered_anchors = Vec::new();
    let mut roots = Vec::new();

    while let Some(state) = heap.pop() {
        if settled[state.idx] {
            continue;
        }
        if state.hops != best_hops[state.idx]
            || state.weight.to_bits() != best_weight[state.idx].to_bits()
        {
            continue;
        }
        settled[state.idx] = true;

        if state.idx != target && is_in_mastered_subgraph(&nodes[state.idx]) {
            mastered_anchors.push(state.idx);
            continue;
        }
        if adj[state.idx].is_empty() {
            roots.push(state.idx);
            continue;
        }

        for &(next, edge_weight) in &adj[state.idx] {
            if settled[next] {
                continue;
            }
            let next_hops = state.hops.saturating_add(1);
            let next_weight = state.weight + edge_weight;
            let improved = next_hops < best_hops[next]
                || (next_hops == best_hops[next] && next_weight > best_weight[next] + 1e-12);
            if improved {
                best_hops[next] = next_hops;
                best_weight[next] = next_weight;
                parent[next] = Some(state.idx);
                heap.push(PathState {
                    hops: next_hops,
                    weight: next_weight,
                    idx: next,
                });
            }
        }
    }

    let anchor = if let Some(idx) = pick_mastered_anchor(&mastered_anchors, nodes, &best_hops) {
        idx
    } else if let Some(idx) = pick_closest_root(&roots, nodes, &best_hops) {
        idx
    } else {
        farthest_settled(&settled, nodes, &best_hops).unwrap_or(target)
    };

    reconstruct_path(anchor, target, &parent, nodes)
}

/// Prerequisite adjacency: `adj[dependent] = [(prerequisite, weight)]`.
fn build_prerequisite_adj(
    n: usize,
    id_to_idx: &HashMap<&str, usize>,
    edges: &[EdgeRecord],
) -> Vec<Vec<(usize, f64)>> {
    let mut adj = vec![Vec::new(); n];
    for edge in edges {
        let (dependent, prerequisite) = match edge.relation_type {
            RelationType::PrerequisiteOf => {
                (edge.target_node_id.as_str(), edge.source_node_id.as_str())
            }
            RelationType::Extends => (edge.source_node_id.as_str(), edge.target_node_id.as_str()),
            _ => continue,
        };
        if dependent == prerequisite {
            continue;
        }
        let (Some(&from), Some(&to)) = (id_to_idx.get(dependent), id_to_idx.get(prerequisite))
        else {
            continue;
        };
        let weight = if edge.weight.is_finite() && edge.weight > 0.0 {
            edge.weight
        } else {
            1.0
        };
        if let Some(slot) = adj[from].iter_mut().find(|(idx, _)| *idx == to) {
            if weight > slot.1 {
                slot.1 = weight;
            }
        } else {
            adj[from].push((to, weight));
        }
    }
    for neighbors in &mut adj {
        neighbors.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    }
    adj
}

fn pick_mastered_anchor(anchors: &[usize], nodes: &[NodeRecord], hops: &[u32]) -> Option<usize> {
    anchors.iter().copied().min_by(|a, b| {
        hops[*a]
            .cmp(&hops[*b])
            .then_with(|| nodes[*b].mastery_score.total_cmp(&nodes[*a].mastery_score))
            .then_with(|| nodes[*a].node_id.cmp(&nodes[*b].node_id))
    })
}

fn pick_closest_root(roots: &[usize], nodes: &[NodeRecord], hops: &[u32]) -> Option<usize> {
    roots.iter().copied().min_by(|a, b| {
        hops[*a]
            .cmp(&hops[*b])
            .then_with(|| nodes[*a].node_id.cmp(&nodes[*b].node_id))
    })
}

fn farthest_settled(settled: &[bool], nodes: &[NodeRecord], hops: &[u32]) -> Option<usize> {
    (0..nodes.len())
        .filter(|&idx| settled[idx] && hops[idx] != u32::MAX)
        .max_by(|a, b| {
            hops[*a]
                .cmp(&hops[*b])
                .then_with(|| nodes[*b].node_id.cmp(&nodes[*a].node_id))
        })
}

fn reconstruct_path(
    anchor: usize,
    target: usize,
    parent: &[Option<usize>],
    nodes: &[NodeRecord],
) -> Vec<NodeRecord> {
    let mut path = Vec::new();
    let mut cursor = Some(anchor);
    let mut guard = 0usize;
    let limit = nodes.len().saturating_add(1);
    while let Some(idx) = cursor {
        path.push(nodes[idx].clone());
        if idx == target {
            return path;
        }
        cursor = parent[idx];
        guard += 1;
        if guard > limit {
            break;
        }
    }
    if path.last().map(|node| node.node_id.as_str()) != Some(nodes[target].node_id.as_str()) {
        path.push(nodes[target].clone());
    }
    path
}

// ============================================================================
// STRUCTURAL HOLES & COMMUNITY BRIDGES
// ============================================================================

/// Top structural-hole bridges in a personal knowledge graph.
///
/// Archived nodes are dropped. Remaining nodes and every positive-weight edge
/// form an undirected weighted graph. Communities come from deterministic
/// label propagation, refined by one-level Louvain modularity moves (the
/// higher-modularity partition is kept). Betweenness is exact Brandes on the
/// unweighted skeleton, which is `O(V * E)` and intended for personal-scale
/// graphs. A bridge must sit in `frontier`, `promoted`, or `radar` and have
/// neighbors in at least two communities.
///
/// Results are ordered by lifecycle priority (frontier, then promoted, then
/// radar), then by how many communities the neighbors span, then by
/// betweenness, then by PIG, then by `node_id`.
pub fn discover_structural_holes(
    nodes: &[NodeRecord],
    edges: &[EdgeRecord],
    limit: usize,
) -> Vec<BridgeOpportunity> {
    if limit == 0 || nodes.len() < 2 {
        return Vec::new();
    }

    let mut active: Vec<&NodeRecord> = nodes
        .iter()
        .filter(|node| node.lifecycle_state != LifecycleState::Archived)
        .collect();
    if active.len() < 2 {
        return Vec::new();
    }
    active.sort_by(|a, b| a.node_id.cmp(&b.node_id));

    let mut id_to_idx: HashMap<&str, usize> = HashMap::with_capacity(active.len());
    for (idx, node) in active.iter().enumerate() {
        id_to_idx.entry(node.node_id.as_str()).or_insert(idx);
    }

    let (weighted, unweighted) = build_undirected(&active, &id_to_idx, edges);
    if unweighted.iter().all(|neighbors| neighbors.is_empty()) {
        return Vec::new();
    }

    let labels = detect_communities(&weighted);
    let betweenness = brandes_betweenness(&unweighted);
    let cluster_labels = label_communities(&active, &labels);

    let mut bridges = Vec::new();
    for (idx, node) in active.iter().enumerate() {
        let Some(rank) = bridge_lifecycle_rank(node.lifecycle_state) else {
            continue;
        };
        let mut neighbor_communities = Vec::new();
        for &neighbor in &unweighted[idx] {
            let community = labels[neighbor];
            if !neighbor_communities.contains(&community) {
                neighbor_communities.push(community);
            }
        }
        if neighbor_communities.len() < 2 {
            continue;
        }
        neighbor_communities.sort_unstable();
        let mut connected: Vec<String> = neighbor_communities
            .iter()
            .filter_map(|community| cluster_labels.get(community).cloned())
            .collect();
        connected.sort();
        connected.dedup();
        if connected.len() < 2 {
            continue;
        }
        let betweenness_score = betweenness[idx];
        let bridge_rationale = bridge_rationale(node, &connected, betweenness_score);
        bridges.push(RankedBridge {
            rank,
            span: neighbor_communities.len(),
            betweenness: betweenness_score,
            pig: if node.pig_score.is_finite() {
                node.pig_score
            } else {
                0.0
            },
            node_id: node.node_id.clone(),
            opportunity: BridgeOpportunity {
                node: (*node).clone(),
                betweenness_score,
                connected_clusters: connected,
                bridge_rationale,
            },
        });
    }

    bridges.sort_by(|a, b| {
        a.rank
            .cmp(&b.rank)
            .then_with(|| b.span.cmp(&a.span))
            .then_with(|| b.betweenness.total_cmp(&a.betweenness))
            .then_with(|| b.pig.total_cmp(&a.pig))
            .then_with(|| a.node_id.cmp(&b.node_id))
    });
    bridges.truncate(limit);
    bridges
        .into_iter()
        .map(|bridge| bridge.opportunity)
        .collect()
}

struct RankedBridge {
    rank: u8,
    span: usize,
    betweenness: f64,
    pig: f64,
    node_id: String,
    opportunity: BridgeOpportunity,
}

fn bridge_lifecycle_rank(state: LifecycleState) -> Option<u8> {
    match state {
        LifecycleState::Frontier => Some(0),
        LifecycleState::Promoted => Some(1),
        LifecycleState::Radar => Some(2),
        LifecycleState::Archived | LifecycleState::Suppressed => None,
    }
}

fn bridge_rationale(node: &NodeRecord, clusters: &[String], betweenness: f64) -> String {
    let list = clusters.join(" ↔ ");
    format!(
        "{name} is a structural hole bridging {count} communities ({list}). Its neighbors span these topic clusters while the concept is still {lifecycle}; betweenness centrality is {betweenness:.4}.",
        name = node.display_name,
        count = clusters.len(),
        lifecycle = node.lifecycle_state.as_str(),
    )
}

fn build_undirected(
    nodes: &[&NodeRecord],
    id_to_idx: &HashMap<&str, usize>,
    edges: &[EdgeRecord],
) -> (Vec<Vec<(usize, f64)>>, Vec<Vec<usize>>) {
    let n = nodes.len();
    let mut pairs: Vec<(usize, usize, f64)> = Vec::new();
    for edge in edges {
        if !edge.weight.is_finite() || edge.weight <= 0.0 {
            continue;
        }
        let (Some(&mut_u), Some(&mut_v)) = (
            id_to_idx.get(edge.source_node_id.as_str()),
            id_to_idx.get(edge.target_node_id.as_str()),
        ) else {
            continue;
        };
        if mut_u == mut_v {
            continue;
        }
        let (u, v) = if mut_u < mut_v {
            (mut_u, mut_v)
        } else {
            (mut_v, mut_u)
        };
        pairs.push((u, v, edge.weight));
    }
    pairs.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));

    let mut weighted = vec![Vec::new(); n];
    let mut cursor = 0usize;
    while cursor < pairs.len() {
        let (u, v, _) = pairs[cursor];
        let mut weight = 0.0f64;
        while cursor < pairs.len() && pairs[cursor].0 == u && pairs[cursor].1 == v {
            weight += pairs[cursor].2;
            cursor += 1;
        }
        if weight > 0.0 {
            weighted[u].push((v, weight));
            weighted[v].push((u, weight));
        }
    }
    for neighbors in &mut weighted {
        neighbors.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
    }

    let unweighted = weighted
        .iter()
        .map(|neighbors| neighbors.iter().map(|(idx, _)| *idx).collect())
        .collect();
    (weighted, unweighted)
}

fn detect_communities(adj: &[Vec<(usize, f64)>]) -> Vec<usize> {
    let propagated = label_propagation(adj, 16);
    let refined = louvain_refine(adj, &propagated, 6);
    let two_m = total_degree(adj);
    if partition_modularity(adj, &refined, two_m) + 1e-9
        >= partition_modularity(adj, &propagated, two_m)
    {
        refined
    } else {
        propagated
    }
}

fn label_propagation(adj: &[Vec<(usize, f64)>], max_iter: usize) -> Vec<usize> {
    let n = adj.len();
    let mut labels: Vec<usize> = (0..n).collect();
    for _ in 0..max_iter {
        let mut changed = false;
        for i in 0..n {
            if adj[i].is_empty() {
                continue;
            }
            let mut weights: BTreeMap<usize, f64> = BTreeMap::new();
            for &(neighbor, weight) in &adj[i] {
                *weights.entry(labels[neighbor]).or_insert(0.0) += weight;
            }
            let current = labels[i];
            let mut best_label = current;
            let mut best_weight = weights.get(&current).copied().unwrap_or(f64::NEG_INFINITY);
            for (&label, &weight) in &weights {
                let better = weight > best_weight + 1e-12
                    || ((weight - best_weight).abs() <= 1e-12 && label < best_label);
                if better {
                    best_weight = weight;
                    best_label = label;
                }
            }
            if best_label != current {
                labels[i] = best_label;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    labels
}

fn louvain_refine(adj: &[Vec<(usize, f64)>], seed: &[usize], max_passes: usize) -> Vec<usize> {
    let n = adj.len();
    let mut labels = seed.to_vec();
    if n == 0 {
        return labels;
    }
    let degree = degree_of(adj);
    let two_m: f64 = degree.iter().sum();
    if two_m <= f64::EPSILON {
        return labels;
    }
    let mut total: HashMap<usize, f64> = HashMap::new();
    for (idx, &label) in labels.iter().enumerate() {
        *total.entry(label).or_insert(0.0) += degree[idx];
    }

    for _ in 0..max_passes {
        let mut moved = false;
        for i in 0..n {
            let current = labels[i];
            if let Some(bucket) = total.get_mut(&current) {
                *bucket -= degree[i];
                if *bucket < 0.0 {
                    *bucket = 0.0;
                }
            }

            let mut toward: BTreeMap<usize, f64> = BTreeMap::new();
            for &(neighbor, weight) in &adj[i] {
                *toward.entry(labels[neighbor]).or_insert(0.0) += weight;
            }

            let mut best_label = current;
            let stay_in = toward.get(&current).copied().unwrap_or(0.0);
            let stay_tot = total.get(&current).copied().unwrap_or(0.0);
            let mut best_gain = stay_in - stay_tot * degree[i] / two_m;

            for (&community, &inbound) in &toward {
                let community_total = total.get(&community).copied().unwrap_or(0.0);
                let gain = inbound - community_total * degree[i] / two_m;
                let better = gain > best_gain + 1e-12
                    || ((gain - best_gain).abs() <= 1e-12 && community < best_label);
                if better {
                    best_gain = gain;
                    best_label = community;
                }
            }

            labels[i] = best_label;
            *total.entry(best_label).or_insert(0.0) += degree[i];
            if best_label != current {
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    labels
}

fn degree_of(adj: &[Vec<(usize, f64)>]) -> Vec<f64> {
    adj.iter()
        .map(|neighbors| neighbors.iter().map(|(_, weight)| *weight).sum())
        .collect()
}

fn total_degree(adj: &[Vec<(usize, f64)>]) -> f64 {
    degree_of(adj).into_iter().sum()
}

fn partition_modularity(adj: &[Vec<(usize, f64)>], labels: &[usize], two_m: f64) -> f64 {
    if two_m <= f64::EPSILON || labels.is_empty() {
        return 0.0;
    }
    let mut internal: HashMap<usize, f64> = HashMap::new();
    let mut total: HashMap<usize, f64> = HashMap::new();
    for (idx, neighbors) in adj.iter().enumerate() {
        let community = labels[idx];
        let mut degree = 0.0;
        for &(neighbor, weight) in neighbors {
            degree += weight;
            if labels[neighbor] == community {
                *internal.entry(community).or_insert(0.0) += weight;
            }
        }
        *total.entry(community).or_insert(0.0) += degree;
    }
    let mut modularity = 0.0;
    for (community, total_weight) in &total {
        let inside = internal.get(community).copied().unwrap_or(0.0);
        modularity += inside / two_m - (total_weight / two_m).powi(2);
    }
    modularity
}

fn label_communities(nodes: &[&NodeRecord], labels: &[usize]) -> HashMap<usize, String> {
    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (idx, &label) in labels.iter().enumerate() {
        members.entry(label).or_default().push(idx);
    }
    let mut named = HashMap::with_capacity(members.len());
    for (community, indices) in members {
        let group: Vec<&NodeRecord> = indices.iter().map(|&idx| nodes[idx]).collect();
        named.insert(community, community_label(&group));
    }
    named
}

fn community_label(members: &[&NodeRecord]) -> String {
    let mut domain_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for node in members {
        if let Some(tag) = node
            .domain_tag
            .as_deref()
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
        {
            *domain_counts.entry(tag).or_default() += 1;
        }
    }
    let domain = domain_counts
        .iter()
        .max_by(|left, right| left.1.cmp(right.1).then_with(|| right.0.cmp(left.0)))
        .map(|(tag, _)| (*tag).to_string());
    let exemplar = members
        .iter()
        .min_by(|left, right| left.node_id.cmp(&right.node_id))
        .map(|node| node.display_name.as_str())
        .unwrap_or("cluster");
    match domain {
        Some(tag) => format!("{tag} [{exemplar}]"),
        None => format!("untagged [{exemplar}]"),
    }
}

/// Exact undirected betweenness (Brandes). Each unordered pair is counted once.
fn brandes_betweenness(adj: &[Vec<usize>]) -> Vec<f64> {
    let n = adj.len();
    let mut centrality = vec![0.0f64; n];
    if n == 0 {
        return centrality;
    }
    let mut sigma = vec![0.0f64; n];
    let mut dist = vec![-1i32; n];
    let mut delta = vec![0.0f64; n];
    let mut predecessors: Vec<Vec<usize>> = (0..n).map(|_| Vec::with_capacity(2)).collect();
    let mut queue = vec![0usize; n];
    let mut stack = vec![0usize; n];
    let mut touched = Vec::with_capacity(n);

    for source in 0..n {
        sigma[source] = 1.0;
        dist[source] = 0;
        delta[source] = 0.0;
        predecessors[source].clear();
        touched.clear();
        touched.push(source);

        let mut head = 0usize;
        let mut tail = 0usize;
        queue[tail] = source;
        tail += 1;
        let mut stack_len = 0usize;

        while head < tail {
            let vertex = queue[head];
            head += 1;
            stack[stack_len] = vertex;
            stack_len += 1;
            let next_distance = dist[vertex] + 1;
            let source_paths = sigma[vertex];
            for &neighbor in &adj[vertex] {
                let neighbor_distance = dist[neighbor];
                if neighbor_distance < 0 {
                    dist[neighbor] = next_distance;
                    sigma[neighbor] = source_paths;
                    predecessors[neighbor].push(vertex);
                    queue[tail] = neighbor;
                    tail += 1;
                    touched.push(neighbor);
                } else if neighbor_distance == next_distance {
                    sigma[neighbor] += source_paths;
                    predecessors[neighbor].push(vertex);
                }
            }
        }

        for cursor in (0..stack_len).rev() {
            let vertex = stack[cursor];
            if sigma[vertex] == 0.0 {
                continue;
            }
            let share = (1.0 + delta[vertex]) / sigma[vertex];
            for &predecessor in &predecessors[vertex] {
                delta[predecessor] += sigma[predecessor] * share;
            }
            if vertex != source {
                centrality[vertex] += delta[vertex];
            }
        }

        for &vertex in &touched {
            dist[vertex] = -1;
            sigma[vertex] = 0.0;
            delta[vertex] = 0.0;
            predecessors[vertex].clear();
        }
    }

    for score in &mut centrality {
        *score *= 0.5;
    }
    centrality
}

// ============================================================================
// MASTERY HALF-LIFE & EBBINGHAUS DECAY
// ============================================================================

/// Ebbinghaus recall probability `R(t) = exp(-ln(2) * elapsed_days / stability_days)`.
///
/// At one half-life, recall is `0.5`. Non-positive elapsed time is full recall.
/// A non-positive stability with time already elapsed is treated as forgotten.
pub fn estimate_recall_probability(stability_days: f64, elapsed_days: f64) -> f64 {
    if !elapsed_days.is_finite() || elapsed_days <= 0.0 {
        return 1.0;
    }
    if !stability_days.is_finite() || stability_days <= 0.0 {
        return 0.0;
    }
    let recall = (-std::f64::consts::LN_2 * elapsed_days / stability_days).exp();
    if recall.is_finite() {
        recall.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Advance the mastery state machine for one feedback event.
///
/// Returns `(next_state, next_stability_days, next_score)`.
///
/// | Event | Transition | Stability | Score |
/// |---|---|---|---|
/// | `sighting` | `Unseen → Encountered` (other states stay) | unchanged | unchanged |
/// | `hud_promote`, `reading_opened` | `Unseen`/`Encountered → Learning` | unchanged | unchanged |
/// | `applied_in_ide`, `human_note_edit` | anything except `Mastered → Applied`; `Mastered` stays | `× 2.5` | `+ 0.15`, capped at `0.90` (mastered score is kept) |
/// | `mark_mastered` | any state `→ Mastered` | `max(current, 60)` | `0.95` |
/// | `recall_lapse` | any state `→ Fading` | `× 0.5` | unchanged |
///
/// Unknown events leave the triple unchanged (aside from sanitizing non-finite
/// inputs). States never move backward except through `recall_lapse`.
pub fn next_mastery_transition(
    current: MasteryState,
    current_stability: f64,
    current_score: f64,
    event: &str,
) -> (MasteryState, f64, f64) {
    let stability = sanitize_stability(current_stability);
    let score = sanitize_score(current_score);
    match event {
        "sighting" => {
            let state = if current == MasteryState::Unseen {
                MasteryState::Encountered
            } else {
                current
            };
            (state, stability, score)
        }
        "hud_promote" | "reading_opened" => {
            let state = match current {
                MasteryState::Unseen | MasteryState::Encountered => MasteryState::Learning,
                other => other,
            };
            (state, stability, score)
        }
        "applied_in_ide" | "human_note_edit" => {
            let reinforced = stability * APPLIED_STABILITY_MULTIPLIER;
            if current == MasteryState::Mastered {
                (MasteryState::Mastered, reinforced, score)
            } else {
                (
                    MasteryState::Applied,
                    reinforced,
                    boost_applied_score(score),
                )
            }
        }
        "mark_mastered" => (
            MasteryState::Mastered,
            stability.max(MASTERED_MIN_STABILITY_DAYS),
            MASTERED_SCORE,
        ),
        "recall_lapse" => (MasteryState::Fading, stability * 0.5, score),
        _ => (current, stability, score),
    }
}

/// Nodes in `Learning`, `Applied`, or `Mastered` whose recall has fallen below
/// [`RECALL_FADING_THRESHOLD`].
///
/// Elapsed time is measured from `last_reviewed_at` when present, otherwise
/// from `last_seen_at`. The tuple is `(node, recall_probability)`, most
/// forgotten first.
pub fn detect_fading_nodes(nodes: &[NodeRecord], now_ms: i64) -> Vec<(NodeRecord, f64)> {
    let mut fading = Vec::new();
    for node in nodes {
        if !matches!(
            node.mastery_state,
            MasteryState::Learning | MasteryState::Applied | MasteryState::Mastered
        ) {
            continue;
        }
        let recall =
            estimate_recall_probability(node.mastery_stability, elapsed_days(node, now_ms));
        if recall < RECALL_FADING_THRESHOLD {
            fading.push((node.clone(), recall));
        }
    }
    fading.sort_by(|left, right| {
        left.1
            .total_cmp(&right.1)
            .then_with(|| left.0.node_id.cmp(&right.0.node_id))
    });
    fading
}

/// Days since the last review, falling back to the last sighting.
pub fn elapsed_days(node: &NodeRecord, now_ms: i64) -> f64 {
    let anchor = node.last_reviewed_at.unwrap_or(node.last_seen_at);
    let elapsed_ms = now_ms.saturating_sub(anchor);
    if elapsed_ms <= 0 {
        0.0
    } else {
        elapsed_ms as f64 / MS_PER_DAY as f64
    }
}

fn boost_applied_score(score: f64) -> f64 {
    if score >= APPLIED_SCORE_CAP {
        score
    } else {
        (score + APPLIED_SCORE_DELTA).min(APPLIED_SCORE_CAP)
    }
}

fn sanitize_stability(stability: f64) -> f64 {
    if stability.is_finite() {
        stability.max(0.0)
    } else {
        DEFAULT_STABILITY_DAYS
    }
}

fn sanitize_score(score: f64) -> f64 {
    if score.is_finite() {
        score.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn clamp01(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

// ============================================================================
// KNOWLEDGE DEBT
// ============================================================================

/// `ln(1 + sightings) * (1 + 0.5 * apps) * (1 + pig)`.
pub fn knowledge_debt_score(sighting_count: i64, distinct_apps_count: i64, pig_score: f64) -> f64 {
    let sightings = (sighting_count.max(0) as f64).ln_1p();
    let apps = distinct_apps_count.max(0) as f64;
    let pig = if pig_score.is_finite() {
        pig_score
    } else {
        0.0
    };
    let score = sightings * (1.0 + 0.5 * apps) * (1.0 + pig);
    if score.is_finite() {
        score
    } else {
        0.0
    }
}

/// Recurring concepts the user has not started learning.
///
/// A node is debt when `sighting_count >= 3`, `distinct_apps_count >= 2`, and
/// mastery is still `Unseen` or `Encountered`. Five or more sightings is high
/// debt. Results are sorted by descending [`knowledge_debt_score`].
pub fn detect_knowledge_debt(nodes: &[NodeRecord]) -> Vec<KnowledgeDebtItem> {
    let mut items: Vec<KnowledgeDebtItem> = nodes
        .iter()
        .filter(|node| {
            node.sighting_count >= KNOWLEDGE_DEBT_MIN_SIGHTINGS
                && node.distinct_apps_count >= KNOWLEDGE_DEBT_MIN_APPS
                && matches!(
                    node.mastery_state,
                    MasteryState::Unseen | MasteryState::Encountered
                )
        })
        .map(|node| {
            let debt_score = knowledge_debt_score(
                node.sighting_count,
                node.distinct_apps_count,
                node.pig_score,
            );
            KnowledgeDebtItem {
                reason: debt_reason(node),
                node: node.clone(),
                debt_score,
            }
        })
        .collect();
    items.sort_by(|left, right| {
        right
            .debt_score
            .total_cmp(&left.debt_score)
            .then_with(|| right.node.sighting_count.cmp(&left.node.sighting_count))
            .then_with(|| left.node.node_id.cmp(&right.node.node_id))
    });
    items
}

fn debt_reason(node: &NodeRecord) -> String {
    let intensity = if node.sighting_count >= KNOWLEDGE_DEBT_HIGH_SIGHTINGS {
        "High knowledge debt"
    } else {
        "Recurring knowledge debt"
    };
    format!(
        "{intensity}: \"{name}\" has been sighted {sightings} times across {apps} apps but mastery is still {state}. You keep running into this term without having learned it.",
        name = node.display_name,
        sightings = node.sighting_count,
        apps = node.distinct_apps_count,
        state = node.mastery_state.as_str(),
    )
}

// ============================================================================
// SHADOW RADAR GARBAGE COLLECTION
// ============================================================================

/// Radar nodes safe to prune.
///
/// A node qualifies when it is `LifecycleState::Radar`, has
/// `sighting_count <= 1`, `pig_score < 0.50`, and its age since `first_seen_at`
/// is at least `ttl_days` (default 30). Age equal to the TTL is expired.
/// Oldest nodes are returned first.
pub fn find_expired_radar_nodes(
    nodes: &[NodeRecord],
    now_ms: i64,
    ttl_days: Option<i64>,
) -> Vec<NodeRecord> {
    let ttl_days = match ttl_days {
        Some(days) if days >= 0 => days,
        Some(_) => 0,
        None => RADAR_GC_DEFAULT_TTL_DAYS,
    };
    let ttl_ms = ttl_days.saturating_mul(MS_PER_DAY);
    let mut expired: Vec<&NodeRecord> = nodes
        .iter()
        .filter(|node| {
            node.lifecycle_state == LifecycleState::Radar
                && node.sighting_count <= RADAR_GC_MAX_SIGHTINGS
                && node.pig_score < RADAR_GC_MAX_PIG
                && now_ms.saturating_sub(node.first_seen_at) >= ttl_ms
        })
        .collect();
    expired.sort_by(|left, right| {
        left.first_seen_at
            .cmp(&right.first_seen_at)
            .then_with(|| left.node_id.cmp(&right.node_id))
    });
    expired.into_iter().cloned().collect()
}

// ============================================================================
// TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{EdgeProvenance, EnrichmentStatus, NodeType};
    use std::time::Instant;

    fn sample_node(id: &str) -> NodeRecord {
        NodeRecord {
            node_id: id.to_string(),
            canonical_key: format!("concept::{id}"),
            display_name: id.to_string(),
            node_type: NodeType::Concept,
            domain_tag: None,
            sense_disambig: None,
            summary_short: None,
            vault_bridge_md: None,
            lifecycle_state: LifecycleState::Frontier,
            mastery_state: MasteryState::Unseen,
            pig_score: 0.0,
            zipf_rarity: 0.5,
            vault_distance: 1.0,
            mastery_stability: DEFAULT_STABILITY_DAYS,
            mastery_score: 0.0,
            sighting_count: 0,
            distinct_apps_count: 0,
            total_dwell_sec: 0,
            vault_rel_path: None,
            human_zone_hash: None,
            managed_zone_hash: None,
            last_vault_sync_at: None,
            enrichment_status: EnrichmentStatus::None,
            enriched_at: None,
            first_seen_at: 0,
            last_seen_at: 0,
            last_reviewed_at: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    fn sample_edge(
        id: &str,
        source: &str,
        target: &str,
        relation: RelationType,
        weight: f64,
    ) -> EdgeRecord {
        EdgeRecord {
            edge_id: id.to_string(),
            source_node_id: source.to_string(),
            target_node_id: target.to_string(),
            relation_type: relation,
            weight,
            confidence: 0.9,
            provenance: EdgeProvenance::MlxLocal,
            rationale: None,
            co_occurrence_count: 1,
            first_seen_at: 0,
            last_seen_at: 0,
        }
    }

    fn ids(path: &[NodeRecord]) -> Vec<&str> {
        path.iter().map(|node| node.node_id.as_str()).collect()
    }

    #[test]
    fn vault_distance_uses_max_weighted_cosine_and_clamps() {
        let mut mastered = sample_node("kv-cache");
        mastered.mastery_state = MasteryState::Mastered;
        mastered.mastery_score = 0.95;
        mastered.domain_tag = Some("llm-inference".into());

        let mut learning = sample_node("draft-model");
        learning.mastery_state = MasteryState::Learning;
        learning.mastery_score = 0.20;

        let mut by_score = sample_node("speculative");
        by_score.mastery_state = MasteryState::Encountered;
        by_score.mastery_score = 0.70;

        let mut by_state = sample_node("sampling");
        by_state.mastery_state = MasteryState::Mastered;
        by_state.mastery_score = 0.40;

        let mut over = sample_node("over");
        over.mastery_state = MasteryState::Mastered;
        over.mastery_score = 1.20;

        let orthogonal_axis = (1.0f64 - 0.65 * 0.65).sqrt() as f32;
        let paged = vec![0.65f32, orthogonal_axis, 0.0];

        let mut closer_score = sample_node("closer");
        closer_score.mastery_state = MasteryState::Mastered;
        closer_score.mastery_score = 0.70;
        let mut stronger = sample_node("stronger");
        stronger.mastery_state = MasteryState::Learning;
        stronger.mastery_score = 0.95;

        let mut embeddings = HashMap::new();
        embeddings.insert(mastered.node_id.clone(), vec![1.0, 0.0, 0.0]);
        embeddings.insert("paged-attention".into(), paged.clone());
        embeddings.insert(learning.node_id.clone(), vec![1.0, 0.0, 0.0]);
        embeddings.insert(by_score.node_id.clone(), vec![1.0, 0.0]);
        embeddings.insert(by_state.node_id.clone(), vec![1.0, 0.0]);
        embeddings.insert(over.node_id.clone(), vec![1.0, 0.0]);
        embeddings.insert(closer_score.node_id.clone(), vec![1.0, 0.0, 0.0]);
        embeddings.insert(stronger.node_id.clone(), vec![0.8, 0.6, 0.0]);

        let identical = compute_vault_distance(&[1.0, 0.0, 0.0], &[mastered.clone()], &embeddings);
        assert!(
            (identical - 0.05).abs() < 1e-6,
            "identical mastered concept, got {identical}"
        );

        // PagedAttention sits near a mastered KV-cache (cosine 0.65, score 0.95).
        let cosine = cosine_similarity(&paged, &[1.0, 0.0, 0.0]).unwrap();
        assert!((cosine - 0.65).abs() < 1e-5, "cosine {cosine}");
        let zpd =
            compute_vault_distance(&paged, &[mastered.clone(), learning.clone()], &embeddings);
        let expected = 1.0 - cosine * 0.95;
        assert!(
            (zpd - expected).abs() < 1e-5,
            "zone of proximal development, got {zpd}"
        );
        assert!(zpd > 0.30 && zpd < 0.70, "zpd {zpd}");

        // Higher cosine * lower score loses to a slightly weaker cosine with a higher score.
        let weighted = compute_vault_distance(
            &[1.0, 0.0, 0.0],
            &[closer_score.clone(), stronger.clone()],
            &embeddings,
        );
        let prod_closer =
            cosine_similarity(&[1.0, 0.0, 0.0], &embeddings["closer"]).unwrap() * 0.70;
        let prod_stronger =
            cosine_similarity(&[1.0, 0.0, 0.0], &embeddings["stronger"]).unwrap() * 0.95;
        let best = prod_closer.max(prod_stronger);
        assert!(
            prod_stronger > prod_closer,
            "stronger {prod_stronger} closer {prod_closer}"
        );
        assert!((weighted - (1.0 - best)).abs() < 1e-6);

        // The unmastered lookalike must not win over an orthogonal mastered node.
        let mut orthogonal = mastered.clone();
        orthogonal.node_id = "orthogonal".into();
        orthogonal.mastery_score = 0.80;
        embeddings.insert(orthogonal.node_id.clone(), vec![0.0, 1.0, 0.0]);
        let ignored = compute_vault_distance(
            &[1.0, 0.0, 0.0],
            &[learning.clone(), orthogonal.clone()],
            &embeddings,
        );
        assert!(
            (ignored - 1.0).abs() < 1e-9,
            "non-mastered cosine must be ignored, got {ignored}"
        );

        let low_score_mastered =
            compute_vault_distance(&[1.0, 0.0], &[by_state.clone()], &embeddings);
        assert!((low_score_mastered - 0.60).abs() < 1e-9);

        let score_gate = compute_vault_distance(&[1.0, 0.0], &[by_score.clone()], &embeddings);
        assert!((score_gate - 0.30).abs() < 1e-9);

        let negative = compute_vault_distance(&[-1.0, 0.0, 0.0], &[mastered.clone()], &embeddings);
        assert!(
            (negative - 1.0).abs() < 1e-9,
            "negative cosine clamps to 1, got {negative}"
        );

        let clamped = compute_vault_distance(&[1.0, 0.0], &[over], &embeddings);
        assert!((clamped - 0.0).abs() < 1e-9);

        let cold = compute_vault_distance(&[1.0, 0.0], &[learning.clone()], &embeddings);
        assert!((cold - 0.85).abs() < 1e-12);

        let familiar = compute_vault_distance_with_context(
            &[1.0, 0.0],
            Some("Rust"),
            &[learning.clone()],
            &embeddings,
            &["rust"],
        );
        assert!((familiar - FAMILIAR_DOMAIN_VAULT_DISTANCE).abs() < 1e-12);

        let mastered_overrides_baseline = compute_vault_distance_with_context(
            &[1.0, 0.0, 0.0],
            Some("Rust"),
            &[mastered],
            &embeddings,
            &["rust"],
        );
        assert!((mastered_overrides_baseline - 0.05).abs() < 1e-6);
    }

    #[test]
    fn learning_path_cycle_safe_from_mastered_anchor() {
        let mut mastered = sample_node("m");
        mastered.mastery_state = MasteryState::Mastered;
        mastered.mastery_score = 0.92;

        let mut downstream = sample_node("down");
        downstream.mastery_state = MasteryState::Mastered;
        downstream.mastery_score = 0.99;

        let nodes = vec![
            mastered,
            sample_node("a"),
            sample_node("b"),
            sample_node("t"),
            sample_node("d"),
            downstream,
        ];
        let edges = vec![
            sample_edge("e1", "m", "a", RelationType::PrerequisiteOf, 1.0),
            sample_edge("e2", "a", "b", RelationType::PrerequisiteOf, 1.0),
            sample_edge("e3", "b", "t", RelationType::PrerequisiteOf, 1.0),
            // Cycle back toward the anchor. Must not spin.
            sample_edge("e4", "t", "a", RelationType::PrerequisiteOf, 1.0),
            sample_edge("e5", "d", "t", RelationType::PrerequisiteOf, 1.0),
            sample_edge("e6", "b", "d", RelationType::PrerequisiteOf, 1.0),
            sample_edge("e7", "d", "b", RelationType::PrerequisiteOf, 1.0),
            // Downstream mastered node is not a prerequisite and must be ignored.
            sample_edge("e8", "t", "down", RelationType::PrerequisiteOf, 5.0),
        ];

        let path = find_learning_path("t", &nodes, &edges);
        assert_eq!(ids(&path), vec!["m", "a", "b", "t"]);
        assert!(path.iter().all(|node| node.node_id != "down"));
        assert!(path.iter().all(|node| node.node_id != "d"));

        let mut already = sample_node("known");
        already.mastery_state = MasteryState::Mastered;
        already.mastery_score = 0.91;
        let mut prereq = sample_node("earlier");
        prereq.mastery_score = 0.1;
        let solo = find_learning_path(
            "known",
            &[already, prereq],
            &[sample_edge(
                "e",
                "earlier",
                "known",
                RelationType::PrerequisiteOf,
                1.0,
            )],
        );
        assert_eq!(ids(&solo), vec!["known"]);

        assert!(find_learning_path("missing", &nodes, &edges).is_empty());
    }

    #[test]
    fn learning_path_follows_extends_and_pure_cycles_terminate() {
        let mut root = sample_node("root");
        root.mastery_state = MasteryState::Mastered;
        root.mastery_score = 0.88;
        let nodes = vec![root, sample_node("mid"), sample_node("leaf")];
        let edges = vec![
            sample_edge("x1", "mid", "root", RelationType::Extends, 1.2),
            sample_edge("x2", "leaf", "mid", RelationType::Extends, 1.2),
            // Cycle between mid and leaf via the opposite relation.
            sample_edge("x3", "leaf", "mid", RelationType::PrerequisiteOf, 0.4),
        ];
        let path = find_learning_path("leaf", &nodes, &edges);
        assert_eq!(ids(&path), vec!["root", "mid", "leaf"]);

        let cycle_nodes = vec![sample_node("c0"), sample_node("c1"), sample_node("c2")];
        let cycle_edges = vec![
            sample_edge("c-e0", "c0", "c1", RelationType::PrerequisiteOf, 1.0),
            sample_edge("c-e1", "c1", "c2", RelationType::PrerequisiteOf, 1.0),
            sample_edge("c-e2", "c2", "c0", RelationType::PrerequisiteOf, 1.0),
        ];
        let cyclic = find_learning_path("c2", &cycle_nodes, &cycle_edges);
        assert_eq!(ids(&cyclic), vec!["c0", "c1", "c2"]);
        let mut seen = std::collections::HashSet::new();
        for node in &cyclic {
            assert!(
                seen.insert(node.node_id.as_str()),
                "duplicate {}",
                node.node_id
            );
        }

        // No prerequisites at all: the target is its own foundational root.
        let alone = find_learning_path("c2", &cycle_nodes, &[]);
        assert_eq!(ids(&alone), vec!["c2"]);
    }

    #[test]
    fn structural_holes_across_two_weakly_bridged_communities() {
        let mut nodes = Vec::new();
        for (id, domain) in [
            ("a1", "distributed-systems"),
            ("a2", "distributed-systems"),
            ("a3", "distributed-systems"),
            ("a4", "distributed-systems"),
            ("b1", "llm-inference"),
            ("b2", "llm-inference"),
            ("b3", "llm-inference"),
            ("b4", "llm-inference"),
        ] {
            let mut node = sample_node(id);
            node.domain_tag = Some(domain.into());
            node.lifecycle_state = LifecycleState::Promoted;
            node.mastery_state = MasteryState::Learning;
            node.pig_score = 0.3;
            nodes.push(node);
        }
        // Interior frontier node: same community as its neighbors, not a hole.
        nodes
            .iter_mut()
            .find(|node| node.node_id == "a3")
            .unwrap()
            .lifecycle_state = LifecycleState::Frontier;

        let mut bridge = sample_node("bridge");
        bridge.display_name = "PagedAttention".into();
        bridge.domain_tag = Some("structural-bridges".into());
        bridge.lifecycle_state = LifecycleState::Frontier;
        bridge.pig_score = 0.84;
        nodes.push(bridge);

        let mut ghost = sample_node("ghost");
        ghost.lifecycle_state = LifecycleState::Archived;
        ghost.domain_tag = Some("should-be-ignored".into());
        nodes.push(ghost);

        let mut edges = Vec::new();
        let clique_a = ["a1", "a2", "a3", "a4"];
        let clique_b = ["b1", "b2", "b3", "b4"];
        let mut edge_no = 0usize;
        for group in [clique_a.as_slice(), clique_b.as_slice()] {
            for i in 0..group.len() {
                for j in (i + 1)..group.len() {
                    edge_no += 1;
                    edges.push(sample_edge(
                        &format!("c{edge_no}"),
                        group[i],
                        group[j],
                        RelationType::CoOccurredWith,
                        10.0,
                    ));
                }
            }
        }
        edges.push(sample_edge(
            "ba",
            "bridge",
            "a1",
            RelationType::CoOccurredWith,
            0.3,
        ));
        edges.push(sample_edge(
            "bb",
            "bridge",
            "b1",
            RelationType::CoOccurredWith,
            0.3,
        ));
        // A strong archived node must not become the bridge.
        edges.push(sample_edge(
            "ga",
            "ghost",
            "a2",
            RelationType::CoOccurredWith,
            50.0,
        ));
        edges.push(sample_edge(
            "gb",
            "ghost",
            "b2",
            RelationType::CoOccurredWith,
            50.0,
        ));

        let found = discover_structural_holes(&nodes, &edges, 5);
        assert!(
            !found.is_empty(),
            "expected a bridge across the two cliques"
        );
        assert!(found.len() <= 5);
        assert_eq!(found[0].node.node_id, "bridge");
        assert!(
            found[0].betweenness_score > 0.0,
            "betweenness {}",
            found[0].betweenness_score
        );
        assert!(
            found[0].connected_clusters.len() >= 2,
            "clusters {:?}",
            found[0].connected_clusters
        );
        assert!(
            found[0]
                .connected_clusters
                .iter()
                .any(|label| label.contains("distributed-systems")),
            "clusters {:?}",
            found[0].connected_clusters
        );
        assert!(
            found[0]
                .connected_clusters
                .iter()
                .any(|label| label.contains("llm-inference")),
            "clusters {:?}",
            found[0].connected_clusters
        );
        assert!(found[0].bridge_rationale.contains("distributed-systems"));
        assert!(found[0].bridge_rationale.contains("llm-inference"));
        assert!(found[0]
            .bridge_rationale
            .to_lowercase()
            .contains("structural hole"));
        assert!(found.iter().all(|item| item.connected_clusters.len() >= 2));
        assert!(found.iter().all(|item| {
            matches!(
                item.node.lifecycle_state,
                LifecycleState::Frontier | LifecycleState::Promoted | LifecycleState::Radar
            )
        }));
        assert!(found.iter().all(|item| item.node.node_id != "ghost"));
        assert!(found.iter().all(|item| item.node.node_id != "a3"));

        assert!(discover_structural_holes(&nodes, &edges, 0).is_empty());
        let only = discover_structural_holes(&nodes, &edges, 1);
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].node.node_id, "bridge");
    }

    #[test]
    fn ebbinghaus_decay_curve_and_mastery_transitions() {
        let half = estimate_recall_probability(10.0, 10.0);
        assert!((half - 0.5).abs() < 1e-12, "one half-life, got {half}");
        let quarter = estimate_recall_probability(8.0, 16.0);
        assert!(
            (quarter - 0.25).abs() < 1e-12,
            "two half-lives, got {quarter}"
        );
        assert!((estimate_recall_probability(12.0, 0.0) - 1.0).abs() < 1e-12);
        assert!((estimate_recall_probability(12.0, -3.0) - 1.0).abs() < 1e-12);
        assert!((estimate_recall_probability(0.0, 4.0) - 0.0).abs() < 1e-12);
        // 42 days at a 30-day half-life is below the refresher threshold.
        let forgotten = estimate_recall_probability(30.0, 42.0);
        assert!(forgotten < RECALL_FADING_THRESHOLD, "got {forgotten}");

        let (state, stability, score) =
            next_mastery_transition(MasteryState::Unseen, 7.0, 0.05, "sighting");
        assert_eq!(state, MasteryState::Encountered);
        assert!((stability - 7.0).abs() < 1e-12);
        assert!((score - 0.05).abs() < 1e-12);

        let (state, _, _) = next_mastery_transition(MasteryState::Mastered, 80.0, 0.95, "sighting");
        assert_eq!(state, MasteryState::Mastered);

        for event in ["hud_promote", "reading_opened"] {
            let (state, stability, score) =
                next_mastery_transition(MasteryState::Encountered, 9.0, 0.22, event);
            assert_eq!(state, MasteryState::Learning, "{event}");
            assert!((stability - 9.0).abs() < 1e-12);
            assert!((score - 0.22).abs() < 1e-12);
        }
        let (state, _, _) = next_mastery_transition(MasteryState::Unseen, 7.0, 0.0, "hud_promote");
        assert_eq!(state, MasteryState::Learning);

        for event in ["applied_in_ide", "human_note_edit"] {
            let (state, stability, score) =
                next_mastery_transition(MasteryState::Learning, 8.0, 0.40, event);
            assert_eq!(state, MasteryState::Applied, "{event}");
            assert!(
                (stability - 20.0).abs() < 1e-12,
                "{event} stability {stability}"
            );
            assert!((score - 0.55).abs() < 1e-12, "{event} score {score}");
        }
        let (state, stability, score) =
            next_mastery_transition(MasteryState::Mastered, 40.0, 0.95, "applied_in_ide");
        assert_eq!(state, MasteryState::Mastered);
        assert!((stability - 100.0).abs() < 1e-12);
        assert!((score - 0.95).abs() < 1e-12);

        let (state, stability, score) =
            next_mastery_transition(MasteryState::Applied, 10.0, 0.50, "mark_mastered");
        assert_eq!(state, MasteryState::Mastered);
        assert!((stability - 60.0).abs() < 1e-12);
        assert!((score - 0.95).abs() < 1e-12);

        let (state, stability, score) =
            next_mastery_transition(MasteryState::Fading, 80.0, 0.40, "mark_mastered");
        assert_eq!(state, MasteryState::Mastered);
        assert!(
            (stability - 80.0).abs() < 1e-12,
            "stability above 60 days is kept"
        );
        assert!((score - 0.95).abs() < 1e-12);

        let (state, stability, score) =
            next_mastery_transition(MasteryState::Mastered, 80.0, 0.95, "recall_lapse");
        assert_eq!(state, MasteryState::Fading);
        assert!((stability - 40.0).abs() < 1e-12);
        assert!((score - 0.95).abs() < 1e-12);

        let (state, stability, score) =
            next_mastery_transition(MasteryState::Learning, 14.0, 0.33, "not-an-event");
        assert_eq!(state, MasteryState::Learning);
        assert!((stability - 14.0).abs() < 1e-12);
        assert!((score - 0.33).abs() < 1e-12);

        let now = 100 * MS_PER_DAY;
        let mut forgotten_node = sample_node("old");
        forgotten_node.mastery_state = MasteryState::Learning;
        forgotten_node.mastery_stability = 10.0;
        forgotten_node.last_seen_at = now - 20 * MS_PER_DAY;

        let mut fresh = sample_node("fresh");
        fresh.mastery_state = MasteryState::Mastered;
        fresh.mastery_score = 0.95;
        fresh.mastery_stability = 30.0;
        fresh.last_seen_at = now - 40 * MS_PER_DAY;
        fresh.last_reviewed_at = Some(now - MS_PER_DAY);

        let mut unread = sample_node("unread");
        unread.mastery_state = MasteryState::Encountered;
        unread.mastery_stability = 1.0;
        unread.last_seen_at = 0;

        let mut applied = sample_node("applied");
        applied.mastery_state = MasteryState::Applied;
        applied.mastery_stability = 10.0;
        applied.last_seen_at = now - 12 * MS_PER_DAY;

        let fading = detect_fading_nodes(
            &[
                fresh.clone(),
                forgotten_node.clone(),
                unread,
                applied.clone(),
            ],
            now,
        );
        let fading_ids: Vec<&str> = fading
            .iter()
            .map(|(node, _)| node.node_id.as_str())
            .collect();
        assert_eq!(fading_ids, vec!["old", "applied"]);
        assert!(fading[0].1 < fading[1].1);
        assert!(fading.iter().all(|(_, recall)| *recall < 0.45));
        // Reviewed yesterday, so the stale last_seen_at does not count.
        assert!(fading.iter().all(|(node, _)| node.node_id != "fresh"));
        let old_recall = estimate_recall_probability(10.0, 20.0);
        assert!((fading[0].1 - old_recall).abs() < 1e-9);
    }

    #[test]
    fn knowledge_debt_ranking_prefers_cross_app_recurrence() {
        let mut high = sample_node("high");
        high.display_name = "Rejection Sampling".into();
        high.mastery_state = MasteryState::Unseen;
        high.sighting_count = 10;
        high.distinct_apps_count = 4;
        high.pig_score = 0.80;

        let mut mid_pig = sample_node("piggy");
        mid_pig.display_name = "Fugue Tree".into();
        mid_pig.mastery_state = MasteryState::Encountered;
        mid_pig.sighting_count = 3;
        mid_pig.distinct_apps_count = 2;
        mid_pig.pig_score = 0.90;

        let mut low = sample_node("low");
        low.display_name = "Hybrid Logical Clock".into();
        low.mastery_state = MasteryState::Encountered;
        low.sighting_count = 5;
        low.distinct_apps_count = 2;
        low.pig_score = 0.10;

        let mut learned = sample_node("learned");
        learned.mastery_state = MasteryState::Learning;
        learned.sighting_count = 12;
        learned.distinct_apps_count = 4;
        learned.pig_score = 0.99;

        let mut one_app = sample_node("one-app");
        one_app.mastery_state = MasteryState::Unseen;
        one_app.sighting_count = 9;
        one_app.distinct_apps_count = 1;
        one_app.pig_score = 0.9;

        let mut rare = sample_node("rare");
        rare.mastery_state = MasteryState::Unseen;
        rare.sighting_count = 2;
        rare.distinct_apps_count = 4;
        rare.pig_score = 0.9;

        let ranked = detect_knowledge_debt(&[
            low.clone(),
            learned,
            one_app,
            high.clone(),
            rare,
            mid_pig.clone(),
        ]);
        assert_eq!(
            ranked
                .iter()
                .map(|item| item.node.node_id.as_str())
                .collect::<Vec<_>>(),
            vec!["high", "piggy", "low"]
        );
        assert!(ranked[0].debt_score > ranked[1].debt_score);
        assert!(ranked[1].debt_score > ranked[2].debt_score);
        assert!((ranked[0].debt_score - knowledge_debt_score(10, 4, 0.80)).abs() < 1e-12);
        assert!(ranked[0].reason.contains("High knowledge debt"));
        assert!(ranked[0].reason.contains("Rejection Sampling"));
        assert!(ranked[0].reason.contains("10"));
        assert!(ranked[0].reason.contains("4"));
        assert!(ranked[1].reason.contains("Recurring knowledge debt"));
        assert!(!ranked[1].reason.contains("High knowledge debt"));
        assert!(ranked[2].reason.contains("High knowledge debt"));
    }

    #[test]
    fn expired_radar_nodes_respect_ttl_pig_and_sightings() {
        let now = 100 * MS_PER_DAY;

        let mut old = sample_node("old-radar");
        old.lifecycle_state = LifecycleState::Radar;
        old.sighting_count = 1;
        old.pig_score = 0.20;
        old.first_seen_at = now - 31 * MS_PER_DAY;

        let mut exact = sample_node("exact-radar");
        exact.lifecycle_state = LifecycleState::Radar;
        exact.sighting_count = 0;
        exact.pig_score = 0.0;
        exact.first_seen_at = now - 30 * MS_PER_DAY;

        let mut just_inside = sample_node("young-radar");
        just_inside.lifecycle_state = LifecycleState::Radar;
        just_inside.sighting_count = 1;
        just_inside.pig_score = 0.49;
        just_inside.first_seen_at = now - 30 * MS_PER_DAY + 1;

        let mut repeated = sample_node("repeated");
        repeated.lifecycle_state = LifecycleState::Radar;
        repeated.sighting_count = 2;
        repeated.pig_score = 0.1;
        repeated.first_seen_at = now - 90 * MS_PER_DAY;

        let mut interesting = sample_node("interesting");
        interesting.lifecycle_state = LifecycleState::Radar;
        interesting.sighting_count = 1;
        interesting.pig_score = 0.50;
        interesting.first_seen_at = now - 90 * MS_PER_DAY;

        let mut frontier = sample_node("frontier");
        frontier.lifecycle_state = LifecycleState::Frontier;
        frontier.sighting_count = 1;
        frontier.pig_score = 0.1;
        frontier.first_seen_at = now - 90 * MS_PER_DAY;

        let nodes = vec![frontier, interesting, repeated, exact, just_inside, old];
        let expired = find_expired_radar_nodes(&nodes, now, None);
        assert_eq!(
            expired
                .iter()
                .map(|node| node.node_id.as_str())
                .collect::<Vec<_>>(),
            vec!["old-radar", "exact-radar"]
        );

        let shorter = find_expired_radar_nodes(&nodes, now, Some(10));
        assert!(shorter.iter().any(|node| node.node_id == "young-radar"));
        assert!(shorter.len() >= 3);

        let none = find_expired_radar_nodes(&nodes, now, Some(45));
        assert!(
            none.is_empty(),
            "31-day and 30-day radar nodes are inside a 45-day TTL: {:?}",
            none.iter()
                .map(|node| node.node_id.as_str())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn perf_thousand_plus_nodes_under_100ms() {
        const N: usize = 1_200;
        const CLUSTER: usize = 40;
        let now = 1_700_000_000_000_i64;
        let mut nodes = Vec::with_capacity(N);
        for i in 0..N {
            let mut node = sample_node(&format!("n{i:04}"));
            node.lifecycle_state = if i % 17 == 0 {
                LifecycleState::Frontier
            } else if i % 3 == 0 {
                LifecycleState::Promoted
            } else {
                LifecycleState::Radar
            };
            node.mastery_state = MasteryState::Learning;
            node.mastery_score = 0.40;
            node.mastery_stability = 21.0;
            node.pig_score = 0.20;
            node.sighting_count = 1;
            node.distinct_apps_count = 1;
            node.first_seen_at = now - 10 * MS_PER_DAY;
            node.last_seen_at = now - 2 * MS_PER_DAY;
            node.domain_tag = Some(format!("dom-{}", i / CLUSTER));
            if i % CLUSTER == 0 {
                node.mastery_state = MasteryState::Mastered;
                node.mastery_score = 0.90;
                node.mastery_stability = 90.0;
            }
            if i % 53 == 7 {
                node.mastery_state = MasteryState::Unseen;
                node.mastery_score = 0.0;
                node.sighting_count = 8;
                node.distinct_apps_count = 3;
                node.pig_score = 0.66;
            }
            if i % 61 == 3 {
                node.mastery_state = MasteryState::Applied;
                node.mastery_stability = 4.0;
                node.last_seen_at = now - 30 * MS_PER_DAY;
                node.last_reviewed_at = Some(now - 30 * MS_PER_DAY);
            }
            nodes.push(node);
        }

        let mut edges = Vec::with_capacity(N);
        for cluster in 0..(N / CLUSTER) {
            let base = cluster * CLUSTER;
            for offset in 0..CLUSTER {
                let source = base + offset;
                let target = base + (offset + 1) % CLUSTER;
                edges.push(sample_edge(
                    &format!("e{source}-{target}"),
                    &nodes[source].node_id,
                    &nodes[target].node_id,
                    RelationType::PrerequisiteOf,
                    1.0,
                ));
            }
        }

        let mut embeddings = HashMap::new();
        for node in &nodes {
            if is_in_mastered_subgraph(node) {
                embeddings.insert(node.node_id.clone(), vec![1.0, 0.0, 0.0, 0.2]);
            }
        }

        let started = Instant::now();
        let holes = discover_structural_holes(&nodes, &edges, 12);
        let path = find_learning_path("n0021", &nodes, &edges);
        let debt = detect_knowledge_debt(&nodes);
        let fading = detect_fading_nodes(&nodes, now);
        let distance = compute_vault_distance(&[0.2, 0.9, 0.1, 0.0], &nodes, &embeddings);
        let expired = find_expired_radar_nodes(&nodes, now, Some(30));
        let elapsed = started.elapsed();

        assert!(nodes.len() >= 1_000);
        assert!(edges.len() >= 1_000);
        assert!(holes.len() <= 12);
        assert!(path.len() >= 2, "path {:?}", ids(&path));
        assert_eq!(
            path.first().map(|node| node.node_id.as_str()),
            Some("n0000")
        );
        assert_eq!(path.last().map(|node| node.node_id.as_str()), Some("n0021"));
        assert!(!debt.is_empty());
        assert!(!fading.is_empty());
        assert!((0.0..=1.0).contains(&distance));
        assert!(expired.len() <= nodes.len());
        assert!(
            elapsed.as_millis() < 100,
            "graph intelligence on {} nodes / {} edges took {}ms (budget 100ms)",
            nodes.len(),
            edges.len(),
            elapsed.as_millis()
        );
    }
}
