import type {
  AuditEntryRecord,
  BridgeOpportunity,
  CanvasExport,
  ForgetRequest,
  ForgetStats,
  FullGraphSnapshot,
  GraphNeighborhood,
  GraphStats,
  IngestOutcome,
  KnowledgeDebtItem,
  NodeRecord,
  NoteMarkdown,
  ObservationRecord,
  PromoteResult,
  ReadingItemRecord,
  RelationType,
  RoutingDecision,
  ScoredConcept,
  SeedResult,
  VaultSyncStats,
  WindowSnapshot,
} from "./types";

const NOW = 1_733_520_000_000;

function node(partial: Pick<NodeRecord, "node_id" | "display_name" | "node_type" | "lifecycle_state" | "mastery_state" | "pig_score"> & Partial<NodeRecord>): NodeRecord {
  const slug = partial.display_name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
  return {
    canonical_key: `${partial.node_type}::${slug}`,
    domain_tag: null,
    sense_disambig: null,
    summary_short: null,
    vault_bridge_md: null,
    zipf_rarity: 0.84,
    vault_distance: 0.72,
    mastery_stability: partial.mastery_state === "mastered" ? 75 : 14,
    mastery_score: partial.mastery_state === "mastered" ? 0.9 : partial.mastery_state === "learning" ? 0.42 : 0.18,
    sighting_count: 4,
    distinct_apps_count: 2,
    total_dwell_sec: 180,
    vault_rel_path: partial.lifecycle_state === "promoted" ? `Concepts/${partial.display_name}.md` : null,
    human_zone_hash: null,
    managed_zone_hash: null,
    last_vault_sync_at: NOW,
    enrichment_status: "local_only",
    enriched_at: NOW,
    first_seen_at: NOW - 86_400_000,
    last_seen_at: NOW,
    last_reviewed_at: null,
    created_at: NOW - 86_400_000,
    updated_at: NOW,
    ...partial,
  };
}

