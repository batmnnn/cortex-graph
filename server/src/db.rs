use anyhow::Result;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::privacy::DEFAULT_BLOCKED_PATTERNS;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Concept {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub summary: String,
    pub rarity_score: f64,
    pub sighting_count: i64,
    pub ai_enriched: bool,
    pub first_seen_at: String,
    pub last_seen_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConceptLink {
    pub source_id: i64,
    pub target_id: i64,
    pub relation: String,
    pub weight: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sighting {
    pub id: i64,
    pub concept_id: i64,
    pub app_name: String,
    pub window_title: String,
    pub snippet: String,
    pub seen_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadingLink {
    pub id: i64,
    pub concept_id: i64,
    pub title: String,
    pub url: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphStats {
    pub total_concepts: usize,
    pub total_links: usize,
    pub total_sightings: i64,
    pub enriched_concepts: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphSnapshot {
    pub stats: GraphStats,
    pub concepts: Vec<Concept>,
    pub links: Vec<ConceptLink>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConceptDetail {
    pub concept: Concept,
    pub neighbors: Vec<Concept>,
    pub sightings: Vec<Sighting>,
    pub reading_links: Vec<ReadingLink>,
    pub markdown: String,
}

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS concepts (
                id             INTEGER PRIMARY KEY AUTOINCREMENT,
                name           TEXT NOT NULL,
                slug           TEXT NOT NULL UNIQUE,
                summary        TEXT NOT NULL DEFAULT '',
                rarity_score   REAL NOT NULL DEFAULT 0.7,
                sighting_count INTEGER NOT NULL DEFAULT 1,
                ai_enriched    INTEGER NOT NULL DEFAULT 0,
                first_seen_at  TEXT NOT NULL,
                last_seen_at   TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS links (
                source_id INTEGER NOT NULL REFERENCES concepts(id) ON DELETE CASCADE,
                target_id INTEGER NOT NULL REFERENCES concepts(id) ON DELETE CASCADE,
                relation  TEXT NOT NULL DEFAULT 'co-occurred',
                weight    INTEGER NOT NULL DEFAULT 1,
                PRIMARY KEY (source_id, target_id)
            );

            CREATE TABLE IF NOT EXISTS sightings (
                id           INTEGER PRIMARY KEY AUTOINCREMENT,
                concept_id   INTEGER NOT NULL REFERENCES concepts(id) ON DELETE CASCADE,
                app_name     TEXT NOT NULL,
                window_title TEXT NOT NULL,
                snippet      TEXT NOT NULL,
                seen_at      TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS reading_links (
                id         INTEGER PRIMARY KEY AUTOINCREMENT,
                concept_id INTEGER NOT NULL REFERENCES concepts(id) ON DELETE CASCADE,
                title      TEXT NOT NULL,
                url        TEXT NOT NULL,
                note       TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS blocked_rules (
                pattern TEXT PRIMARY KEY
            );

            CREATE TABLE IF NOT EXISTS allowed_apps (
                app_name TEXT PRIMARY KEY
            );

            CREATE TABLE IF NOT EXISTS settings (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            "#,
        )?;

        let rule_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM blocked_rules", [], |r| r.get(0))?;
        if rule_count == 0 {
            for pattern in DEFAULT_BLOCKED_PATTERNS {
                self.conn.execute(
                    "INSERT OR IGNORE INTO blocked_rules (pattern) VALUES (?1)",
                    params![pattern],
                )?;
            }
        }
        Ok(())
    }

    pub fn is_empty(&self) -> Result<bool> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM concepts", [], |r| r.get(0))?;
        Ok(count == 0)
    }

    pub fn clear_all(&self) -> Result<()> {
        self.conn.execute_batch(
            "DELETE FROM reading_links; DELETE FROM sightings; DELETE FROM links; DELETE FROM concepts;",
        )?;
        Ok(())
    }

    pub fn upsert_concept(&self, name: &str, slug: &str, rarity_score: f64) -> Result<Concept> {
        let now = Utc::now().to_rfc3339();
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM concepts WHERE slug = ?1",
                params![slug],
                |r| r.get(0),
            )
            .optional()?;

        if let Some(id) = existing {
            self.conn.execute(
                "UPDATE concepts
                 SET sighting_count = sighting_count + 1,
                     rarity_score = MAX(rarity_score, ?1),
                     last_seen_at = ?2
                 WHERE id = ?3",
                params![rarity_score, now, id],
            )?;
            self.get_concept(id)?
                .ok_or_else(|| anyhow::anyhow!("concept vanished after update"))
        } else {
            self.conn.execute(
                "INSERT INTO concepts (name, slug, summary, rarity_score, sighting_count, ai_enriched, first_seen_at, last_seen_at)
                 VALUES (?1, ?2, '', ?3, 1, 0, ?4, ?4)",
                params![name, slug, rarity_score, now],
            )?;
            let id = self.conn.last_insert_rowid();
            self.get_concept(id)?
                .ok_or_else(|| anyhow::anyhow!("concept vanished after insert"))
        }
    }

    pub fn add_sighting(
        &self,
        concept_id: i64,
        app_name: &str,
        window_title: &str,
        snippet: &str,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO sightings (concept_id, app_name, window_title, snippet, seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![concept_id, app_name, window_title, snippet, now],
        )?;
        Ok(())
    }

    pub fn add_or_bump_link(&self, a: i64, b: i64, relation: &str) -> Result<()> {
        if a == b {
            return Ok(());
        }
        let (source_id, target_id) = if a < b { (a, b) } else { (b, a) };
        self.conn.execute(
            "INSERT INTO links (source_id, target_id, relation, weight)
             VALUES (?1, ?2, ?3, 1)
             ON CONFLICT(source_id, target_id) DO UPDATE SET
               weight = weight + 1,
               relation = excluded.relation",
            params![source_id, target_id, relation],
        )?;
        Ok(())
    }

    pub fn upsert_link(&self, a: i64, b: i64, relation: &str) -> Result<()> {
        if a == b {
            return Ok(());
        }
        let (source_id, target_id) = if a < b { (a, b) } else { (b, a) };
        let rel = if relation.trim().is_empty() {
            "related"
        } else {
            relation.trim()
        };
        self.conn.execute(
            "INSERT INTO links (source_id, target_id, relation, weight)
             VALUES (?1, ?2, ?3, 1)
             ON CONFLICT(source_id, target_id) DO UPDATE SET
               relation = excluded.relation",
            params![source_id, target_id, rel],
        )?;
        Ok(())
    }

    pub fn delete_link(&self, a: i64, b: i64) -> Result<bool> {
        let (source_id, target_id) = if a < b { (a, b) } else { (b, a) };
        let changed = self.conn.execute(
            "DELETE FROM links WHERE source_id = ?1 AND target_id = ?2",
            params![source_id, target_id],
        )?;
        Ok(changed > 0)
    }

    pub fn save_enrichment(
        &self,
        concept_id: i64,
        summary: &str,
        links: &[(String, String, String)],
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE concepts SET summary = ?1, ai_enriched = 1 WHERE id = ?2",
            params![summary, concept_id],
        )?;
        self.conn.execute(
            "DELETE FROM reading_links WHERE concept_id = ?1",
            params![concept_id],
        )?;
        for (title, url, note) in links {
            self.conn.execute(
                "INSERT INTO reading_links (concept_id, title, url, note) VALUES (?1, ?2, ?3, ?4)",
                params![concept_id, title, url, note],
            )?;
        }
        Ok(())
    }

    pub fn set_initial_summary_if_empty(&self, concept_id: i64, summary: &str) -> Result<()> {
        let trimmed = summary.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        self.conn.execute(
            "UPDATE concepts SET summary = ?1 WHERE id = ?2 AND TRIM(summary) = ''",
            params![trimmed, concept_id],
        )?;
        Ok(())
    }

    pub fn add_reading_link_if_missing(
        &self,
        concept_id: i64,
        title: &str,
        url: &str,
        note: &str,
    ) -> Result<()> {
        let clean_url = url.trim();
        if clean_url.is_empty() {
            return Ok(());
        }
        let exists: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM reading_links WHERE concept_id = ?1 AND url = ?2",
            params![concept_id, clean_url],
            |r| r.get(0),
        )?;
        if exists == 0 {
            self.conn.execute(
                "INSERT INTO reading_links (concept_id, title, url, note) VALUES (?1, ?2, ?3, ?4)",
                params![concept_id, title.trim(), clean_url, note.trim()],
            )?;
        }
        Ok(())
    }

    pub fn find_concept_ids_by_window_title(
        &self,
        window_title: &str,
        limit: usize,
    ) -> Result<Vec<i64>> {
        let clean = window_title.trim();
        if clean.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT concept_id FROM sightings
             WHERE window_title = ?1
             ORDER BY id DESC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![clean, limit as i64], |r| r.get(0))?
            .collect::<std::result::Result<Vec<i64>, _>>()?;
        Ok(rows)
    }

    pub fn get_concept(&self, id: i64) -> Result<Option<Concept>> {
        self.conn
            .query_row(
                "SELECT id, name, slug, summary, rarity_score, sighting_count, ai_enriched, first_seen_at, last_seen_at
                 FROM concepts WHERE id = ?1",
                params![id],
                |r| {
                    Ok(Concept {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        slug: r.get(2)?,
                        summary: r.get(3)?,
                        rarity_score: r.get(4)?,
                        sighting_count: r.get(5)?,
                        ai_enriched: r.get::<_, i64>(6)? != 0,
                        first_seen_at: r.get(7)?,
                        last_seen_at: r.get(8)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn delete_concept(&self, id: i64) -> Result<Option<Concept>> {
        let found = self.get_concept(id)?;
        if found.is_some() {
            self.conn
                .execute("DELETE FROM concepts WHERE id = ?1", params![id])?;
        }
        Ok(found)
    }

    pub fn list_concepts(&self) -> Result<Vec<Concept>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, slug, summary, rarity_score, sighting_count, ai_enriched, first_seen_at, last_seen_at
             FROM concepts
             ORDER BY sighting_count DESC, rarity_score DESC, name ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Concept {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    slug: r.get(2)?,
                    summary: r.get(3)?,
                    rarity_score: r.get(4)?,
                    sighting_count: r.get(5)?,
                    ai_enriched: r.get::<_, i64>(6)? != 0,
                    first_seen_at: r.get(7)?,
                    last_seen_at: r.get(8)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_links(&self) -> Result<Vec<ConceptLink>> {
        let mut stmt = self
            .conn
            .prepare("SELECT source_id, target_id, relation, weight FROM links ORDER BY weight DESC")?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ConceptLink {
                    source_id: r.get(0)?,
                    target_id: r.get(1)?,
                    relation: r.get(2)?,
                    weight: r.get(3)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_neighbors(&self, concept_id: i64) -> Result<Vec<Concept>> {
        let mut stmt = self.conn.prepare(
            "SELECT c.id, c.name, c.slug, c.summary, c.rarity_score, c.sighting_count, c.ai_enriched, c.first_seen_at, c.last_seen_at
             FROM concepts c
             INNER JOIN links l ON (l.source_id = ?1 AND l.target_id = c.id) OR (l.target_id = ?1 AND l.source_id = c.id)
             ORDER BY l.weight DESC, c.name ASC",
        )?;
        let rows = stmt
            .query_map(params![concept_id], |r| {
                Ok(Concept {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    slug: r.get(2)?,
                    summary: r.get(3)?,
                    rarity_score: r.get(4)?,
                    sighting_count: r.get(5)?,
                    ai_enriched: r.get::<_, i64>(6)? != 0,
                    first_seen_at: r.get(7)?,
                    last_seen_at: r.get(8)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_sightings(&self, concept_id: i64) -> Result<Vec<Sighting>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, concept_id, app_name, window_title, snippet, seen_at
             FROM sightings WHERE concept_id = ?1 ORDER BY id DESC LIMIT 20",
        )?;
        let rows = stmt
            .query_map(params![concept_id], |r| {
                Ok(Sighting {
                    id: r.get(0)?,
                    concept_id: r.get(1)?,
                    app_name: r.get(2)?,
                    window_title: r.get(3)?,
                    snippet: r.get(4)?,
                    seen_at: r.get(5)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn recent_sightings(&self, limit: usize) -> Result<Vec<Sighting>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, concept_id, app_name, window_title, snippet, seen_at
             FROM sightings ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok(Sighting {
                    id: r.get(0)?,
                    concept_id: r.get(1)?,
                    app_name: r.get(2)?,
                    window_title: r.get(3)?,
                    snippet: r.get(4)?,
                    seen_at: r.get(5)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_reading_links(&self, concept_id: i64) -> Result<Vec<ReadingLink>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, concept_id, title, url, note
             FROM reading_links WHERE concept_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map(params![concept_id], |r| {
                Ok(ReadingLink {
                    id: r.get(0)?,
                    concept_id: r.get(1)?,
                    title: r.get(2)?,
                    url: r.get(3)?,
                    note: r.get(4)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn snapshot(&self) -> Result<GraphSnapshot> {
        let concepts = self.list_concepts()?;
        let links = self.list_links()?;
        let total_sightings: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM sightings", [], |r| r.get(0))?;
        let enriched_concepts = concepts.iter().filter(|c| c.ai_enriched).count();
        Ok(GraphSnapshot {
            stats: GraphStats {
                total_concepts: concepts.len(),
                total_links: links.len(),
                total_sightings,
                enriched_concepts,
            },
            concepts,
            links,
        })
    }

    pub fn list_blocked_rules(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT pattern FROM blocked_rules ORDER BY pattern ASC")?;
        let rows = stmt
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<Vec<String>, _>>()?;
        Ok(rows)
    }

    pub fn add_blocked_rule(&self, pattern: &str) -> Result<()> {
        let cleaned = pattern.trim().to_lowercase();
        if !cleaned.is_empty() {
            self.conn.execute(
                "INSERT OR IGNORE INTO blocked_rules (pattern) VALUES (?1)",
                params![cleaned],
            )?;
        }
        Ok(())
    }

    pub fn remove_blocked_rule(&self, pattern: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM blocked_rules WHERE pattern = ?1",
            params![pattern.trim().to_lowercase()],
        )?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_capture_mode(&self) -> Result<String> {
        Ok(self
            .get_setting("capture_mode")?
            .unwrap_or_else(|| "all".to_string()))
    }

    pub fn set_capture_mode(&self, mode: &str) -> Result<()> {
        let normalized = if mode == "allowlist" { "allowlist" } else { "all" };
        self.set_setting("capture_mode", normalized)
    }

    pub fn list_allowed_apps(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT app_name FROM allowed_apps ORDER BY LOWER(app_name) ASC")?;
        let rows = stmt
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<Vec<String>, _>>()?;
        Ok(rows)
    }

    pub fn set_allowed_apps(&self, apps: &[String]) -> Result<()> {
        self.conn.execute("DELETE FROM allowed_apps", [])?;
        let mut seen = std::collections::HashSet::new();
        for app in apps {
            let trimmed = app.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_lowercase();
            if seen.insert(key) {
                self.conn.execute(
                    "INSERT OR IGNORE INTO allowed_apps (app_name) VALUES (?1)",
                    params![trimmed],
                )?;
            }
        }
        self.set_setting("allowed_apps_initialized", "1")?;
        Ok(())
    }

    /// Initializes the app allowlist once on macOS using sensible study/coding apps found on disk.
    pub fn ensure_default_allowed_apps(&self, defaults: &[String]) -> Result<()> {
        if self.get_setting("allowed_apps_initialized")?.is_some() {
            return Ok(());
        }
        if defaults.is_empty() {
            return Ok(());
        }
        self.set_allowed_apps(defaults)?;
        if self.get_setting("capture_mode")?.is_none() {
            self.set_capture_mode("allowlist")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_concepts_links_and_sightings() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("test.sqlite")).unwrap();
        let a = db.upsert_concept("PagedAttention", "pagedattention", 0.91).unwrap();
        let b = db.upsert_concept("KV Cache", "kv-cache", 0.85).unwrap();
        db.add_or_bump_link(a.id, b.id, "co-occurred").unwrap();
        db.add_sighting(a.id, "Safari", "vLLM Paper", "PagedAttention manages KV cache blocks.").unwrap();

        let snap = db.snapshot().unwrap();
        assert_eq!(snap.stats.total_concepts, 2);
        assert_eq!(snap.stats.total_links, 1);
        assert_eq!(snap.stats.total_sightings, 1);
        assert_eq!(db.get_neighbors(a.id).unwrap().len(), 1);

        db.upsert_link(a.id, b.id, "optimizes").unwrap();
        assert_eq!(db.list_links().unwrap()[0].relation, "optimizes");
        assert!(db.delete_link(b.id, a.id).unwrap());
        assert_eq!(db.list_links().unwrap().len(), 0);
    }
}
