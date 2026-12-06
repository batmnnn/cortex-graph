//! `cortex` — local CLI for the Cortex OS knowledge graph.
//!
//! Every command opens the same SQLite KGB, optionally aimed at an Obsidian
//! vault, and prints either a readable report or `--json` for piping.

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use cortex_core::obsidian::ObsidianVaultConfig;
use cortex_core::types::{
    now_ms, AttentionRole, AuditEntryRecord, BridgeOpportunity, CaptureTier, EdgeRecord,
    ForgetStats, GraphNeighborhood, GraphStats, IngestOutcome, KnowledgeDebtItem, MasteryState,
    NodeRecord, ReadingRung, RoutingDecision, SearchFilters, VaultSyncStats, WindowSnapshot,
};
use cortex_core::{CortexConfig, CortexEngine};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Parser)]
#[command(
    name = "cortex",
    version,
    about = "Local knowledge graph for the work already on your screen",
    long_about = "Cortex ingests a window through the privacy firewall, stage-1 filter, \
PIG engine, and knowledge graph, then syncs two-zone notes into an Obsidian vault.",
    arg_required_else_help = true,
    propagate_version = true,
    after_help = "Examples:\n  \
cortex --vault ~/Notes demo\n  \
cortex ingest --app Arc --title \"Speculative Sampling\" --text \"Modified rejection sampling preserves the target distribution.\" --highlight \"rejection sampling\"\n  \
cortex search \"speculative decoding\"\n  \
cortex inspect \"Modified Rejection Sampling\"\n  \
cortex path <node_id> --canvas\n  \
cortex forget --minutes 15 --match slack"
)]
struct Cli {
    /// SQLite knowledge-graph path.
    #[arg(
        long,
        global = true,
        default_value = "./cortex_kgb.sqlite",
        value_name = "PATH"
    )]
    db: PathBuf,

    /// Obsidian vault root. Required to write two-zone notes and canvases.
    #[arg(long, global = true, value_name = "PATH")]
    vault: Option<PathBuf>,

    /// Print machine-readable JSON on stdout. Logs stay on stderr.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Seed the realistic multi-window demo workspace.
    Demo,
    /// Scan the Obsidian vault and sync wikilinks and typed edges into the KGB.
    Sync,
    /// Ingest one window through the privacy firewall, stage-1 filter, PIG, and KGB.
    Ingest {
        /// Application name, for example `Arc` or `Cursor`.
        #[arg(long)]
        app: String,
        /// Window title.
        #[arg(long)]
        title: String,
        /// Viewport text the filter should read.
        #[arg(long)]
        text: String,
        /// Bundle id. Defaults to `local.cortex.<app>`.
        #[arg(long)]
        bundle: Option<String>,
        /// Focused dwell time in seconds.
        #[arg(long, default_value_t = 30)]
        dwell: u32,
        /// Focus switches observed while this window was up.
        #[arg(long, default_value_t = 0)]
        switches: u32,
        /// Highlighted selection. Also feeds the friction bonus.
        #[arg(long)]
        highlight: Option<String>,
        /// Mark the window private. The privacy firewall will block it.
        #[arg(long)]
        private: bool,
    },
    /// Hybrid FTS5 and vector search over the knowledge graph.
    Search {
        /// Query string.
        query: String,
        /// Maximum hits to return.
        #[arg(long, default_value_t = 25)]
        limit: usize,
    },
    /// Print a node's neighborhood, typed edges, reading ladder, and provenance.
    Inspect {
        /// Node id or display name.
        node_id_or_name: String,
    },
    /// Promote a node, enrich it, and write its two-zone Obsidian note.
    Promote {
        /// Node id or display name.
        node_id: String,
    },
    /// Mark a node mastered, updating the personal lexical horizon.
    Master {
        /// Node id or display name.
        node_id: String,
    },
    /// Shortest prerequisite path from the mastered frontier to a target.
    Path {
        /// Target node id or display name.
        target_node_id: String,
        /// Also export a JSON Canvas learning path into the vault.
        #[arg(long)]
        canvas: bool,
    },
    /// List knowledge-debt items: high-signal concepts that are not yet mastered.
    Debt {
        /// Maximum items to return.
        #[arg(long, default_value_t = 25)]
        limit: usize,
    },
    /// List structural-hole bridge opportunities.
    Holes {
        /// Maximum bridges to return.
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    /// Print knowledge-graph statistics.
    Stats,
    /// Print outbound enrichment audit-log entries.
    Audit {
        /// Maximum entries to return, newest first.
        #[arg(long, default_value_t = 25)]
        limit: usize,
    },
    /// Retroactive amnesia: purge recent observations, or ones matching an app or domain.
    Forget {
        /// Forget observations from the last M minutes.
        #[arg(long, value_name = "M")]
        minutes: Option<u64>,
        /// Forget observations whose app, bundle, title, or locator matches this text.
        #[arg(long = "match", value_name = "DOMAIN_OR_APP")]
        match_target: Option<String>,
    },
}