function seedNodes(): NodeRecord[] {
  return [
    node({ node_id: "n-sampling", display_name: "LLM Sampling Strategies", node_type: "vault_note", domain_tag: "llm-inference", lifecycle_state: "promoted", mastery_state: "mastered", pig_score: 0.35, summary_short: "Human vault hub on temperature, top-p, and the open question of lossless speedup.", vault_rel_path: "Notes/LLM Sampling Strategies.md", sighting_count: 12, distinct_apps_count: 3 }),
    node({ node_id: "n-paging", display_name: "OS Virtual Memory Paging", node_type: "vault_note", domain_tag: "systems", lifecycle_state: "promoted", mastery_state: "mastered", pig_score: 0.28, summary_short: "Page tables, copy-on-write, and the mapping from virtual pages to physical frames.", vault_rel_path: "Notes/OS Virtual Memory Paging.md", sighting_count: 9 }),
    node({ node_id: "n-local", display_name: "Local-First Architecture", node_type: "vault_note", domain_tag: "distributed-systems", lifecycle_state: "promoted", mastery_state: "mastered", pig_score: 0.31, summary_short: "Offline-first sync. Concurrent inserts at the same cursor still interleave.", vault_rel_path: "Notes/Local-First Architecture.md", sighting_count: 11 }),
    node({ node_id: "n-poly", display_name: "Polynomial Interpolation", node_type: "vault_note", domain_tag: "cryptography", lifecycle_state: "promoted", mastery_state: "mastered", pig_score: 0.29, summary_short: "Lagrange bases and the Schwartz–Zippel lemma.", vault_rel_path: "Notes/Polynomial Interpolation.md", sighting_count: 8 }),
    node({ node_id: "n-kv", display_name: "kv-cache-engine", node_type: "project", domain_tag: "llm-inference", lifecycle_state: "promoted", mastery_state: "applied", pig_score: 0.72, mastery_score: 0.78, summary_short: "Rust paged KV-cache with block rollback.", vault_rel_path: "Projects/kv-cache-engine.md", sighting_count: 14 }),
    node({ node_id: "n-is", display_name: "Importance Sampling", node_type: "algorithm", domain_tag: "llm-inference", lifecycle_state: "promoted", mastery_state: "learning", pig_score: 0.74, summary_short: "Density-ratio estimator behind speculative acceptance.", sighting_count: 4 }),
    node({ node_id: "n-mrs", display_name: "Modified Rejection Sampling", node_type: "algorithm", domain_tag: "llm-inference", lifecycle_state: "promoted", mastery_state: "learning", pig_score: 0.91, summary_short: "Accepts a draft token with probability min(1, p(x)/q(x)) and resamples so the target distribution is unchanged.", vault_bridge_md: "Closes the temperature-drift question in [[LLM Sampling Strategies]] and maps onto rollback in [[kv-cache-engine]].", sighting_count: 5, distinct_apps_count: 3 }),
    node({ node_id: "n-ai", display_name: "Arithmetic Intensity", node_type: "mental_model", domain_tag: "systems", lifecycle_state: "promoted", mastery_state: "learning", pig_score: 0.84, summary_short: "FLOPs per byte moved from memory. Decode at batch 1 sits left of the roofline ridge.", sighting_count: 4 }),
    node({ node_id: "n-paged", display_name: "PagedAttention Block Table", node_type: "data_structure", domain_tag: "llm-inference", lifecycle_state: "frontier", mastery_state: "encountered", pig_score: 0.86, summary_short: "Logical KV blocks mapped onto non-contiguous physical pages.", sighting_count: 6, distinct_apps_count: 3 }),
    node({ node_id: "n-medusa", display_name: "Medusa Heads", node_type: "algorithm", domain_tag: "llm-inference", lifecycle_state: "frontier", mastery_state: "encountered", pig_score: 0.76, summary_short: "Parallel decoding heads on the target model, with no separate draft model.", sighting_count: 4 }),
    node({ node_id: "n-fugue", display_name: "Fugue CRDT", node_type: "data_structure", domain_tag: "distributed-systems", lifecycle_state: "promoted", mastery_state: "learning", pig_score: 0.93, summary_short: "A list CRDT that refuses character interleaving when two peers type at the same cursor.", vault_bridge_md: "Answers the merge bug in [[Local-First Architecture]].", sighting_count: 5 }),
    node({ node_id: "n-hlc", display_name: "Hybrid Logical Clock", node_type: "protocol", domain_tag: "distributed-systems", lifecycle_state: "frontier", mastery_state: "encountered", pig_score: 0.82, summary_short: "Wall-clock time plus a Lamport counter, still causal, still 64 bits.", sighting_count: 6, distinct_apps_count: 3 }),
    node({ node_id: "n-kzg", display_name: "KZG Polynomial Commitments", node_type: "protocol", domain_tag: "cryptography", lifecycle_state: "promoted", mastery_state: "learning", pig_score: 0.95, summary_short: "A 48-byte commitment to a polynomial, with a constant-size opening proof.", vault_bridge_md: "Extends [[Polynomial Interpolation]] with a pairing check.", sighting_count: 7, distinct_apps_count: 3 }),
    node({ node_id: "n-plonk", display_name: "PlonK Permutation Argument", node_type: "algorithm", domain_tag: "cryptography", lifecycle_state: "frontier", mastery_state: "encountered", pig_score: 0.89, summary_short: "One grand-product accumulator that checks every wire copy in the circuit.", sighting_count: 5 }),
  ];
}

type EdgeSeed = [string, string, RelationType, string];

const EDGE_SEEDS: EdgeSeed[] = [
  ["n-is", "n-mrs", "prerequisite_of", "Density ratio behind min(1, p/q)."],
  ["n-mrs", "n-sampling", "bridges_vault", "Closes the lossless-speedup question."],
  ["n-mrs", "n-kv", "applied_in", "Seen while editing kv_cache.rs."],
  ["n-mrs", "n-medusa", "contrasts_with", "Draft model versus extra heads."],
  ["n-mrs", "n-ai", "co_occurred_with", "Paper and profiler in the same session."],
  ["n-paging", "n-paged", "prerequisite_of", "Page tables, applied to KV blocks."],
  ["n-paged", "n-kv", "applied_in", "The block table in the active repo."],
  ["n-fugue", "n-local", "bridges_vault", "Fixes the interleaving note."],
  ["n-hlc", "n-fugue", "co_occurred_with", "Slide and editor, same hour."],
  ["n-poly", "n-kzg", "prerequisite_of", "Commitments sit on interpolation."],
  ["n-kzg", "n-plonk", "prerequisite_of", "PlonK commits the accumulator with KZG."],
];

function seedEdges() {
  return EDGE_SEEDS.map(([source, target, relation, rationale], index) => ({
    edge_id: `e-${index}`,
    source_node_id: source,
    target_node_id: target,
    relation_type: relation,
    weight: 1.2,
    confidence: 0.9,
    provenance: "frontier_ai" as const,
    rationale,
    co_occurrence_count: 2,
    first_seen_at: NOW - 3_600_000,
    last_seen_at: NOW,
  }));
}

