use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::db::{Concept, Database, ReadingLink, Sighting};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultNote {
    pub concept_id: i64,
    pub concept_name: String,
    pub file_name: String,
    pub rel_path: String,
    pub markdown: String,
}

fn safe_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            _ => c,
        })
        .collect();
    format!("{}.md", cleaned.trim())
}

pub fn render_note(
    concept: &Concept,
    neighbors: &[Concept],
    reading_links: &[ReadingLink],
    sightings: &[Sighting],
) -> String {
    let mut md = String::new();
    md.push_str("---\n");
    md.push_str(&format!("title: \"{}\"\n", concept.name.replace('"', "'")));
    md.push_str(&format!("rarity_score: {:.2}\n", concept.rarity_score));
    md.push_str(&format!("sightings: {}\n", concept.sighting_count));
    md.push_str(&format!("ai_enriched: {}\n", concept.ai_enriched));
    md.push_str("tags: [cortex, concept]\n");
    md.push_str("---\n\n");

    md.push_str(&format!("# {}\n\n", concept.name));

    if concept.summary.trim().is_empty() {
        md.push_str("_Captured from your desktop. Click **Enrich with AI** to attach a plain-English summary and reading links._\n\n");
    } else {
        md.push_str(&format!("{}\n\n", concept.summary.trim()));
    }

    md.push_str("## Connected Concepts\n");
    if neighbors.is_empty() {
        md.push_str("- _No linked concepts yet._\n\n");
    } else {
        for n in neighbors {
            md.push_str(&format!("- [[{}]]\n", n.name));
        }
        md.push('\n');
    }

    md.push_str("## Reading Materials\n");
    if reading_links.is_empty() {
        md.push_str("- _No reading materials attached yet._\n\n");
    } else {
        for link in reading_links {
            md.push_str(&format!("- [{}]({}) — {}\n", link.title, link.url, link.note));
        }
        md.push('\n');
    }

    md.push_str("## Recent Window Sightings\n");
    if sightings.is_empty() {
        md.push_str("- _No sightings logged._\n");
    } else {
        for s in sightings.iter().take(5) {
            md.push_str(&format!(
                "- **{}** — _{}_: \"{}\"\n",
                s.app_name,
                s.window_title,
                s.snippet.replace('\n', " ")
            ));
        }
    }

    md
}

pub fn note_path(vault_dir: &Path, concept: &Concept) -> PathBuf {
    vault_dir.join("Concepts").join(safe_filename(&concept.name))
}

pub fn write_concept_note(db: &Database, vault_dir: &Path, concept_id: i64) -> Result<String> {
    let concept = db
        .get_concept(concept_id)?
        .ok_or_else(|| anyhow::anyhow!("concept {} not found", concept_id))?;
    let neighbors = db.get_neighbors(concept_id)?;
    let reading_links = db.get_reading_links(concept_id)?;
    let sightings = db.get_sightings(concept_id)?;

    let markdown = render_note(&concept, &neighbors, &reading_links, &sightings);
    let path = note_path(vault_dir, &concept);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, &markdown)?;
    Ok(markdown)
}

pub fn delete_concept_note(vault_dir: &Path, concept: &Concept) -> Result<()> {
    let path = note_path(vault_dir, concept);
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

pub fn sync_all_notes(db: &Database, vault_dir: &Path) -> Result<Vec<VaultNote>> {
    let concepts = db.list_concepts()?;
    let mut notes = Vec::with_capacity(concepts.len());
    for concept in concepts {
        let markdown = write_concept_note(db, vault_dir, concept.id)?;
        let file_name = safe_filename(&concept.name);
        notes.push(VaultNote {
            concept_id: concept.id,
            concept_name: concept.name,
            rel_path: format!("Concepts/{}", file_name),
            file_name,
            markdown,
        });
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_obsidian_markdown_with_wikilinks() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("kg.sqlite")).unwrap();
        let a = db.upsert_concept("Vector Clock", "vector-clock", 0.88).unwrap();
        let b = db.upsert_concept("Raft Consensus", "raft-consensus", 0.90).unwrap();
        db.add_or_bump_link(a.id, b.id, "co-occurred").unwrap();

        let vault = dir.path().join("vault");
        let md = write_concept_note(&db, &vault, a.id).unwrap();
        assert!(md.contains("[[Raft Consensus]]"));
        assert!(vault.join("Concepts/Vector Clock.md").exists());
    }
}
