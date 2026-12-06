//! Cold-start Obsidian vault scanner and incremental sync.
//!
//! The scanner walks every Markdown note except Obsidian internals (`.obsidian/`,
//! `.trash/`, `.git/`) and generated daily briefings (`Cortex/Daily Briefings/`).
//! Symlinks are not followed. A later scan diffs against the previous one by
//! vault-relative path and BLAKE3 content hash.
//!
//! Zone 2 writes are deferred while a note's mtime is inside the last 5 seconds
//! (PRD §6.3) so an active Obsidian editor does not jump.

use crate::error::{CortexError, CortexResult};
use crate::types::{BridgeOpportunity, KnowledgeDebtItem, NodeRecord};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Defer a Zone 2 rewrite when the note was modified less than this long ago.
pub const ZONE2_DEFER_WINDOW_MS: i64 = 5_000;

/// One Markdown file discovered during a vault scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedVaultFile {
    pub abs_path: PathBuf,
    /// Vault-relative path using `/` separators.
    pub rel_path: String,
    /// BLAKE3 of the raw file bytes.
    pub content_hash: String,
    pub modified_ms: i64,
    pub size_bytes: u64,
    pub parsed: super::markdown::ParsedNote,
}

/// What changed between two vault scans. Match key is `rel_path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultScanDelta {
    pub added: Vec<ScannedVaultFile>,
    pub modified: Vec<ScannedVaultFile>,
    pub removed_rel_paths: Vec<String>,
    pub unchanged: usize,
}

/// Recursively scan `vault_root` for `.md` notes.
///
/// Skipped directories, at any depth:
/// - `.obsidian/`
/// - `.trash/`
/// - `.git/`
/// - `Cortex/Daily Briefings/`
///
/// Non-UTF-8 files are skipped. IO failures and a missing vault root are errors.
/// Results are sorted by relative path.
pub fn scan_obsidian_vault(vault_root: &Path) -> CortexResult<Vec<ScannedVaultFile>> {
    if !vault_root.is_dir() {
        return Err(CortexError::InvalidInput(format!(
            "vault root is not a directory: {}",
            vault_root.display()
        )));
    }

    let mut found = Vec::new();
    let mut stack = vec![vault_root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let rel_dir = if dir.as_path() == vault_root {
            String::new()
        } else {
            match rel_forward(vault_root, &dir) {
                Some(rel) => rel,
                None => continue,
            }
        };
        if should_skip_dir(&rel_dir) {
            continue;
        }

        let entries = std::fs::read_dir(&dir)?;
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            let meta = std::fs::symlink_metadata(&path)?;
            let file_type = meta.file_type();
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                stack.push(path);
                continue;
            }
            if file_type.is_file() && is_markdown(&path) {
                if let Some(scanned) = read_markdown(vault_root, &path, &meta)? {
                    found.push(scanned);
                }
            }
        }
    }

    found.sort_by(|left, right| left.rel_path.cmp(&right.rel_path));
    Ok(found)
}

/// Diff two scans. `modified` means the same relative path has a new content hash.
pub fn diff_vault_scans(
    previous: &[ScannedVaultFile],
    current: &[ScannedVaultFile],
) -> VaultScanDelta {
    let prev_map: HashMap<&str, &ScannedVaultFile> = previous
        .iter()
        .map(|file| (file.rel_path.as_str(), file))
        .collect();
    let mut current_paths = HashSet::new();
    let mut added = Vec::new();
    let mut modified = Vec::new();
    let mut unchanged = 0usize;

    for file in current {
        current_paths.insert(file.rel_path.as_str());
        match prev_map.get(file.rel_path.as_str()) {
            None => added.push(file.clone()),
            Some(prev) if prev.content_hash != file.content_hash => modified.push(file.clone()),
            Some(_) => unchanged += 1,
        }
    }

    let mut removed_rel_paths: Vec<String> = previous
        .iter()
        .filter(|file| !current_paths.contains(file.rel_path.as_str()))
        .map(|file| file.rel_path.clone())
        .collect();

    added.sort_by(|left, right| left.rel_path.cmp(&right.rel_path));
    modified.sort_by(|left, right| left.rel_path.cmp(&right.rel_path));
    removed_rel_paths.sort();

    VaultScanDelta {
        added,
        modified,
        removed_rel_paths,
        unchanged,
    }
}