const SESSION_ID = "session-demo";

class SampleStore {
  nodes = seedNodes();
  edges = seedEdges();
  observations: ObservationRecord[] = [
    {
      obs_id: "o-1",
      node_id: "n-mrs",
      session_id: SESSION_ID,
      app_bundle_id: "company.thebrowser.Browser",
      app_name: "Arc",
      window_title_redacted: "arXiv:2302.01318 — Speculative Sampling",
      source_locator: "https://arxiv.org/abs/2302.01318",
      capture_tier: "ax_tree" as const,
      attention_role: "focused" as const,
      dwell_sec: 214,
      switch_count: 6,
      was_highlighted: true,
      context_sentence: "Modified rejection sampling keeps the target distribution while the draft model proposes tokens.",
      observed_at: NOW - 300_000,
    },
  ];
  audit: AuditEntryRecord[] = [
    {
      audit_id: "a-1",
      provider: "air_gapped_local",
      model_name: "sample-graph",
      node_id: "n-mrs",
      payload_json: JSON.stringify({
        concept: "Modified Rejection Sampling",
        node_type: "algorithm",
        redacted_context_sentence: "Accepts draft tokens with min(1, p/q).",
        vault_neighbors: [{ title: "LLM Sampling Strategies", mastery: "mastered" }],
      }),
      input_tokens: 180,
      output_tokens: 240,
      estimated_cost_usd: 0,
      sent_at: NOW - 60_000,
    },
  ];

  private stats(): GraphStats {
    const count = (pred: (node: NodeRecord) => boolean) => this.nodes.filter(pred).length;
    return {
      total_nodes: this.nodes.length,
      promoted_nodes: count((node) => node.lifecycle_state === "promoted"),
      frontier_nodes: count((node) => node.lifecycle_state === "frontier"),
      radar_nodes: count((node) => node.lifecycle_state === "radar"),
      mastered_nodes: count((node) => node.mastery_state === "mastered"),
      total_edges: this.edges.length,
      total_sessions: 1,
      total_observations: this.observations.length,
      monthly_spend_usd: this.audit.reduce((sum, row) => sum + row.estimated_cost_usd, 0),
      monthly_budget_usd: 5,
    };
  }

  graph(): FullGraphSnapshot {
    return {
      stats: this.stats(),
      nodes: this.nodes.map((node) => ({ ...node })),
      edges: this.edges.map((edge) => ({ ...edge })),
      sessions: [
        {
          session_id: SESSION_ID,
          inferred_topic: "Speculative decoding and the paged KV cache",
          primary_project_id: "n-kv",
          started_at: NOW - 3_600_000,
          ended_at: null,
          total_active_sec: 2140,
          canvas_rel_path: "Cortex/Canvases/Session Map.canvas",
        },
      ],
    };
  }

  search(query: string): NodeRecord[] {
    const needle = query.trim().toLowerCase();
    if (!needle) return this.nodes.slice(0, 25);
    return this.nodes.filter((node) =>
      `${node.display_name} ${node.canonical_key} ${node.domain_tag ?? ""} ${node.summary_short ?? ""}`
        .toLowerCase()
        .includes(needle),
    );
  }

  private byId(id: string): NodeRecord {
    const found = this.nodes.find((node) => node.node_id === id);
    if (!found) throw new Error(`Unknown node ${id}`);
    return found;
  }

  neighborhood(id: string): GraphNeighborhood {
    const center = this.byId(id);
    const edges = this.edges.filter((edge) => edge.source_node_id === id || edge.target_node_id === id);
    const neighborIds = new Set(edges.flatMap((edge) => [edge.source_node_id, edge.target_node_id]));
    neighborIds.delete(id);
    const readings: ReadingItemRecord[] =
      id === "n-mrs"
        ? [
            { item_id: "r1", node_id: id, rung: "intuition_5m", title: "Assisted generation, drawn out", venue: "Hugging Face", url: "https://huggingface.co/blog/assisted-generation", why_relevant: "The acceptance rule, one picture at a time.", verification_status: "verified_live", http_status: 200, verified_at: NOW, user_read_state: "unread", created_at: NOW },
            { item_id: "r2", node_id: id, rung: "canonical_source", title: "Speculative Sampling", venue: "arXiv:2302.01318", url: "https://arxiv.org/abs/2302.01318", why_relevant: "The lossless proof.", verification_status: "verified_live", http_status: 200, verified_at: NOW, user_read_state: "unread", created_at: NOW },
            { item_id: "r3", node_id: id, rung: "hands_on_code", title: "vLLM speculative worker", venue: "GitHub", url: "https://github.com/vllm-project/vllm", why_relevant: "Block rollback when a draft token is refused.", verification_status: "verified_live", http_status: 200, verified_at: NOW, user_read_state: "unread", created_at: NOW },
          ]
        : [];
    return {
      center: { ...center },
      neighbors: this.nodes.filter((node) => neighborIds.has(node.node_id)),
      edges,
      reading_items: readings,
      recent_observations: this.observations.filter((row) => row.node_id === id),
      aliases: [{ alias_id: `alias-${id}`, node_id: id, alias_norm: center.display_name.toLowerCase(), alias_display: center.display_name, source: "lexical", confidence: 1, created_at: NOW }],
    };
  }

