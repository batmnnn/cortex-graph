import Foundation

public struct PrivacyShieldCategory: Codable, Sendable, Equatable, Identifiable {
    public var id: String
    public var title: String
    public var detail: String
    public var isEnabled: Bool
    public var bundleIds: [String]
    public var domains: [String]
    public var filenamePatterns: [String]

    public init(
        id: String,
        title: String,
        detail: String,
        isEnabled: Bool,
        bundleIds: [String] = [],
        domains: [String] = [],
        filenamePatterns: [String] = []
    ) {
        self.id = id
        self.title = title
        self.detail = detail
        self.isEnabled = isEnabled
        self.bundleIds = bundleIds
        self.domains = domains
        self.filenamePatterns = filenamePatterns
    }

    private enum CodingKeys: String, CodingKey {
        case id
        case title
        case detail
        case isEnabled = "is_enabled"
        case bundleIds = "bundle_ids"
        case domains
        case filenamePatterns = "filename_patterns"
    }

    public static let standard: [PrivacyShieldCategory] = [
        PrivacyShieldCategory(
            id: "password-managers",
            title: "Password managers",
            detail: "1Password, Bitwarden, KeePassXC, and Keychain Access.",
            isEnabled: true,
            bundleIds: [
                "com.1password.1password",
                "com.agilebits.onepassword7",
                "com.bitwarden.desktop",
                "org.keepassxc.keepassxc",
                "com.apple.keychainaccess"
            ]
        ),
        PrivacyShieldCategory(
            id: "banking-and-health",
            title: "Banking and health",
            detail: "Banks, charts, and mail. * is a wildcard the core understands.",
            isEnabled: true,
            domains: [
                "*bank*",
                "chase.com",
                "mychart*",
                "mail.google.com",
                "accounts.google.com"
            ]
        ),
        PrivacyShieldCategory(
            id: "personal-messengers",
            title: "Personal messengers",
            detail: "Messages, WhatsApp, Signal, and Telegram. Slack stays available; direct messages are still dropped.",
            isEnabled: true,
            bundleIds: [
                "com.apple.MobileSMS",
                "net.whatsapp.WhatsApp",
                "org.whispersystems.signal-desktop",
                "ru.keepcoder.Telegram",
                "org.telegram.desktop"
            ]
        ),
        PrivacyShieldCategory(
            id: "secret-files",
            title: "Secret files",
            detail: "Environment files, keys, and certificates are never stored.",
            isEnabled: true,
            filenamePatterns: [
                ".env",
                "*.pem",
                "*.key",
                "secrets.*",
                "*.p12",
                "id_rsa"
            ]
        )
    ]
}

public struct CortexPreferences: Codable, Sendable, Equatable {
    public var strictness: StrictnessProfile
    public var dailyPromotionCap: Int
    public var monthlyBudgetUsd: Double
    public var airGapped: Bool
    public var intelligenceMode: IntelligenceMode
    public var preferredProvider: CloudProvider
    public var visionOcrEnabled: Bool
    public var blockPrivateWindows: Bool
    public var onboardingComplete: Bool
    public var onboardingStep: Int
    public var pausedUntilEpochMs: Int64?
    public var shield: [PrivacyShieldCategory]
    public var customBlockedBundleIds: [String]
    public var customBlockedDomains: [String]
    public var customFilenamePatterns: [String]
    public var familiarDomains: [String]
    public var vaultDisplayPath: String?
    public var blockedBundleIds: [String]
    public var blockedDomains: [String]
    public var blockedFilenamePatterns: [String]