/// True when Zone 2 must wait because the human edited the file within 5 seconds.
pub fn zone2_write_should_defer(modified_ms: i64, now_ms: i64) -> bool {
    now_ms.saturating_sub(modified_ms) < ZONE2_DEFER_WINDOW_MS
}

/// Strip macOS / Obsidian forbidden filename characters: `/ \ : * ? " < > |`.
///
/// ASCII control characters are removed as well. A name that becomes empty,
/// `.`, or `..` is replaced with `untitled`. The result is capped at 180
/// characters so it stays a legal file name.
pub fn sanitize_filename(display_name: &str) -> String {
    const FORBIDDEN: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
    let mut out = String::with_capacity(display_name.len());
    for ch in display_name.chars() {
        if ch.is_control() || FORBIDDEN.contains(&ch) {
            continue;
        }
        out.push(ch);
    }
    let trimmed = out.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return "untitled".to_string();
    }
    let mut result = String::new();
    for (index, ch) in trimmed.chars().enumerate() {
        if index >= 180 {
            break;
        }
        result.push(ch);
    }
    if result.is_empty() || result == "." || result == ".." {
        "untitled".to_string()
    } else {
        result
    }
}

/// Render a morning briefing note. The whole document is generated; it is not
/// a two-zone concept note.
pub fn render_daily_briefing(
    date_str: &str,
    frontier: &[NodeRecord],
    debt: &[KnowledgeDebtItem],
    bridges: &[BridgeOpportunity],
    canvas_rel_path: Option<&str>,
) -> String {
    let date = one_line(date_str);
    let date_label = if date.is_empty() {
        "today".to_string()
    } else {
        date.clone()
    };

    let mut frontier_refs: Vec<&NodeRecord> = frontier.iter().collect();
    frontier_refs.sort_by(|left, right| {
        right
            .pig_score
            .total_cmp(&left.pig_score)
            .then(left.display_name.cmp(&right.display_name))
    });

    let mut debt_refs: Vec<&KnowledgeDebtItem> = debt.iter().collect();
    debt_refs.sort_by(|left, right| {
        right
            .debt_score
            .total_cmp(&left.debt_score)
            .then(left.node.display_name.cmp(&right.node.display_name))
    });

    let mut bridge_refs: Vec<&BridgeOpportunity> = bridges.iter().collect();
    bridge_refs.sort_by(|left, right| {
        right
            .betweenness_score
            .total_cmp(&left.betweenness_score)
            .then(left.node.display_name.cmp(&right.node.display_name))
    });

    let mut out = String::new();
    out.push_str("---\n");
    out.push_str("cortex_kind: daily_briefing\n");
    out.push_str(&format!("cortex_date: {}\n", yaml_quote(&date_label)));
    out.push_str("tags:\n  - cortex/briefing\n");
    out.push_str("---\n\n");
    out.push_str(&format!("# Cortex Daily Briefing — {date_label}\n\n"));
    out.push_str(
        "Local morning digest of frontier concepts, knowledge debt, and bridge opportunities.\n\n",
    );

    out.push_str("## Frontier\n\n");
    if frontier_refs.is_empty() {
        out.push_str("_No frontier concepts on this date._\n\n");
    } else {
        for node in frontier_refs {
            out.push_str(&format!(
                "- **{}** · `{}` · pig `{}` · mastery `{}`\n",
                wiki_name(&node.display_name),
                node.node_type.as_str(),
                format_score(node.pig_score),
                node.mastery_state.as_str()
            ));
            if let Some(summary) = node
                .summary_short
                .as_deref()
                .map(one_line)
                .filter(|s| !s.is_empty())
            {
                out.push_str(&format!("  - {summary}\n"));
            }
        }
        out.push('\n');
    }

    out.push_str("## Knowledge Debt\n\n");
    if debt_refs.is_empty() {
        out.push_str("_No knowledge debt flagged._\n\n");
    } else {
        for item in debt_refs {
            out.push_str(&format!(
                "- **{}** · debt `{}` — {}\n",
                wiki_name(&item.node.display_name),
                format_score(item.debt_score),
                one_line_or(&item.reason, "Recurring unmastered concept.")
            ));
        }
        out.push('\n');
    }

    out.push_str("## Bridge Opportunities\n\n");
    if bridge_refs.is_empty() {
        out.push_str("_No structural bridges flagged._\n\n");
    } else {
        for item in bridge_refs {
            out.push_str(&format!(
                "- **{}** · betweenness `{}`\n",
                wiki_name(&item.node.display_name),
                format_score(item.betweenness_score)
            ));
            let rationale = one_line(&item.bridge_rationale);
            if !rationale.is_empty() {
                out.push_str(&format!("  - {rationale}\n"));
            }
            if !item.connected_clusters.is_empty() {
                let clusters = item
                    .connected_clusters
                    .iter()
                    .map(|cluster| one_line(cluster))
                    .filter(|cluster| !cluster.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                if !clusters.is_empty() {
                    out.push_str(&format!("  - Connects: {clusters}\n"));
                }
            }
        }
        out.push('\n');
    }

    out.push_str("## Session Canvas\n\n");
    match canvas_rel_path
        .map(str::trim)
        .filter(|path| !path.is_empty())
    {
        Some(path) => {
            let target = path.replace(['[', ']', '|'], " ");
            out.push_str(&format!("- [[{target}|Open session canvas]]\n"));
        }
        None => out.push_str("_No session canvas for this briefing._\n"),
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn read_markdown(
    root: &Path,
    path: &Path,
    meta: &std::fs::Metadata,
) -> CortexResult<Option<ScannedVaultFile>> {
    let Some(rel_path) = rel_forward(root, path) else {
        return Ok(None);
    };
    let bytes = std::fs::read(path)?;
    let Ok(content) = std::str::from_utf8(&bytes) else {
        return Ok(None);
    };
    Ok(Some(ScannedVaultFile {
        abs_path: path.to_path_buf(),
        rel_path,
        content_hash: blake3::hash(&bytes).to_hex().to_string(),
        modified_ms: mtime_ms(meta),
        size_bytes: meta.len(),
        parsed: super::markdown::parse_obsidian_markdown(content),
    }))
}

fn should_skip_dir(rel_dir: &str) -> bool {
    if rel_dir.is_empty() {
        return false;
    }
    let parts: Vec<&str> = rel_dir.split('/').filter(|part| !part.is_empty()).collect();
    if parts
        .iter()
        .any(|part| matches!(*part, ".obsidian" | ".trash" | ".git"))
    {
        return true;
    }
    parts
        .windows(2)
        .any(|pair| pair[0] == "Cortex" && pair[1] == "Daily Briefings")
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("md"))
        .unwrap_or(false)
}

fn rel_forward(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for component in rel.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

fn mtime_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
        .unwrap_or(0)
}

fn wiki_name(name: &str) -> String {
    let cleaned = one_line(name)
        .replace(['[', ']', '|', '#'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if cleaned.is_empty() {
        "[[Untitled]]".to_string()
    } else {
        format!("[[{cleaned}]]")
    }
}

fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn one_line_or(text: &str, fallback: &str) -> String {
    let cleaned = one_line(text);
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

fn format_score(value: f64) -> String {
    if !value.is_finite() {
        return "0.00".to_string();
    }
    format!("{value:.2}")
}

fn yaml_quote(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{LifecycleState, MasteryState, NodeType};
    use std::os::unix::fs::symlink;

    fn node(id: &str, name: &str) -> NodeRecord {
        let mut node = super::super::test_fixtures::node(id, name, NodeType::Concept);
        node.lifecycle_state = LifecycleState::Frontier;
        node.mastery_state = MasteryState::Encountered;
        node
    }

    #[test]
    fn sanitize_strips_forbidden_characters() {
        assert_eq!(sanitize_filename("Foo/Bar:Baz"), "FooBarBaz");
        assert_eq!(sanitize_filename("a*b?c\"d<e>f|g\\h"), "abcdefgh");
        assert_eq!(sanitize_filename("  hello  "), "hello");
        assert_eq!(sanitize_filename("概念/测试"), "概念测试");
        assert_eq!(sanitize_filename("note 😊"), "note 😊");
        assert_eq!(sanitize_filename("///"), "untitled");
        assert_eq!(sanitize_filename("   "), "untitled");
        assert_eq!(sanitize_filename(".."), "untitled");
        assert_eq!(sanitize_filename("."), "untitled");
        assert_eq!(sanitize_filename("con:cept"), "concept");
        assert_eq!(sanitize_filename("line\nbreak"), "linebreak");
        let long = sanitize_filename(&"a".repeat(400));
        assert_eq!(long.chars().count(), 180);
    }

    #[test]
    fn scan_skips_internals_and_parses_notes() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path();
        std::fs::create_dir_all(vault.join(".obsidian")).unwrap();
        std::fs::write(vault.join(".obsidian/hidden.md"), "skip [[Secret]]").unwrap();
        std::fs::create_dir_all(vault.join(".trash")).unwrap();
        std::fs::write(vault.join(".trash/old.md"), "skip").unwrap();
        std::fs::create_dir_all(vault.join(".git")).unwrap();
        std::fs::write(vault.join(".git/README.md"), "skip").unwrap();
        std::fs::create_dir_all(vault.join("sub/.git")).unwrap();
        std::fs::write(vault.join("sub/.git/foo.md"), "skip").unwrap();
        std::fs::create_dir_all(vault.join("Cortex/Daily Briefings/nested")).unwrap();
        std::fs::write(
            vault.join("Cortex/Daily Briefings/2026.md"),
            "skip [[Brief]]",
        )
        .unwrap();
        std::fs::write(vault.join("Cortex/Daily Briefings/nested/more.md"), "skip").unwrap();
        std::fs::create_dir_all(vault.join("Cortex/Canvases")).unwrap();
        std::fs::write(vault.join("Cortex/Canvases/readme.md"), "# canvas note\n").unwrap();
        std::fs::create_dir_all(vault.join("Concepts")).unwrap();
        std::fs::write(
            vault.join("Concepts/A.md"),
            "---\ncortex_id: \"N1\"\naliases:\n  - Ay\n---\n# A\n[[B]]\n",
        )
        .unwrap();
        std::fs::write(vault.join("Concepts/UPPER.MD"), "# upper\n").unwrap();
        std::fs::create_dir_all(vault.join("Notes/nested")).unwrap();
        std::fs::write(vault.join("Notes/nested/C.md"), "plain [[A]]\n").unwrap();
        std::fs::write(vault.join("ignore.txt"), "nope").unwrap();
        symlink(vault.join("Concepts/A.md"), vault.join("linked.md")).unwrap();
        let outside_dir = tempfile::tempdir().unwrap();
        let outside = outside_dir.path().join("outside");
        std::fs::create_dir_all(outside.join("secret")).unwrap();
        std::fs::write(outside.join("secret/hidden.md"), "[[Nope]]").unwrap();
        symlink(&outside, vault.join("escape")).unwrap();

        let err = scan_obsidian_vault(vault.join("missing").as_path()).unwrap_err();
        assert!(matches!(err, CortexError::InvalidInput(_)));

        let scanned = scan_obsidian_vault(vault).unwrap();
        let rels: Vec<&str> = scanned.iter().map(|file| file.rel_path.as_str()).collect();
        assert_eq!(
            rels,
            vec![
                "Concepts/A.md",
                "Concepts/UPPER.MD",
                "Cortex/Canvases/readme.md",
                "Notes/nested/C.md",
            ]
        );

        let concept = scanned
            .iter()
            .find(|file| file.rel_path == "Concepts/A.md")
            .unwrap();
        assert_eq!(concept.parsed.cortex_id.as_deref(), Some("N1"));
        assert_eq!(concept.parsed.aliases, vec!["Ay".to_string()]);
        assert!(concept.parsed.wikilinks.iter().any(|link| link == "B"));
        assert_eq!(concept.content_hash.len(), 64);
        assert!(concept.size_bytes > 0);

        let plain = scanned
            .iter()
            .find(|file| file.rel_path == "Notes/nested/C.md")
            .unwrap();
        assert!(plain.parsed.cortex_id.is_none());
        assert!(plain.parsed.wikilinks.iter().any(|link| link == "A"));

        std::fs::write(
            vault.join("Concepts/A.md"),
            "---\ncortex_id: \"N1\"\n---\n# A changed\n",
        )
        .unwrap();
        std::fs::write(vault.join("Notes/new.md"), "brand new\n").unwrap();
        std::fs::remove_file(vault.join("Notes/nested/C.md")).unwrap();
        let second = scan_obsidian_vault(vault).unwrap();
        let delta = diff_vault_scans(&scanned, &second);
        assert_eq!(delta.added.len(), 1);
        assert_eq!(delta.added[0].rel_path, "Notes/new.md");
        assert_eq!(delta.modified.len(), 1);
        assert_eq!(delta.modified[0].rel_path, "Concepts/A.md");
        assert_eq!(
            delta.removed_rel_paths,
            vec!["Notes/nested/C.md".to_string()]
        );
        assert_eq!(delta.unchanged, 2);
    }

    #[test]
    fn defer_window_is_five_seconds() {
        assert!(zone2_write_should_defer(1_000, 1_000));
        assert!(zone2_write_should_defer(1_000, 5_999));
        assert!(!zone2_write_should_defer(1_000, 6_000));
        assert!(!zone2_write_should_defer(1_000, 20_000));
        assert!(zone2_write_should_defer(50_000, 1_000));
        assert_eq!(ZONE2_DEFER_WINDOW_MS, 5_000);
    }

    #[test]
    fn daily_briefing_orders_and_links() {
        let mut low = node("l", "Low Concept");
        low.pig_score = 0.2;
        low.summary_short = Some("quiet".into());
        let mut high = node("h", "High Concept");
        high.pig_score = 0.9;
        high.node_type = NodeType::Algorithm;
        high.summary_short = Some("loud signal".into());

        let debt = KnowledgeDebtItem {
            node: low.clone(),
            debt_score: 1.5,
            reason: "seen everywhere".into(),
        };
        let bridge = BridgeOpportunity {
            node: high.clone(),
            betweenness_score: 0.42,
            connected_clusters: vec!["ml".into(), "systems".into()],
            bridge_rationale: "joins sampling and kernels".into(),
        };

        let md = render_daily_briefing(
            "2026-12-07",
            &[low.clone(), high.clone()],
            &[debt],
            &[bridge],
            Some("Cortex/Canvases/2026-12-07 Session Map.canvas"),
        );
        assert!(md.contains("# Cortex Daily Briefing — 2026-12-07"));
        assert!(md.contains("## Frontier"));
        assert!(md.contains("## Knowledge Debt"));
        assert!(md.contains("## Bridge Opportunities"));
        assert!(md.contains("## Session Canvas"));
        assert!(md.contains("[[High Concept]]"));
        assert!(md.contains("[[Low Concept]]"));
        assert!(md.find("[[High Concept]]").unwrap() < md.find("[[Low Concept]]").unwrap());
        assert!(md.contains("loud signal"));
        assert!(md.contains("seen everywhere"));
        assert!(md.contains("joins sampling and kernels"));
        assert!(md.contains("Connects: ml · systems"));
        assert!(
            md.contains("[[Cortex/Canvases/2026-12-07 Session Map.canvas|Open session canvas]]")
        );
        assert!(md.contains("cortex_kind: daily_briefing"));

        let empty = render_daily_briefing("", &[], &[], &[], None);
        assert!(empty.contains("_No frontier concepts on this date._"));
        assert!(empty.contains("_No knowledge debt flagged._"));
        assert!(empty.contains("_No structural bridges flagged._"));
        assert!(empty.contains("_No session canvas for this briefing._"));
        assert!(empty.contains("# Cortex Daily Briefing — today"));
    }
}