#[tokio::main]
async fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    init_tracing();
    tracing::debug!(db = %cli.db.display(), "opening knowledge graph");
    ensure_db_parent(&cli.db)?;
    let engine = open_engine(&cli)?;
    match cli.command {
        Command::Demo => cmd_demo(&engine, cli.json),
        Command::Sync => cmd_sync(&engine, cli.json),
        Command::Ingest {
            app,
            title,
            text,
            bundle,
            dwell,
            switches,
            highlight,
            private,
        } => cmd_ingest(
            &engine,
            cli.json,
            IngestArgs {
                app,
                title,
                text,
                bundle,
                dwell,
                switches,
                highlight,
                private,
            },
        ),
        Command::Search { query, limit } => cmd_search(&engine, cli.json, &query, limit),
        Command::Inspect { node_id_or_name } => cmd_inspect(&engine, cli.json, &node_id_or_name),
        Command::Promote { node_id } => cmd_promote(&engine, cli.json, &node_id),
        Command::Master { node_id } => cmd_master(&engine, cli.json, &node_id),
        Command::Path {
            target_node_id,
            canvas,
        } => cmd_path(&engine, cli.json, &target_node_id, canvas),
        Command::Debt { limit } => cmd_debt(&engine, cli.json, limit),
        Command::Holes { limit } => cmd_holes(&engine, cli.json, limit),
        Command::Stats => cmd_stats(&engine, cli.json),
        Command::Audit { limit } => cmd_audit(&engine, cli.json, limit),
        Command::Forget {
            minutes,
            match_target,
        } => cmd_forget(&engine, cli.json, minutes, match_target.as_deref()),
    }
}

struct IngestArgs {
    app: String,
    title: String,
    text: String,
    bundle: Option<String>,
    dwell: u32,
    switches: u32,
    highlight: Option<String>,
    private: bool,
}

fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .with_ansi(false)
        .init();
}

fn ensure_db_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
    }
    Ok(())
}

fn open_engine(cli: &Cli) -> Result<CortexEngine> {
    let vault = cli
        .vault
        .as_ref()
        .map(|root| ObsidianVaultConfig::new(root.as_path()));
    let config = CortexConfig {
        db_path: cli.db.clone(),
        vault,
        ..CortexConfig::default()
    };
    CortexEngine::open(config).with_context(|| format!("failed to open {}", cli.db.display()))
}

fn graph_stats(engine: &CortexEngine) -> Result<GraphStats> {
    Ok(engine
        .db
        .get_graph_stats(engine.enrichment.config().monthly_budget_usd)?)
}

fn cmd_demo(engine: &CortexEngine, json: bool) -> Result<()> {
    let (total_nodes, total_edges, vault_files_written) = engine
        .seed_demo_workspace()
        .context("failed to seed the demo workspace")?;
    let stats = graph_stats(engine)?;
    let value = serde_json::json!({
        "total_nodes": total_nodes,
        "total_edges": total_edges,
        "vault_files_written": vault_files_written,
        "stats": stats,
    });
    let mut human = String::new();
    human.push_str("Demo workspace\n");
    human.push_str(&row("nodes", total_nodes));
    human.push_str(&row("edges", total_edges));
    human.push_str(&row("vault files written", vault_files_written));
    if engine.vault.is_none() {
        human.push_str("  pass --vault <path> to write the Obsidian notes and session canvas\n");
    } else if let Some(vault) = &engine.vault {
        human.push_str(&row("vault", vault.vault_root.display()));
    }
    human.push('\n');
    human.push_str(&format_stats(&stats));
    print_result(json, value, human)
}

fn cmd_sync(engine: &CortexEngine, json: bool) -> Result<()> {
    let stats = engine
        .sync_obsidian_vault_full()
        .context("failed to sync the Obsidian vault")?;
    let human = format_vault_sync(&stats);
    print_result(json, serde_json::to_value(&stats)?, human)
}

fn cmd_ingest(engine: &CortexEngine, json: bool, args: IngestArgs) -> Result<()> {
    let app = require_nonempty("--app", &args.app)?;
    let title = require_nonempty("--title", &args.title)?;
    let text = require_nonempty("--text", &args.text)?;
    let bundle_id = match args.bundle.as_deref().map(str::trim) {
        Some(bundle) if !bundle.is_empty() => bundle.to_string(),
        _ => default_bundle_id(app),
    };
    let snapshot = WindowSnapshot {
        bundle_id,
        app_name: app.to_string(),
        window_title: title.to_string(),
        source_locator: None,
        role: AttentionRole::Focused,
        capture_tier: CaptureTier::ManualHud,
        dwell_sec: args.dwell,
        switch_count: args.switches,
        is_private_window: args.private,
        selected_text: args
            .highlight
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string),
        viewport_text: text.to_string(),
        observed_at_ms: now_ms(),
    };
    let outcome = engine
        .ingest_window_snapshot(&snapshot)
        .context("failed to ingest the window snapshot")?;
    let human = format_ingest(engine, &snapshot, &outcome)?;
    print_result(json, serde_json::to_value(&outcome)?, human)
}

fn cmd_search(engine: &CortexEngine, json: bool, query: &str, limit: usize) -> Result<()> {
    let query = require_nonempty("query", query)?;
    let filters = SearchFilters {
        limit: Some(limit),
        ..SearchFilters::default()
    };
    let hits = engine
        .search_kgb(query, &filters)
        .context("search failed")?;
    let human = format_search(query, &hits);
    print_result(json, serde_json::to_value(&hits)?, human)
}