    public init(
        strictness: StrictnessProfile = .balanced,
        dailyPromotionCap: Int = 12,
        monthlyBudgetUsd: Double = 5,
        airGapped: Bool = false,
        intelligenceMode: IntelligenceMode = .hybrid,
        preferredProvider: CloudProvider = .anthropic,
        visionOcrEnabled: Bool = false,
        blockPrivateWindows: Bool = true,
        onboardingComplete: Bool = false,
        onboardingStep: Int = 0,
        pausedUntilEpochMs: Int64? = nil,
        shield: [PrivacyShieldCategory] = PrivacyShieldCategory.standard,
        customBlockedBundleIds: [String] = [],
        customBlockedDomains: [String] = [],
        customFilenamePatterns: [String] = [],
        familiarDomains: [String] = [],
        vaultDisplayPath: String? = nil,
        blockedBundleIds: [String] = [],
        blockedDomains: [String] = [],
        blockedFilenamePatterns: [String] = []
    ) {
        self.strictness = strictness
        self.dailyPromotionCap = dailyPromotionCap
        self.monthlyBudgetUsd = monthlyBudgetUsd
        self.airGapped = airGapped
        self.intelligenceMode = intelligenceMode
        self.preferredProvider = preferredProvider
        self.visionOcrEnabled = visionOcrEnabled
        self.blockPrivateWindows = blockPrivateWindows
        self.onboardingComplete = onboardingComplete
        self.onboardingStep = onboardingStep
        self.pausedUntilEpochMs = pausedUntilEpochMs
        self.shield = shield
        self.customBlockedBundleIds = customBlockedBundleIds
        self.customBlockedDomains = customBlockedDomains
        self.customFilenamePatterns = customFilenamePatterns
        self.familiarDomains = familiarDomains
        self.vaultDisplayPath = vaultDisplayPath
        self.blockedBundleIds = blockedBundleIds
        self.blockedDomains = blockedDomains
        self.blockedFilenamePatterns = blockedFilenamePatterns
    }

    public static var standard: CortexPreferences {
        var preferences = CortexPreferences()
        preferences.rebuildDenylist()
        return preferences
    }

    public func isPaused(at date: Date = Date()) -> Bool {
        guard let pausedUntilEpochMs else { return false }
        let now = Int64(date.timeIntervalSince1970 * 1000)
        return pausedUntilEpochMs > now
    }

    public mutating func setAirGapped(_ enabled: Bool) {
        airGapped = enabled
        intelligenceMode = enabled ? .airGapped : .hybrid
    }

    public mutating func rebuildDenylist() {
        var bundles: [String] = []
        var domains: [String] = []
        var patterns: [String] = []
        for category in shield where category.isEnabled {
            bundles.append(contentsOf: category.bundleIds)
            domains.append(contentsOf: category.domains)
            patterns.append(contentsOf: category.filenamePatterns)
        }
        bundles.append(contentsOf: customBlockedBundleIds)
        domains.append(contentsOf: customBlockedDomains)
        patterns.append(contentsOf: customFilenamePatterns)
        blockedBundleIds = Self.unique(bundles)
        blockedDomains = Self.unique(domains)
        blockedFilenamePatterns = Self.unique(patterns)
        if airGapped {
            intelligenceMode = .airGapped
        } else if intelligenceMode == .airGapped {
            intelligenceMode = .hybrid
        }
        if onboardingStep < 0 { onboardingStep = 0 }
        if onboardingStep > 3 { onboardingStep = 3 }
        if dailyPromotionCap < 1 { dailyPromotionCap = 1 }
        if monthlyBudgetUsd < 0 { monthlyBudgetUsd = 0 }
    }

    private enum CodingKeys: String, CodingKey {
        case strictness
        case dailyPromotionCap = "daily_promotion_cap"
        case monthlyBudgetUsd = "monthly_budget_usd"
        case airGapped = "air_gapped"
        case intelligenceMode = "intelligence_mode"
        case preferredProvider = "preferred_provider"
        case visionOcrEnabled = "vision_ocr_enabled"
        case blockPrivateWindows = "block_private_windows"
        case onboardingComplete = "onboarding_complete"
        case onboardingStep = "onboarding_step"
        case pausedUntilEpochMs = "paused_until_epoch_ms"
        case shield
        case customBlockedBundleIds = "custom_blocked_bundle_ids"
        case customBlockedDomains = "custom_blocked_domains"
        case customFilenamePatterns = "custom_filename_patterns"
        case familiarDomains = "familiar_domains"
        case vaultDisplayPath = "vault_display_path"
        case blockedBundleIds = "blocked_bundle_ids"
        case blockedDomains = "blocked_domains"
        case blockedFilenamePatterns = "blocked_filename_patterns"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        strictness = try container.decodeIfPresent(StrictnessProfile.self, forKey: .strictness) ?? .balanced
        dailyPromotionCap = try container.decodeIfPresent(Int.self, forKey: .dailyPromotionCap) ?? 12
        monthlyBudgetUsd = try container.decodeIfPresent(Double.self, forKey: .monthlyBudgetUsd) ?? 5
        airGapped = try container.decodeIfPresent(Bool.self, forKey: .airGapped) ?? false
        intelligenceMode = try container.decodeIfPresent(IntelligenceMode.self, forKey: .intelligenceMode) ?? .hybrid
        preferredProvider = try container.decodeIfPresent(CloudProvider.self, forKey: .preferredProvider) ?? .anthropic
        visionOcrEnabled = try container.decodeIfPresent(Bool.self, forKey: .visionOcrEnabled) ?? false
        blockPrivateWindows = try container.decodeIfPresent(Bool.self, forKey: .blockPrivateWindows) ?? true
        onboardingComplete = try container.decodeIfPresent(Bool.self, forKey: .onboardingComplete) ?? false
        onboardingStep = try container.decodeIfPresent(Int.self, forKey: .onboardingStep) ?? 0
        pausedUntilEpochMs = try container.decodeIfPresent(Int64.self, forKey: .pausedUntilEpochMs)
        shield = try container.decodeIfPresent([PrivacyShieldCategory].self, forKey: .shield) ?? PrivacyShieldCategory.standard
        customBlockedBundleIds = try container.decodeIfPresent([String].self, forKey: .customBlockedBundleIds) ?? []
        customBlockedDomains = try container.decodeIfPresent([String].self, forKey: .customBlockedDomains) ?? []
        customFilenamePatterns = try container.decodeIfPresent([String].self, forKey: .customFilenamePatterns) ?? []
        familiarDomains = try container.decodeIfPresent([String].self, forKey: .familiarDomains) ?? []
        vaultDisplayPath = try container.decodeIfPresent(String.self, forKey: .vaultDisplayPath)
        blockedBundleIds = []
        blockedDomains = []
        blockedFilenamePatterns = []
        rebuildDenylist()
    }

