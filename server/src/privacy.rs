pub const DEFAULT_BLOCKED_PATTERNS: &[&str] = &[
    "1password",
    "keychain",
    "bitwarden",
    "passwords",
    "signal",
    "whatsapp",
    "messages",
    "incognito",
    "private browsing",
    ".env",
    "system settings",
    "system preferences",
    "control center",
    "activity monitor",
    "127.0.0.1:14780",
    "localhost:14780",
    "cortex —",
    "cortex -",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrivacyCheck {
    Allowed,
    Blocked { matched_rule: String },
}

pub fn check_window(app_name: &str, window_title: &str, rules: &[String]) -> PrivacyCheck {
    let combined = format!("{} {}", app_name, window_title).to_lowercase();
    for rule in rules {
        let needle = rule.trim().to_lowercase();
        if !needle.is_empty() && combined.contains(&needle) {
            return PrivacyCheck::Blocked {
                matched_rule: rule.clone(),
            };
        }
    }
    PrivacyCheck::Allowed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_password_managers_private_windows_and_os_chrome() {
        let rules: Vec<String> = DEFAULT_BLOCKED_PATTERNS
            .iter()
            .map(|s| (*s).to_string())
            .collect();

        assert!(matches!(
            check_window("1Password", "Personal Vault", &rules),
            PrivacyCheck::Blocked { .. }
        ));
        assert!(matches!(
            check_window("Chrome", "Login — Incognito", &rules),
            PrivacyCheck::Blocked { .. }
        ));
        assert!(matches!(
            check_window("System Settings", "Privacy & Security", &rules),
            PrivacyCheck::Blocked { .. }
        ));
        assert!(matches!(
            check_window("Brave Browser", "Cortex - Brave - Work", &rules),
            PrivacyCheck::Blocked { .. }
        ));
        assert_eq!(
            check_window("Safari", "Attention Is All You Need — arXiv", &rules),
            PrivacyCheck::Allowed
        );
    }
}