fn cmd_inspect(engine: &CortexEngine, json: bool, token: &str) -> Result<()> {
    let node = resolve_node(engine, token)?;
    let neighborhood = engine
        .db
        .get_neighborhood(&node.node_id, 1)
        .context("failed to load the neighborhood")?;
    let human = format_neighborhood(&neighborhood);
    print_result(json, serde_json::to_value(&neighborhood)?, human)
}

fn cmd_promote(engine: &CortexEngine, json: bool, token: &str) -> Result<()> {
    let node = resolve_node(engine, token)?;
    let promoted = engine
        .promote_node(&node.node_id, true)
        .context("failed to promote the node")?;
    let human = format_promoted(engine, &promoted);
    print_result(json, serde_json::to_value(&promoted)?, human)
}

fn cmd_master(engine: &CortexEngine, json: bool, token: &str) -> Result<()> {
    let node = resolve_node(engine, token)?;
    engine
        .mark_mastered(&node.node_id)
        .context("failed to mark the node mastered")?;
    let updated = engine
        .db
        .get_node(&node.node_id)?
        .context("node disappeared after mastery update")?;
    let human = format_mastered(&updated);
    print_result(json, serde_json::to_value(&updated)?, human)
}

fn cmd_path(engine: &CortexEngine, json: bool, token: &str, canvas: bool) -> Result<()> {
    let target = resolve_node(engine, token)?;
    let path = engine
        .find_learning_path(&target.node_id)
        .context("failed to compute the learning path")?;
    let canvas_export = if canvas {
        Some(
            engine
                .export_learning_path_canvas(&target.node_id)
                .context("failed to export the learning-path canvas")?,
        )
    } else {
        None
    };
    let written = canvas && engine.vault.is_some();
    let value = serde_json::json!({
        "target_node_id": target.node_id,
        "target_name": target.display_name,
        "steps": path,
        "canvas": canvas_export.as_ref().map(|(rel_path, document)| {
            serde_json::json!({
                "rel_path": rel_path,
                "written": written,
                "document": parse_json_or_string(document),
            })
        }),
    });
    let human = format_path(engine, &target, &path, canvas_export.as_ref(), written);
    print_result(json, value, human)
}

fn cmd_debt(engine: &CortexEngine, json: bool, limit: usize) -> Result<()> {
    let items = engine
        .get_knowledge_debt(limit)
        .context("failed to list knowledge debt")?;
    let human = format_debt(&items);
    print_result(json, serde_json::to_value(&items)?, human)
}

fn cmd_holes(engine: &CortexEngine, json: bool, limit: usize) -> Result<()> {
    let holes = engine
        .get_structural_holes(limit)
        .context("failed to list structural holes")?;
    let human = format_holes(&holes);
    print_result(json, serde_json::to_value(&holes)?, human)
}

fn cmd_stats(engine: &CortexEngine, json: bool) -> Result<()> {
    let stats = graph_stats(engine)?;
    print_result(json, serde_json::to_value(&stats)?, format_stats(&stats))
}

fn cmd_audit(engine: &CortexEngine, json: bool, limit: usize) -> Result<()> {
    let entries = engine
        .db
        .list_audit_entries(limit, 0)
        .context("failed to read the outbound audit log")?;
    let human = format_audit(&entries);
    print_result(json, serde_json::to_value(&entries)?, human)
}

fn cmd_forget(
    engine: &CortexEngine,
    json: bool,
    minutes: Option<u64>,
    match_target: Option<&str>,
) -> Result<()> {
    let needle = match_target.map(str::trim).filter(|text| !text.is_empty());
    if minutes.is_none() && needle.is_none() {
        anyhow::bail!("pass --minutes <m>, --match <domain_or_app>, or both");
    }
    if match_target.is_some() && needle.is_none() {
        anyhow::bail!("--match must not be empty");
    }

    let mut observations_deleted = 0usize;
    let mut orphan_radar_deleted = 0usize;
    if let Some(needle) = needle {
        let stats = engine
            .db
            .forget_domain_or_app(needle)
            .with_context(|| format!("failed to forget matches for {needle:?}"))?;
        add_forget(&mut observations_deleted, &mut orphan_radar_deleted, stats);
    }
    if let Some(minutes) = minutes {
        let since = since_ms(minutes);
        let stats = engine
            .db
            .forget_since(since)
            .with_context(|| format!("failed to forget the last {minutes} minutes"))?;
        add_forget(&mut observations_deleted, &mut orphan_radar_deleted, stats);
    }

    let value = serde_json::json!({
        "minutes": minutes,
        "match": needle,
        "observations_deleted": observations_deleted,
        "orphan_radar_deleted": orphan_radar_deleted,
    });
    let mut human = String::from("Retroactive amnesia\n");
    if let Some(minutes) = minutes {
        human.push_str(&row("window", format!("last {minutes} minutes")));
    }
    if let Some(needle) = needle {
        human.push_str(&row("match", needle));
    }
    human.push_str(&row("observations deleted", observations_deleted));
    human.push_str(&row("orphan radar deleted", orphan_radar_deleted));
    print_result(json, value, human)
}