  markdown(id: string): NoteMarkdown {
    const center = this.byId(id);
    const body = `# ${center.display_name}

Your notes stay above the fence.

<!-- cortex:managed:start v1 -->
> [!abstract] 10-Second Anchor
> ${center.summary_short ?? "No synthesis yet."}

### Bridge to Your Vault
${center.vault_bridge_md ?? "No vault neighbor yet."}
<!-- cortex:managed:end -->
`;
    return { rel_path: center.vault_rel_path, markdown: body };
  }

  promote(id: string): PromoteResult {
    const center = this.byId(id);
    center.lifecycle_state = "promoted";
    center.mastery_state = center.mastery_state === "unseen" || center.mastery_state === "encountered" ? "learning" : center.mastery_state;
    center.enrichment_status = "local_only";
    center.vault_rel_path = center.vault_rel_path ?? `Concepts/${center.display_name}.md`;
    center.updated_at = Date.now();
    return { node_id: id, vault_rel_path: center.vault_rel_path, enrichment_status: "local_only" };
  }

  master(id: string): { ok: true } {
    const center = this.byId(id);
    center.mastery_state = "mastered";
    center.mastery_score = 0.95;
    center.mastery_stability = 60;
    return { ok: true };
  }

  dismiss(id: string): { ok: true } {
    this.byId(id).lifecycle_state = "suppressed";
    return { ok: true };
  }

  learningPath(id: string): NodeRecord[] {
    const target = this.byId(id);
    const chain = [target];
    const seen = new Set([id]);
    let cursor = id;
    for (let hop = 0; hop < 6; hop += 1) {
      const edge = this.edges.find(
        (row) => row.target_node_id === cursor && (row.relation_type === "prerequisite_of" || row.relation_type === "extends") && !seen.has(row.source_node_id),
      );
      if (!edge) break;
      seen.add(edge.source_node_id);
      chain.unshift(this.byId(edge.source_node_id));
      cursor = edge.source_node_id;
    }
    return chain;
  }

  debt(): KnowledgeDebtItem[] {
    return this.nodes
      .filter((node) => (node.mastery_state === "unseen" || node.mastery_state === "encountered") && node.sighting_count >= 3 && node.distinct_apps_count >= 2 && node.lifecycle_state !== "suppressed")
      .map((node) => ({
        node: { ...node },
        debt_score: Math.log1p(node.sighting_count) * (1 + 0.5 * node.distinct_apps_count) * (1 + node.pig_score),
        reason: `Seen ${node.sighting_count} times across ${node.distinct_apps_count} apps, still unlearned.`,
      }))
      .sort((a, b) => b.debt_score - a.debt_score);
  }

  holes(): BridgeOpportunity[] {
    const paged = this.nodes.find((node) => node.node_id === "n-paged");
    const hlc = this.nodes.find((node) => node.node_id === "n-hlc");
    const rows: BridgeOpportunity[] = [];
    if (paged) {
      rows.push({ node: { ...paged }, betweenness_score: 30.5, connected_clusters: ["systems", "llm-inference"], bridge_rationale: "Connects OS paging to the KV-cache project." });
    }
    if (hlc) {
      rows.push({ node: { ...hlc }, betweenness_score: 24, connected_clusters: ["distributed-systems", "systems"], bridge_rationale: "Sits between clocks and the local-first notes." });
    }
    return rows;
  }

