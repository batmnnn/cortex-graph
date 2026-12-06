//! Bidirectional Obsidian vault synchronization.
//!
//! Three pieces sit behind one configuration:
//!
//! - [`markdown`] — two-zone sacred-human Markdown parser and writer
//! - [`canvas`] — JSON Canvas 1.0 session maps and learning paths
//! - [`indexer`] — cold-start vault scan and incremental diff
//!
//! Zone 1 (human prose outside YAML frontmatter and the managed fence) is
//! hashed with BLAKE3 and must survive every rewrite unchanged.

pub mod canvas;
pub mod indexer;
pub mod markdown;

pub use canvas::{generate_learning_path_canvas, generate_session_canvas, write_canvas_file};
pub use indexer::{
    diff_vault_scans, render_daily_briefing, sanitize_filename, scan_obsidian_vault,
    zone2_write_should_defer, ScannedVaultFile, VaultScanDelta, ZONE2_DEFER_WINDOW_MS,
};
pub use markdown::{
    atomic_write_file, parse_obsidian_markdown, render_managed_zone, render_or_update_note,
    ParsedNote, MANAGED_END, MANAGED_START, MANAGED_START_PREFIX,
};

use std::path::PathBuf;

/// User-remappable Obsidian vault layout from PRD §6.1.
///
/// Cortex never scatters managed files at the vault root. Concepts, daily
/// briefings, and canvases each live under a configurable directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObsidianVaultConfig {
    pub vault_root: PathBuf,
    /// Promoted concept / algorithm / mental-model notes. Default `Concepts`.
    pub concepts_dir: String,
    /// Daily frontier digests. Default `Cortex/Daily Briefings`.
    pub briefings_dir: String,
    /// JSON Canvas 1.0 maps. Default `Cortex/Canvases`.
    pub canvases_dir: String,
}

impl Default for ObsidianVaultConfig {
    fn default() -> Self {
        Self {
            vault_root: PathBuf::new(),
            concepts_dir: "Concepts".to_string(),
            briefings_dir: "Cortex/Daily Briefings".to_string(),
            canvases_dir: "Cortex/Canvases".to_string(),
        }
    }
}

impl ObsidianVaultConfig {
    pub fn new(vault_root: impl Into<PathBuf>) -> Self {
        Self {
            vault_root: vault_root.into(),
            ..Self::default()
        }
    }

    pub fn concepts_path(&self) -> PathBuf {
        self.vault_root.join(&self.concepts_dir)
    }

    pub fn briefings_path(&self) -> PathBuf {
        self.vault_root.join(&self.briefings_dir)
    }

    pub fn canvases_path(&self) -> PathBuf {
        self.vault_root.join(&self.canvases_dir)
    }

    /// `Concepts/<sanitized display name>.md`.
    pub fn concept_note_path(&self, display_name: &str) -> PathBuf {
        self.concepts_path()
            .join(format!("{}.md", indexer::sanitize_filename(display_name)))
    }

    /// `Cortex/Daily Briefings/<date> Frontier.md`.
    pub fn briefing_note_path(&self, date_str: &str) -> PathBuf {
        let safe = indexer::sanitize_filename(date_str);
        self.briefings_path().join(format!("{safe} Frontier.md"))
    }

    /// `Cortex/Canvases/<date> Session Map.canvas`.
    pub fn session_canvas_path(&self, date_str: &str) -> PathBuf {
        let safe = indexer::sanitize_filename(date_str);
        self.canvases_path()
            .join(format!("{safe} Session Map.canvas"))
    }
}

#[cfg(test)]
pub(crate) mod test_fixtures {
    use crate::types::*;

    pub fn node(id: &str, name: &str, node_type: NodeType) -> NodeRecord {
        let now = 1_733_568_840_000i64;
        NodeRecord {
            node_id: id.to_string(),
            canonical_key: format!("{}::{}", node_type.as_str(), id),
            display_name: name.to_string(),
            node_type,
            domain_tag: None,
            sense_disambig: None,
            summary_short: None,
            vault_bridge_md: None,
            lifecycle_state: LifecycleState::Promoted,
            mastery_state: MasteryState::Learning,
            pig_score: 0.5,
            zipf_rarity: 0.5,
            vault_distance: 0.5,
            mastery_stability: 7.0,
            mastery_score: 0.0,
            sighting_count: 1,
            distinct_apps_count: 1,
            total_dwell_sec: 0,
            vault_rel_path: None,
            human_zone_hash: None,
            managed_zone_hash: None,
            last_vault_sync_at: None,
            enrichment_status: EnrichmentStatus::None,
            enriched_at: None,
            first_seen_at: now,
            last_seen_at: now,
            last_reviewed_at: None,
            created_at: now,
            updated_at: now,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults_and_paths() {
        let cfg = ObsidianVaultConfig::default();
        assert_eq!(cfg.concepts_dir, "Concepts");
        assert_eq!(cfg.briefings_dir, "Cortex/Daily Briefings");
        assert_eq!(cfg.canvases_dir, "Cortex/Canvases");
        assert!(cfg.vault_root.as_os_str().is_empty());

        let cfg = ObsidianVaultConfig::new("/vault");
        assert_eq!(
            cfg.concept_note_path("A/B:C")
                .file_name()
                .and_then(|s| s.to_str()),
            Some("ABC.md")
        );
        assert_eq!(
            cfg.briefing_note_path("2026-12-07")
                .file_name()
                .and_then(|s| s.to_str()),
            Some("2026-12-07 Frontier.md")
        );
        assert_eq!(
            cfg.session_canvas_path("2026-12-07")
                .file_name()
                .and_then(|s| s.to_str()),
            Some("2026-12-07 Session Map.canvas")
        );
        assert!(cfg.concepts_path().ends_with("Concepts"));
        assert!(cfg.briefings_path().ends_with("Daily Briefings"));
    }
}