fn add_forget(observations: &mut usize, orphans: &mut usize, stats: ForgetStats) {
    *observations = observations.saturating_add(stats.observations_deleted);
    *orphans = orphans.saturating_add(stats.orphan_radar_deleted);
}

fn since_ms(minutes: u64) -> i64 {
    let delta = minutes.saturating_mul(60_000);
    let delta_i = i64::try_from(delta).unwrap_or(i64::MAX);
    now_ms().saturating_sub(delta_i)
}

fn resolve_node(engine: &CortexEngine, token: &str) -> Result<NodeRecord> {
    let token = token.trim();
    if token.is_empty() {
        anyhow::bail!("node id or name is empty");
    }
    if let Some(node) = engine.db.get_node(token)? {
        return Ok(node);
    }
    if let Some(node) = engine.db.get_node_by_canonical_key(token)? {
        return Ok(node);
    }
    if let Some(node) = engine.db.find_node_by_alias_norm(token)? {
        return Ok(node);
    }
    let nodes = engine.db.list_all_nodes()?;
    let exact: Vec<NodeRecord> = nodes
        .into_iter()
        .filter(|node| node.display_name.eq_ignore_ascii_case(token))
        .collect();
    match exact.as_slice() {
        [only] => Ok(only.clone()),
        [] => anyhow::bail!("no node found for {token:?}"),
        many => {
            let listed = many
                .iter()
                .map(|node| format!("{} ({})", node.display_name, node.node_id))
                .collect::<Vec<_>>()
                .join(", ");
            anyhow::bail!("ambiguous name {token:?}; matches {listed}")
        }
    }
}

fn require_nonempty<'a>(flag: &str, value: &'a str) -> Result<&'a str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        anyhow::bail!("{flag} must not be empty");
    }
    Ok(trimmed)
}

fn default_bundle_id(app: &str) -> String {
    let mut slug = String::new();
    let mut prev_dot = false;
    for ch in app.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dot = false;
        } else if !prev_dot && !slug.is_empty() {
            slug.push('.');
            prev_dot = true;
        }
    }
    while slug.ends_with('.') {
        slug.pop();
    }
    if slug.is_empty() {
        slug.push_str("app");
    }
    format!("local.cortex.{slug}")
}

fn print_result(json: bool, value: serde_json::Value, human: String) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else if human.ends_with('\n') {
        print!("{human}");
    } else {
        println!("{human}");
    }
    Ok(())
}

fn row(label: &str, value: impl std::fmt::Display) -> String {
    format!("  {label:<22} {value}\n")
}

fn format_stats(stats: &GraphStats) -> String {
    let mut out = String::from("Graph\n");
    out.push_str(&row("nodes", stats.total_nodes));
    out.push_str(&row("promoted", stats.promoted_nodes));
    out.push_str(&row("frontier", stats.frontier_nodes));
    out.push_str(&row("radar", stats.radar_nodes));
    out.push_str(&row("mastered", stats.mastered_nodes));
    out.push_str(&row("edges", stats.total_edges));
    out.push_str(&row("sessions", stats.total_sessions));
    out.push_str(&row("observations", stats.total_observations));
    out.push_str(&row(
        "monthly spend",
        format!(
            "{} / {}",
            format_usd(stats.monthly_spend_usd),
            format_usd(stats.monthly_budget_usd)
        ),
    ));
    out
}

fn format_vault_sync(stats: &VaultSyncStats) -> String {
    let mut out = String::from("Vault sync\n");
    out.push_str(&row("scanned files", stats.scanned_files));
    out.push_str(&row("indexed nodes", stats.indexed_nodes));
    out.push_str(&row("updated nodes", stats.updated_nodes));
    out.push_str(&row("edges synced", stats.edges_synced));
    if stats.errors.is_empty() {
        out.push_str(&row("errors", "none"));
    } else {
        out.push_str(&row("errors", stats.errors.len()));
        for error in &stats.errors {
            out.push_str(&format!("    {error}\n"));
        }
    }
    out
}