  ingest(body: WindowSnapshot): IngestOutcome {
    const title = `${body.window_title} ${body.source_locator ?? ""}`.toLowerCase();
    const bundle = body.bundle_id.toLowerCase();
    const blocked =
      body.is_private_window ||
      bundle.includes("1password") ||
      bundle.includes("keychain") ||
      /whatsapp|signal|telegram|mobilesms/.test(bundle) ||
      /\.env|\.pem|id_rsa/.test(title) ||
      /incognito|private browsing/.test(body.window_title.toLowerCase());
    if (blocked) {
      return {
        blocked_reason: body.is_private_window ? "Private window" : `blocked bundle or surface: ${body.app_name}`,
        active_session_id: SESSION_ID,
        raw_token_count: 0,
        stage1_candidate_spans: [],
        promoted_or_updated: [],
        suppressed_mastered_ids: [],
      };
    }
    const selected = body.selected_text?.trim() ?? "";
    const shortSelection = selected.length > 0 && selected.length <= 48 && !/[.?!]/.test(selected);
    const fromTitle = body.window_title.replace(/\s+[—–-]\s+.*$/, "").trim();
    const phrase = (shortSelection ? selected : fromTitle || selected || "Captured concept").slice(0, 80);
    const id = `n-${phrase.toLowerCase().replace(/[^a-z0-9]+/g, "-").slice(0, 24)}-${this.nodes.length}`;
    const created = node({
      node_id: id,
      display_name: phrase,
      node_type: "concept",
      lifecycle_state: "frontier",
      mastery_state: "encountered",
      pig_score: 0.78,
      summary_short: body.viewport_text.slice(0, 220),
      sighting_count: 1,
      distinct_apps_count: 1,
      vault_rel_path: null,
      enrichment_status: "none",
    });
    this.nodes.push(created);
    this.observations.push({
      obs_id: `o-${this.observations.length + 1}`,
      node_id: id,
      session_id: SESSION_ID,
      app_bundle_id: body.bundle_id,
      app_name: body.app_name,
      window_title_redacted: body.window_title.slice(0, 120),
      source_locator: body.source_locator,
      capture_tier: body.capture_tier,
      attention_role: body.role,
      dwell_sec: body.dwell_sec,
      switch_count: body.switch_count,
      was_highlighted: Boolean(body.selected_text),
      context_sentence: body.viewport_text.slice(0, 240),
      observed_at: Date.now(),
    });
    const decision: RoutingDecision = body.dwell_sec >= 60 ? "daily_frontier" : "shadow_radar";
    const scored: ScoredConcept = {
      node_id: id,
      display_name: phrase,
      pig_score: created.pig_score,
      features: { rarity: 0.86, vault_distance: 0.8, attention: Math.min(0.9, body.dwell_sec / 80), cross_window: 0.2, friction_bonus: body.selected_text ? 0.1 : 0 },
      decision,
    };
    return {
      blocked_reason: null,
      active_session_id: SESSION_ID,
      raw_token_count: body.viewport_text.split(/\s+/).filter(Boolean).length,
      stage1_candidate_spans: [{ phrase, normalized: phrase.toLowerCase(), zipf_rarity: 0.86, context_sentence: body.viewport_text.slice(0, 240), was_highlighted: Boolean(body.selected_text) }],
      promoted_or_updated: [scored],
      suppressed_mastered_ids: [],
    };
  }

  sync(): VaultSyncStats {
    return { scanned_files: 4, indexed_nodes: 0, updated_nodes: 4, edges_synced: this.edges.length, errors: [] };
  }

  canvas(target?: string): CanvasExport {
    return {
      rel_path: target ? `Cortex/Canvases/Path - ${target}.canvas` : "Cortex/Canvases/Session Map.canvas",
      canvas_json: JSON.stringify({ nodes: [], edges: [] }),
    };
  }

  seed(): SeedResult {
    this.nodes = seedNodes();
    this.edges = seedEdges();
    return { seeded_nodes: this.nodes.length, seeded_edges: this.edges.length, vault_files: 8 };
  }

  forget(body: ForgetRequest): ForgetStats {
    const before = this.observations.length;
    if (body.domain_or_app) {
      const needle = body.domain_or_app.toLowerCase();
      this.observations = this.observations.filter((row) => !`${row.app_name} ${row.app_bundle_id}`.toLowerCase().includes(needle));
    } else if (body.minutes) {
      const cutoff = Date.now() - body.minutes * 60_000;
      this.observations = this.observations.filter((row) => row.observed_at < cutoff);
    }
    return { observations_deleted: before - this.observations.length, orphan_radar_deleted: 0 };
  }
}

export const sampleStore = new SampleStore();