    public func encode(to encoder: Encoder) throws {
        var copy = self
        copy.rebuildDenylist()
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(copy.strictness, forKey: .strictness)
        try container.encode(copy.dailyPromotionCap, forKey: .dailyPromotionCap)
        try container.encode(copy.monthlyBudgetUsd, forKey: .monthlyBudgetUsd)
        try container.encode(copy.airGapped, forKey: .airGapped)
        try container.encode(copy.intelligenceMode, forKey: .intelligenceMode)
        try container.encode(copy.preferredProvider, forKey: .preferredProvider)
        try container.encode(copy.visionOcrEnabled, forKey: .visionOcrEnabled)
        try container.encode(copy.blockPrivateWindows, forKey: .blockPrivateWindows)
        try container.encode(copy.onboardingComplete, forKey: .onboardingComplete)
        try container.encode(copy.onboardingStep, forKey: .onboardingStep)
        try container.encodeIfPresent(copy.pausedUntilEpochMs, forKey: .pausedUntilEpochMs)
        try container.encode(copy.shield, forKey: .shield)
        try container.encode(copy.customBlockedBundleIds, forKey: .customBlockedBundleIds)
        try container.encode(copy.customBlockedDomains, forKey: .customBlockedDomains)
        try container.encode(copy.customFilenamePatterns, forKey: .customFilenamePatterns)
        try container.encode(copy.familiarDomains, forKey: .familiarDomains)
        try container.encodeIfPresent(copy.vaultDisplayPath, forKey: .vaultDisplayPath)
        try container.encode(copy.blockedBundleIds, forKey: .blockedBundleIds)
        try container.encode(copy.blockedDomains, forKey: .blockedDomains)
        try container.encode(copy.blockedFilenamePatterns, forKey: .blockedFilenamePatterns)
    }

    private static func unique(_ values: [String]) -> [String] {
        var seen = Set<String>()
        var result: [String] = []
        for value in values {
            let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else { continue }
            if seen.insert(trimmed.lowercased()).inserted {
                result.append(trimmed)
            }
        }
        return result
    }
}

@MainActor
public enum PreferencesStore {
    public static func load() -> CortexPreferences {
        let url = CortexPaths.preferencesURL
        guard FileManager.default.fileExists(atPath: url.path) else {
            return .standard
        }
        do {
            let data = try Data(contentsOf: url)
            return try CortexJSON.decode(CortexPreferences.self, from: data)
        } catch {
            return .standard
        }
    }

    public static func save(_ preferences: CortexPreferences) throws {
        var copy = preferences
        copy.rebuildDenylist()
        try CortexPaths.ensureAppSupport()
        let data = try CortexJSON.encode(copy)
        try data.write(to: CortexPaths.preferencesURL, options: .atomic)
        try FileManager.default.setAttributes(
            [.posixPermissions: 0o600],
            ofItemAtPath: CortexPaths.preferencesURL.path
        )
    }
}