fn format_ingest(
    engine: &CortexEngine,
    snapshot: &WindowSnapshot,
    outcome: &IngestOutcome,
) -> Result<String> {
    let mut out = String::from("Ingest\n");
    out.push_str(&row("app", &snapshot.app_name));
    out.push_str(&row("bundle", &snapshot.bundle_id));
    out.push_str(&row("title", &snapshot.window_title));
    out.push_str(&row(
        "dwell",
        format!(
            "{}s, {} switches",
            snapshot.dwell_sec, snapshot.switch_count
        ),
    ));
    out.push_str(&row("session", &outcome.active_session_id));
    out.push_str(&row("tokens", outcome.raw_token_count));
    if let Some(reason) = &outcome.blocked_reason {
        out.push_str(&row("privacy", format!("blocked ({reason})")));
        return Ok(out);
    }
    out.push_str(&row("privacy", "allowed"));
    out.push_str(&row("stage-1 spans", outcome.stage1_candidate_spans.len()));
    out.push_str(&row("routed concepts", outcome.promoted_or_updated.len()));
    out.push_str(&row(
        "suppressed mastered",
        outcome.suppressed_mastered_ids.len(),
    ));

    if !outcome.stage1_candidate_spans.is_empty() {
        out.push_str("\nStage-1 spans\n");
        for span in &outcome.stage1_candidate_spans {
            let mark = if span.was_highlighted {
                "highlighted"
            } else {
                "plain"
            };
            out.push_str(&format!(
                "  - {}  rarity {}  {mark}\n",
                span.phrase,
                format_unit(span.zipf_rarity)
            ));
            if !span.context_sentence.is_empty() {
                out.push_str(&format!("    {}\n", span.context_sentence));
            }
        }
    }

    if !outcome.promoted_or_updated.is_empty() {
        out.push_str("\nRouted concepts\n");
        for concept in &outcome.promoted_or_updated {
            out.push_str(&format!(
                "  - {}  pig {}  {}\n",
                concept.display_name,
                format_unit(concept.pig_score),
                routing_label(concept.decision)
            ));
            out.push_str(&format!("    id {}\n", concept.node_id));
            out.push_str(&format!(
                "    rarity {}  vault distance {}  attention {}  cross-window {}  friction {}\n",
                format_unit(concept.features.rarity),
                format_unit(concept.features.vault_distance),
                format_unit(concept.features.attention),
                format_unit(concept.features.cross_window),
                format_unit(concept.features.friction_bonus)
            ));
        }
    }

    if !outcome.suppressed_mastered_ids.is_empty() {
        out.push_str("\nSuppressed mastered\n");
        for id in &outcome.suppressed_mastered_ids {
            let name = engine
                .db
                .get_node(id)?
                .map(|node| node.display_name)
                .unwrap_or_else(|| id.clone());
            out.push_str(&format!("  - {name}\n    id {id}\n"));
        }
    }
    Ok(out)
}

fn format_search(query: &str, hits: &[NodeRecord]) -> String {
    let mut out = format!(
        "Search  {query:?}  {} hit{}\n",
        hits.len(),
        plural(hits.len())
    );
    if hits.is_empty() {
        out.push_str("  no matches\n");
        return out;
    }
    for (index, node) in hits.iter().enumerate() {
        out.push_str(&format!("\n  {}. {}\n", index + 1, node.display_name));
        out.push_str(&format!(
            "     {} · {} · {} · pig {}\n",
            node.node_type,
            node.lifecycle_state.as_str(),
            node.mastery_state.as_str(),
            format_unit(node.pig_score)
        ));
        if let Some(domain) = &node.domain_tag {
            out.push_str(&format!("     domain {domain}\n"));
        }
        out.push_str(&format!("     id {}\n", node.node_id));
        if let Some(summary) = node
            .summary_short
            .as_deref()
            .filter(|text| !text.is_empty())
        {
            out.push_str(&format!("     {summary}\n"));
        }
    }
    out
}

fn format_neighborhood(neighborhood: &GraphNeighborhood) -> String {
    let names = name_index(neighborhood);
    let center = &neighborhood.center;
    let mut out = format!("{}\n", center.display_name);
    out.push_str(&row("id", &center.node_id));
    out.push_str(&row("type", center.node_type.as_str()));
    out.push_str(&row("domain", center.domain_tag.as_deref().unwrap_or("—")));
    out.push_str(&row("lifecycle", center.lifecycle_state.as_str()));
    out.push_str(&row(
        "mastery",
        format!(
            "{}  score {}  stability {}",
            center.mastery_state.as_str(),
            format_unit(center.mastery_score),
            format_one(center.mastery_stability)
        ),
    ));
    out.push_str(&row("pig", format_unit(center.pig_score)));
    out.push_str(&row("vault distance", format_unit(center.vault_distance)));
    out.push_str(&row(
        "sightings",
        format!(
            "{} across {} apps, dwell {}",
            center.sighting_count,
            center.distinct_apps_count,
            format_duration(center.total_dwell_sec)
        ),
    ));
    out.push_str(&row("enrichment", center.enrichment_status.as_str()));
    out.push_str(&row(
        "vault",
        center.vault_rel_path.as_deref().unwrap_or("—"),
    ));
    out.push_str(&row("first seen", format_utc_ms(center.first_seen_at)));
    out.push_str(&row("last seen", format_utc_ms(center.last_seen_at)));
    if let Some(summary) = center
        .summary_short
        .as_deref()
        .filter(|text| !text.is_empty())
    {
        out.push_str("\nSummary\n");
        out.push_str(&indent_block(summary, "  "));
        out.push('\n');
    }
    if let Some(bridge) = center
        .vault_bridge_md
        .as_deref()
        .filter(|text| !text.is_empty())
    {
        out.push_str("\nVault bridge\n");
        out.push_str(&indent_block(bridge, "  "));
        out.push('\n');
    }

    out.push_str(&format!("\nAliases ({})\n", neighborhood.aliases.len()));
    if neighborhood.aliases.is_empty() {
        out.push_str("  (none)\n");
    } else {
        for alias in &neighborhood.aliases {
            out.push_str(&format!(
                "  - {}  ({}, {})\n",
                alias.alias_display,
                alias.source,
                format_unit(alias.confidence)
            ));
        }
    }

    out.push_str(&format!("\nNeighbors ({})\n", neighborhood.neighbors.len()));
    if neighborhood.neighbors.is_empty() {
        out.push_str("  (none)\n");
    } else {
        for neighbor in &neighborhood.neighbors {
            out.push_str(&format!(
                "  - {}  {} · {} · {}\n    id {}\n",
                neighbor.display_name,
                neighbor.node_type,
                neighbor.lifecycle_state.as_str(),
                neighbor.mastery_state.as_str(),
                neighbor.node_id
            ));
        }
    }

    out.push_str(&format!("\nTyped edges ({})\n", neighborhood.edges.len()));
    if neighborhood.edges.is_empty() {
        out.push_str("  (none)\n");
    } else {
        for edge in &neighborhood.edges {
            out.push_str(&format_edge(edge, &names));
        }
    }

    out.push_str("\nReading ladder\n");
    out.push_str(&format_reading_ladder(neighborhood, &names));

    out.push_str(&format!(
        "\nProvenance ({})\n",
        neighborhood.recent_observations.len()
    ));
    if neighborhood.recent_observations.is_empty() {
        out.push_str("  (none)\n");
    } else {
        for obs in &neighborhood.recent_observations {
            let name = names
                .get(&obs.node_id)
                .map(String::as_str)
                .unwrap_or(obs.node_id.as_str());
            out.push_str(&format!(
                "  - {}  {}  {}  {}\n",
                format_utc_ms(obs.observed_at),
                obs.app_name,
                obs.capture_tier.as_str(),
                obs.attention_role.as_str()
            ));
            out.push_str(&format!("    node {name}\n"));
            out.push_str(&format!("    title {}\n", obs.window_title_redacted));
            if let Some(locator) = &obs.source_locator {
                out.push_str(&format!("    locator {locator}\n"));
            }
            out.push_str(&format!(
                "    dwell {}  switches {}  {}\n",
                format_duration(obs.dwell_sec),
                obs.switch_count,
                if obs.was_highlighted {
                    "highlighted"
                } else {
                    "not highlighted"
                }
            ));
            if let Some(sentence) = obs
                .context_sentence
                .as_deref()
                .filter(|text| !text.is_empty())
            {
                out.push_str(&format!("    {sentence}\n"));
            }
        }
    }
    out
}

