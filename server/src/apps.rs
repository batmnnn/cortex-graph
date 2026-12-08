use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
};

/// Sensible study/reading/coding apps pre-selected on first launch when present on the Mac.
const DEFAULT_SUGGESTED_APPS: &[&str] = &[
    "safari",
    "brave browser",
    "google chrome",
    "arc",
    "firefox",
    "comet",
    "zen",
    "zen browser",
    "orion",
    "microsoft edge",
    "cursor",
    "visual studio code",
    "zed",
    "xcode",
    "preview",
    "books",
    "terminal",
    "iterm",
    "ghostty",
    "warp",
    "notion",
    "notes",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledApp {
    pub name: String,
    pub path: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureAppsState {
    pub capture_mode: String,
    pub installed_apps: Vec<InstalledApp>,
    pub allowed_apps: Vec<String>,
}

fn collect_apps_in_dir(dir: &Path, recurse_once: bool, out: &mut BTreeMap<String, (String, String)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if file_name.ends_with(".app") {
            let name = file_name.trim_end_matches(".app").trim();
            if name.is_empty() || name.eq_ignore_ascii_case("cortex") {
                continue;
            }
            let key = name.to_lowercase();
            out.entry(key)
                .or_insert_with(|| (name.to_string(), path.display().to_string()));
        } else if recurse_once && path.is_dir() && !file_name.starts_with('.') {
            collect_apps_in_dir(&path, false, out);
        }
    }
}

/// Scans standard macOS application directories so any Mac shows its own installed apps.
pub fn scan_installed_apps() -> Vec<(String, String)> {
    let mut found: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut roots: Vec<(PathBuf, bool)> = vec![
        (PathBuf::from("/Applications"), true),
        (PathBuf::from("/System/Applications"), false),
        (PathBuf::from("/System/Applications/Utilities"), false),
    ];
    if let Ok(home) = env::var("HOME") {
        roots.push((PathBuf::from(home).join("Applications"), true));
    }

    for (root, recurse_once) in roots {
        collect_apps_in_dir(&root, recurse_once, &mut found);
    }

    let mut list: Vec<(String, String)> = found.into_values().collect();
    list.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    list
}

/// Returns the subset of installed apps that are good default sources for technical reading/coding.
pub fn default_suggested_apps(installed: &[(String, String)]) -> Vec<String> {
    let suggested: HashSet<&str> = DEFAULT_SUGGESTED_APPS.iter().copied().collect();
    installed
        .iter()
        .filter(|(name, _)| suggested.contains(name.to_lowercase().as_str()))
        .map(|(name, _)| name.clone())
        .collect()
}

fn canonical_aliases(name: &str) -> Vec<String> {
    let low = name.trim().to_lowercase();
    let mut out = vec![low.clone()];
    match low.as_str() {
        "visual studio code" | "vs code" | "code" => {
            out.push("visual studio code".into());
            out.push("vs code".into());
            out.push("code".into());
        }
        "iterm" | "iterm2" => {
            out.push("iterm".into());
            out.push("iterm2".into());
        }
        "zen" | "zen browser" => {
            out.push("zen".into());
            out.push("zen browser".into());
        }
        _ => {}
    }
    out
}

pub fn is_app_allowed(app_name: &str, capture_mode: &str, allowed_apps: &[String]) -> bool {
    if capture_mode != "allowlist" {
        return true;
    }
    let incoming_aliases = canonical_aliases(app_name);
    for allowed in allowed_apps {
        let allowed_aliases = canonical_aliases(allowed);
        if incoming_aliases.iter().any(|a| allowed_aliases.contains(a)) {
            return true;
        }
    }
    false
}

pub fn build_apps_state(
    capture_mode: String,
    installed: Vec<(String, String)>,
    allowed_apps: Vec<String>,
) -> CaptureAppsState {
    let allowed_set: HashSet<String> = allowed_apps.iter().map(|a| a.to_lowercase()).collect();
    let mut seen_lower: HashSet<String> = HashSet::new();
    let mut apps: Vec<InstalledApp> = Vec::new();

    for (name, path) in installed {
        let low = name.to_lowercase();
        let enabled = allowed_set.contains(&low);
        seen_lower.insert(low);
        apps.push(InstalledApp {
            name,
            path,
            enabled,
        });
    }

    // Preserve manually added apps that are not currently in /Applications
    for custom in &allowed_apps {
        let low = custom.to_lowercase();
        if !seen_lower.contains(&low) {
            seen_lower.insert(low);
            apps.push(InstalledApp {
                name: custom.clone(),
                path: "Custom".to_string(),
                enabled: true,
            });
        }
    }

    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    CaptureAppsState {
        capture_mode,
        installed_apps: apps,
        allowed_apps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_blocks_unlisted_apps_and_supports_aliases() {
        let allowed = vec!["Safari".to_string(), "Visual Studio Code".to_string()];
        assert!(is_app_allowed("Safari", "allowlist", &allowed));
        assert!(is_app_allowed("VS Code", "allowlist", &allowed));
        assert!(is_app_allowed("Code", "allowlist", &allowed));
        assert!(!is_app_allowed("WhatsApp", "allowlist", &allowed));
        assert!(!is_app_allowed("Brave Browser", "allowlist", &allowed));
        assert!(is_app_allowed("WhatsApp", "all", &allowed));
    }

    #[test]
    fn default_suggestions_pick_only_installed_study_apps() {
        let installed = vec![
            ("Brave Browser".to_string(), "/Applications/Brave Browser.app".to_string()),
            ("Chess".to_string(), "/System/Applications/Chess.app".to_string()),
            ("Cursor".to_string(), "/Applications/Cursor.app".to_string()),
            ("WhatsApp".to_string(), "/Applications/WhatsApp.app".to_string()),
        ];
        let defaults = default_suggested_apps(&installed);
        assert_eq!(defaults, vec!["Brave Browser", "Cursor"]);
    }
}