fn format_edge(edge: &EdgeRecord, names: &HashMap<String, String>) -> String {
    let source = names
        .get(&edge.source_node_id)
        .map(String::as_str)
        .unwrap_or(edge.source_node_id.as_str());
    let target = names
        .get(&edge.target_node_id)
        .map(String::as_str)
        .unwrap_or(edge.target_node_id.as_str());
    let mut out = format!(
        "  - {}  {source} → {target}\n    weight {}  confidence {}  provenance {}  co-occurrences {}\n",
        edge.relation_type,
        format_one(edge.weight),
        format_unit(edge.confidence),
        edge.provenance.as_str(),
        edge.co_occurrence_count
    );
    if let Some(rationale) = edge.rationale.as_deref().filter(|text| !text.is_empty()) {
        out.push_str(&format!("    {rationale}\n"));
    }
    out
}

fn format_reading_ladder(
    neighborhood: &GraphNeighborhood,
    names: &HashMap<String, String>,
) -> String {
    if neighborhood.reading_items.is_empty() {
        return "  (none)\n".to_string();
    }
    let center_id = neighborhood.center.node_id.as_str();
    let mut items = neighborhood.reading_items.clone();
    items.sort_by(|left, right| {
        let left_rank = if left.node_id == center_id { 0 } else { 1 };
        let right_rank = if right.node_id == center_id { 0 } else { 1 };
        left_rank
            .cmp(&right_rank)
            .then_with(|| left.node_id.cmp(&right.node_id))
            .then_with(|| rung_order(left.rung).cmp(&rung_order(right.rung)))
            .then_with(|| left.title.cmp(&right.title))
    });

    let mut out = String::new();
    let mut current = String::new();
    for item in &items {
        if item.node_id != current {
            let name = names
                .get(&item.node_id)
                .map(String::as_str)
                .unwrap_or(item.node_id.as_str());
            out.push_str(&format!("  {name}\n"));
            current = item.node_id.clone();
        }
        out.push_str(&format!(
            "    [{}] {}\n    {}  {}\n",
            item.rung.display_label(),
            item.title,
            item.venue,
            item.url
        ));
        if !item.why_relevant.is_empty() {
            out.push_str(&format!("    {}\n", item.why_relevant));
        }
        out.push_str(&format!(
            "    {}  read {}\n",
            item.verification_status, item.user_read_state
        ));
        if let Some(status) = item.http_status {
            out.push_str(&format!("    http {status}\n"));
        }
    }
    out
}

fn format_promoted(engine: &CortexEngine, node: &NodeRecord) -> String {
    let mut out = String::from("Promoted and enriched\n");
    out.push_str(&row("name", &node.display_name));
    out.push_str(&row("id", &node.node_id));
    out.push_str(&row("lifecycle", node.lifecycle_state.as_str()));
    out.push_str(&row("mastery", node.mastery_state.as_str()));
    out.push_str(&row("enrichment", node.enrichment_status.as_str()));
    match &node.vault_rel_path {
        Some(path) => {
            out.push_str(&row("note", path));
            if let Some(vault) = &engine.vault {
                out.push_str(&row("wrote", vault.vault_root.join(path).display()));
            }
        }
        None => {
            out.push_str(&row("note", "not written"));
            out.push_str("  pass --vault <path> to write the two-zone Obsidian note\n");
        }
    }
    if let Some(summary) = node
        .summary_short
        .as_deref()
        .filter(|text| !text.is_empty())
    {
        out.push_str("\nSummary\n");
        out.push_str(&indent_block(summary, "  "));
        out.push('\n');
    }
    out
}

fn format_mastered(node: &NodeRecord) -> String {
    let mut out = String::from("Marked mastered. Personal lexical horizon updated.\n");
    out.push_str(&row("name", &node.display_name));
    out.push_str(&row("id", &node.node_id));
    out.push_str(&row("mastery", node.mastery_state.as_str()));
    out.push_str(&row("score", format_unit(node.mastery_score)));
    out.push_str(&row("stability", format_one(node.mastery_stability)));
    out.push_str(&row("vault", node.vault_rel_path.as_deref().unwrap_or("—")));
    out
}

fn format_path(
    engine: &CortexEngine,
    target: &NodeRecord,
    path: &[NodeRecord],
    canvas: Option<&(String, String)>,
    written: bool,
) -> String {
    let mut out = format!(
        "Learning path  {}  {} step{}\n",
        target.display_name,
        path.len(),
        plural(path.len())
    );
    if path.is_empty() {
        out.push_str("  no prerequisite chain\n");
    } else if path.len() == 1 && path[0].mastery_state == MasteryState::Mastered {
        out.push_str("  target is already inside the mastered frontier\n");
    }
    for (index, step) in path.iter().enumerate() {
        let marker = if step.node_id == target.node_id {
            "  target"
        } else {
            ""
        };
        out.push_str(&format!(
            "  {}. {}  {} · {} · {}{marker}\n     id {}\n",
            index + 1,
            step.display_name,
            step.node_type,
            step.lifecycle_state.as_str(),
            step.mastery_state.as_str(),
            step.node_id
        ));
    }
    if let Some((rel_path, _)) = canvas {
        out.push_str("\nCanvas\n");
        out.push_str(&row("path", rel_path));
        if written {
            if let Some(vault) = &engine.vault {
                out.push_str(&row("wrote", vault.vault_root.join(rel_path).display()));
            }
        } else {
            out.push_str("  not written; pass --vault <path> to export the .canvas file\n");
        }
    }
    out
}

fn format_debt(items: &[KnowledgeDebtItem]) -> String {
    let mut out = format!(
        "Knowledge debt  {} item{}\n",
        items.len(),
        plural(items.len())
    );
    if items.is_empty() {
        out.push_str("  none\n");
        return out;
    }
    for (index, item) in items.iter().enumerate() {
        out.push_str(&format!(
            "\n  {}. {}  debt {}\n",
            index + 1,
            item.node.display_name,
            format_unit(item.debt_score)
        ));
        out.push_str(&format!(
            "     {} · {} · pig {} · {} sightings · {} apps\n",
            item.node.node_type,
            item.node.mastery_state.as_str(),
            format_unit(item.node.pig_score),
            item.node.sighting_count,
            item.node.distinct_apps_count
        ));
        out.push_str(&format!("     id {}\n", item.node.node_id));
        if !item.reason.is_empty() {
            out.push_str(&format!("     {}\n", item.reason));
        }
    }
    out
}

fn format_holes(holes: &[BridgeOpportunity]) -> String {
    let mut out = format!(
        "Structural holes  {} bridge{}\n",
        holes.len(),
        plural(holes.len())
    );
    if holes.is_empty() {
        out.push_str("  none\n");
        return out;
    }
    for (index, hole) in holes.iter().enumerate() {
        let clusters = if hole.connected_clusters.is_empty() {
            "—".to_string()
        } else {
            hole.connected_clusters.join(", ")
        };
        out.push_str(&format!(
            "\n  {}. {}  betweenness {}\n",
            index + 1,
            hole.node.display_name,
            format_unit(hole.betweenness_score)
        ));
        out.push_str(&format!(
            "     {} · {} · {}\n",
            hole.node.node_type,
            hole.node.lifecycle_state.as_str(),
            hole.node.domain_tag.as_deref().unwrap_or("—")
        ));
        out.push_str(&format!("     clusters {clusters}\n"));
        out.push_str(&format!("     id {}\n", hole.node.node_id));
        if !hole.bridge_rationale.is_empty() {
            out.push_str(&format!("     {}\n", hole.bridge_rationale));
        }
    }
    out
}

fn format_audit(entries: &[AuditEntryRecord]) -> String {
    let mut out = format!(
        "Outbound audit  {} entr{}\n",
        entries.len(),
        if entries.len() == 1 { "y" } else { "ies" }
    );
    if entries.is_empty() {
        out.push_str("  none\n");
        return out;
    }
    for entry in entries {
        out.push_str(&format!(
            "\n  {}  {}  {}\n",
            format_utc_ms(entry.sent_at),
            entry.provider,
            entry.model_name.as_deref().unwrap_or("—")
        ));
        out.push_str(&format!("  id {}\n", entry.audit_id));
        out.push_str(&format!(
            "  node {}\n",
            entry.node_id.as_deref().unwrap_or("—")
        ));
        out.push_str(&format!(
            "  tokens in {}  out {}  cost {}\n",
            entry.input_tokens,
            entry.output_tokens,
            format_usd(entry.estimated_cost_usd)
        ));
        out.push_str("  payload\n");
        out.push_str(&indent_block(&pretty_payload(&entry.payload_json), "    "));
        out.push('\n');
    }
    out
}

fn parse_json_or_string(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap_or_else(|_| serde_json::Value::String(text.to_string()))
}

fn pretty_payload(payload: &str) -> String {
    let rendered = match serde_json::from_str::<serde_json::Value>(payload) {
        Ok(value) => serde_json::to_string_pretty(&value).unwrap_or_else(|_| payload.to_string()),
        Err(_) => payload.to_string(),
    };
    const CAP: usize = 4_000;
    if rendered.chars().count() <= CAP {
        return rendered;
    }
    let truncated: String = rendered.chars().take(CAP).collect();
    format!("{truncated}\n… payload truncated; pass --json for the full entry")
}

fn name_index(neighborhood: &GraphNeighborhood) -> HashMap<String, String> {
    let mut names = HashMap::new();
    names.insert(
        neighborhood.center.node_id.clone(),
        neighborhood.center.display_name.clone(),
    );
    for neighbor in &neighborhood.neighbors {
        names.insert(neighbor.node_id.clone(), neighbor.display_name.clone());
    }
    names
}

fn routing_label(decision: RoutingDecision) -> &'static str {
    match decision {
        RoutingDecision::Drop => "drop",
        RoutingDecision::ShadowRadar => "shadow_radar",
        RoutingDecision::DailyFrontier => "daily_frontier",
        RoutingDecision::AutoPromoteVault => "auto_promote_vault",
        RoutingDecision::SilentVaultBacklink => "silent_vault_backlink",
    }
}

fn rung_order(rung: ReadingRung) -> u8 {
    match rung {
        ReadingRung::Intuition5m => 0,
        ReadingRung::CanonicalSource => 1,
        ReadingRung::HandsOnCode => 2,
    }
}

fn plural(count: usize) -> &'static str {
    if count == 1 {
        ""
    } else {
        "s"
    }
}

fn format_unit(value: f64) -> String {
    format!("{value:.2}")
}

fn format_one(value: f64) -> String {
    format!("{value:.1}")
}

fn format_usd(amount: f64) -> String {
    if amount == 0.0 {
        "$0.00".to_string()
    } else if amount.abs() < 1.0 {
        format!("${amount:.4}")
    } else {
        format!("${amount:.2}")
    }
}

fn format_duration(sec: i64) -> String {
    if sec < 60 {
        format!("{sec}s")
    } else if sec < 3_600 {
        format!("{}m {:02}s", sec / 60, sec % 60)
    } else {
        format!("{}h {:02}m", sec / 3_600, (sec % 3_600) / 60)
    }
}

fn indent_block(text: &str, pad: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    text.lines()
        .map(|line| format!("{pad}{line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Civil UTC timestamp from Unix milliseconds. Howard Hinnant's `civil_from_days`.
fn format_utc_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = tod / 3_600;
    let minute = (tod % 3_600) / 60;
    let second = tod % 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year as i32, month as u32, day as u32)
}

#[cfg(test)]
mod tests {
    use super::{
        civil_from_days, default_bundle_id, format_duration, format_usd, format_utc_ms,
        routing_label,
    };
    use cortex_core::types::RoutingDecision;

    #[test]
    fn utc_epoch_and_known_instant() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(format_utc_ms(0), "1970-01-01 00:00:00.000Z");
        assert_eq!(format_utc_ms(1_500), "1970-01-01 00:00:01.500Z");
        assert_eq!(format_utc_ms(1_704_067_200_000), "2024-01-01 00:00:00.000Z");
    }

    #[test]
    fn bundle_id_slug() {
        assert_eq!(default_bundle_id("Arc"), "local.cortex.arc");
        assert_eq!(
            default_bundle_id("Visual Studio Code"),
            "local.cortex.visual.studio.code"
        );
        assert_eq!(default_bundle_id("---"), "local.cortex.app");
    }

    #[test]
    fn money_and_duration_labels() {
        assert_eq!(format_usd(0.0), "$0.00");
        assert_eq!(format_usd(0.0042), "$0.0042");
        assert_eq!(format_usd(5.0), "$5.00");
        assert_eq!(format_duration(45), "45s");
        assert_eq!(format_duration(90), "1m 30s");
        assert_eq!(format_duration(3_660), "1h 01m");
    }

    #[test]
    fn routing_labels_match_serde_names() {
        assert_eq!(routing_label(RoutingDecision::Drop), "drop");
        assert_eq!(routing_label(RoutingDecision::ShadowRadar), "shadow_radar");
        assert_eq!(
            routing_label(RoutingDecision::DailyFrontier),
            "daily_frontier"
        );
        assert_eq!(
            routing_label(RoutingDecision::AutoPromoteVault),
            "auto_promote_vault"
        );
        assert_eq!(
            routing_label(RoutingDecision::SilentVaultBacklink),
            "silent_vault_backlink"
        );
    }
}
