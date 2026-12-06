import Foundation

// JSON keys are the snake_case CodingKeys below. They match `serde` field names in
// `crates/cortex-core/src/types.rs`. Enums encode as their raw strings (`mental_model`,
// `prerequisite_of`, `ax_tree`). Do not set a JSONEncoder key strategy on these types.

public enum CortexJSON {
    public static func makeEncoder() -> JSONEncoder {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        return encoder
    }

    public static func makeDecoder() -> JSONDecoder {
        JSONDecoder()
    }

    public static func encode<T: Encodable>(_ value: T) throws -> Data {
        try makeEncoder().encode(value)
    }

    public static func decode<T: Decodable>(_ type: T.Type, from data: Data) throws -> T {
        try makeDecoder().decode(type, from: data)
    }
}

public enum CortexIdentity {
    public static let bundleIdentifier = "com.cortexos.CortexOS"
    public static let keychainService = "com.cortexos.CortexOS.byok"
}

public enum CortexPaths {
    public static var homeDirectory: URL {
        FileManager.default.homeDirectoryForCurrentUser
    }

    public static var socketPath: String {
        homeDirectory.appendingPathComponent(".cortex/cortex.sock").path
    }

    public static var rpcURL: URL {
        guard let url = URL(string: "http://127.0.0.1:14780/rpc") else {
            preconditionFailure("Invalid Cortex RPC URL")
        }
        return url
    }

    public static var appSupportURL: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? homeDirectory.appendingPathComponent("Library/Application Support")
        return base.appendingPathComponent("CortexOS", isDirectory: true)
    }

    public static var preferencesURL: URL {
        appSupportURL.appendingPathComponent("preferences.json")
    }

    public static var bookmarkURL: URL {
        appSupportURL.appendingPathComponent("vault.bookmark")
    }

    @discardableResult
    public static func ensureAppSupport() throws -> URL {
        let url = appSupportURL
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: url.path)
        return url
    }
}

public enum CortexCoreError: Error, LocalizedError, Equatable, Sendable {
    case unreachable(String)
    case timedOut
    case rpc(code: Int, message: String)
    case invalidResponse(String)
    case encoding(String)
    case keychain(Int32)
    case bookmark(String)

    public var isMethodNotFound: Bool {
        if case .rpc(let code, _) = self, code == -32601 {
            return true
        }
        return false
    }

    public var errorDescription: String? {
        switch self {
        case .unreachable(let detail):
            return "Cortex core is unreachable. \(detail)"
        case .timedOut:
            return "Cortex core timed out."
        case .rpc(_, let message):
            return message
        case .invalidResponse(let detail):
            return "Unexpected response from the core. \(detail)"
        case .encoding(let detail):
            return "Couldn't encode a core request. \(detail)"
        case .keychain(let status):
            return "Keychain error \(status)."
        case .bookmark(let detail):
            return detail
        }
    }
}

// MARK: - Ontology

public enum NodeType: String, Codable, CaseIterable, Hashable, Sendable {
    case concept
    case mentalModel = "mental_model"
    case algorithm
    case dataStructure = "data_structure"
    case protocolType = "protocol"
    case source
    case project
    case person
    case question
    case vaultNote = "vault_note"

    public var displayTitle: String {
        switch self {
        case .concept: return "Concept"
        case .mentalModel: return "Mental Model"
        case .algorithm: return "Algorithm"
        case .dataStructure: return "Data Structure"
        case .protocolType: return "Protocol"
        case .source: return "Source"
        case .project: return "Project"
        case .person: return "Person"
        case .question: return "Question"
        case .vaultNote: return "Vault Note"
        }
    }
}

public enum RelationType: String, Codable, CaseIterable, Hashable, Sendable {
    case prerequisiteOf = "prerequisite_of"
    case extends
    case contrastsWith = "contrasts_with"
    case partOf = "part_of"
    case generalizes
    case instantiates
    case answers
    case bridgesVault = "bridges_vault"
    case coOccurredWith = "co_occurred_with"
    case appliedIn = "applied_in"
    case sourcedFrom = "sourced_from"
    case authoredBy = "authored_by"

    public var displayTitle: String {
        switch self {
        case .prerequisiteOf: return "Prerequisite"
        case .extends: return "Extends"
        case .contrastsWith: return "Contrasts"
        case .partOf: return "Part of"
        case .generalizes: return "Generalizes"
        case .instantiates: return "Instantiates"
        case .answers: return "Answers"
        case .bridgesVault: return "Vault Bridge"
        case .coOccurredWith: return "Co-occurred"
        case .appliedIn: return "Applied in"
        case .sourcedFrom: return "Sourced from"
        case .authoredBy: return "Authored by"
        }
    }
}

public enum LifecycleState: String, Codable, CaseIterable, Hashable, Sendable {
    case radar
    case frontier
    case promoted
    case archived
    case suppressed

    public var displayTitle: String {
        switch self {
        case .radar: return "Radar"
        case .frontier: return "Frontier"
        case .promoted: return "Promoted"
        case .archived: return "Archived"
        case .suppressed: return "Suppressed"
        }
    }
}

public enum MasteryState: String, Codable, CaseIterable, Hashable, Sendable {
    case unseen
    case encountered
    case learning
    case applied
    case mastered
    case fading

    public var displayTitle: String {
        rawValue.capitalized
    }

    /// Heat used by the mastery heatmap, from barely seen to stable.
    public var heat: Double {
        switch self {
        case .unseen: return 0.08
        case .encountered: return 0.28
        case .learning: return 0.48
        case .applied: return 0.72
        case .mastered: return 0.96
        case .fading: return 0.38
        }
    }
}

public enum EnrichmentStatus: String, Codable, CaseIterable, Hashable, Sendable {
    case none
    case queued
    case localOnly = "local_only"
    case enriched
    case failed

    public var displayTitle: String {
        switch self {
        case .none: return "None"
        case .queued: return "Queued"
        case .localOnly: return "Local only"
        case .enriched: return "Enriched"
        case .failed: return "Failed"
        }
    }
}

public enum EdgeProvenance: String, Codable, CaseIterable, Hashable, Sendable {
    case telemetry
    case mlxLocal = "mlx_local"
    case frontierAi = "frontier_ai"
    case obsidianHuman = "obsidian_human"
    case groundedSearch = "grounded_search"

    public var displayTitle: String {
        switch self {
        case .telemetry: return "Telemetry"
        case .mlxLocal: return "On-device MLX"
        case .frontierAi: return "Frontier AI"
        case .obsidianHuman: return "Obsidian"
        case .groundedSearch: return "Grounded search"
        }
    }
}

public enum AttentionRole: String, Codable, CaseIterable, Hashable, Sendable {
    case focused
    case coActive = "co_active"
    case background

    public var displayTitle: String {
        switch self {
        case .focused: return "Focused"
        case .coActive: return "Co-active"
        case .background: return "Background"
        }
    }
}

public enum CaptureTier: String, Codable, CaseIterable, Hashable, Sendable {
    case axTree = "ax_tree"
    case visionOcr = "vision_ocr"
    case obsidianSync = "obsidian_sync"
    case manualHud = "manual_hud"

    public var displayTitle: String {
        switch self {
        case .axTree: return "AXUIElement"
        case .visionOcr: return "Vision OCR"
        case .obsidianSync: return "Obsidian"
        case .manualHud: return "HUD"
        }
    }
}

public enum ReadingRung: String, Codable, CaseIterable, Hashable, Sendable {
    case intuition5m = "intuition_5m"
    case canonicalSource = "canonical_source"
    case handsOnCode = "hands_on_code"

    public var displayTitle: String {
        switch self {
        case .intuition5m: return "5-Min Intuition"
        case .canonicalSource: return "Canonical Source"
        case .handsOnCode: return "Hands-On / Code"
        }
    }
}

public enum StrictnessProfile: String, Codable, CaseIterable, Hashable, Sendable {
    case exploratory
    case balanced
    case strict

    public var displayTitle: String {
        switch self {
        case .exploratory: return "Exploratory"
        case .balanced: return "Balanced"
        case .strict: return "Strict Signal"
        }
    }

    public var summary: String {
        switch self {
        case .exploratory:
            return "Keeps more adjacent ideas. Auto-promote at 0.58."
        case .balanced:
            return "Default. Auto-promote at 0.70, with a hard daily cap."
        case .strict:
            return "Only high-signal concepts. Auto-promote at 0.84."
        }
    }

    public var autoPromoteThreshold: Double {
        switch self {
        case .exploratory: return 0.58
        case .balanced: return 0.70
        case .strict: return 0.84
        }
    }

    public var frontierThreshold: Double {
        switch self {
        case .exploratory: return 0.44
        case .balanced: return 0.56
        case .strict: return 0.70
        }
    }

    public var radarThreshold: Double {
        switch self {
        case .exploratory: return 0.30
        case .balanced: return 0.40
        case .strict: return 0.50
        }
    }
}

public enum RoutingDecision: String, Codable, CaseIterable, Hashable, Sendable {
    case drop
    case shadowRadar = "shadow_radar"
    case dailyFrontier = "daily_frontier"
    case autoPromoteVault = "auto_promote_vault"
    case silentVaultBacklink = "silent_vault_backlink"

    public var displayTitle: String {
        switch self {
        case .drop: return "Drop"
        case .shadowRadar: return "Shadow Radar"
        case .dailyFrontier: return "Daily Frontier"
        case .autoPromoteVault: return "Auto-promote"
        case .silentVaultBacklink: return "Silent backlink"
        }
    }
}

public enum CapturePresence: String, Codable, CaseIterable, Hashable, Sendable {
    case activeLocal = "active_local"
    case enrichingCloud = "enriching_cloud"
    case blockedApp = "blocked_app"
    case paused
    case offline

    public var displayTitle: String {
        switch self {
        case .activeLocal: return "Active (Local)"
        case .enrichingCloud: return "Enriching (Cloud)"
        case .blockedApp: return "Blocked App (No Capture)"
        case .paused: return "Paused"
        case .offline: return "Core Offline"
        }
    }
}

public enum IntelligenceMode: String, Codable, CaseIterable, Hashable, Sendable {
    case hybrid
    case airGapped = "air_gapped"

    public var displayTitle: String {
        switch self {
        case .hybrid: return "Hybrid"
        case .airGapped: return "Air-gapped local"
        }
    }
}

public enum CloudProvider: String, Codable, CaseIterable, Hashable, Sendable, Identifiable {
    case anthropic
    case openai
    case gemini
    case openrouter

    public var id: String { rawValue }

    public var displayName: String {
        switch self {
        case .anthropic: return "Anthropic"
        case .openai: return "OpenAI"
        case .gemini: return "Gemini"
        case .openrouter: return "OpenRouter"
        }
    }
}

public enum ModelDownloadPhase: String, Codable, CaseIterable, Hashable, Sendable {
    case idle
    case downloading
    case ready
    case failed
}

public enum CortexTransport: String, Codable, Hashable, Sendable {
    case none
    case unixSocket = "unix"
    case loopbackHTTP = "http"
}

// MARK: - Records

public struct NodeRecord: Codable, Sendable, Equatable, Identifiable {
    public var nodeId: String
    public var canonicalKey: String
    public var displayName: String
    public var nodeType: NodeType
    public var domainTag: String?
    public var senseDisambig: String?
    public var summaryShort: String?
    public var vaultBridgeMd: String?
    public var lifecycleState: LifecycleState
    public var masteryState: MasteryState
    public var pigScore: Double
    public var zipfRarity: Double
    public var vaultDistance: Double
    public var masteryStability: Double
    public var masteryScore: Double
    public var sightingCount: Int64
    public var distinctAppsCount: Int64
    public var totalDwellSec: Int64
    public var vaultRelPath: String?
    public var humanZoneHash: String?
    public var managedZoneHash: String?
    public var lastVaultSyncAt: Int64?
    public var enrichmentStatus: EnrichmentStatus
    public var enrichedAt: Int64?
    public var firstSeenAt: Int64
    public var lastSeenAt: Int64
    public var lastReviewedAt: Int64?
    public var createdAt: Int64
    public var updatedAt: Int64

    public var id: String { nodeId }

    public init(
        nodeId: String,
        canonicalKey: String,
        displayName: String,
        nodeType: NodeType,
        domainTag: String? = nil,
        senseDisambig: String? = nil,
        summaryShort: String? = nil,
        vaultBridgeMd: String? = nil,
        lifecycleState: LifecycleState,
        masteryState: MasteryState,
        pigScore: Double,
        zipfRarity: Double,
        vaultDistance: Double,
        masteryStability: Double,
        masteryScore: Double,
        sightingCount: Int64,
        distinctAppsCount: Int64,
        totalDwellSec: Int64,
        vaultRelPath: String? = nil,
        humanZoneHash: String? = nil,
        managedZoneHash: String? = nil,
        lastVaultSyncAt: Int64? = nil,
        enrichmentStatus: EnrichmentStatus,
        enrichedAt: Int64? = nil,
        firstSeenAt: Int64,
        lastSeenAt: Int64,
        lastReviewedAt: Int64? = nil,
        createdAt: Int64,
        updatedAt: Int64
    ) {
        self.nodeId = nodeId
        self.canonicalKey = canonicalKey
        self.displayName = displayName
        self.nodeType = nodeType
        self.domainTag = domainTag
        self.senseDisambig = senseDisambig
        self.summaryShort = summaryShort
        self.vaultBridgeMd = vaultBridgeMd
        self.lifecycleState = lifecycleState
        self.masteryState = masteryState
        self.pigScore = pigScore
        self.zipfRarity = zipfRarity
        self.vaultDistance = vaultDistance
        self.masteryStability = masteryStability
        self.masteryScore = masteryScore
        self.sightingCount = sightingCount
        self.distinctAppsCount = distinctAppsCount
        self.totalDwellSec = totalDwellSec
        self.vaultRelPath = vaultRelPath
        self.humanZoneHash = humanZoneHash
        self.managedZoneHash = managedZoneHash
        self.lastVaultSyncAt = lastVaultSyncAt
        self.enrichmentStatus = enrichmentStatus
        self.enrichedAt = enrichedAt
        self.firstSeenAt = firstSeenAt
        self.lastSeenAt = lastSeenAt
        self.lastReviewedAt = lastReviewedAt
        self.createdAt = createdAt
        self.updatedAt = updatedAt
    }

    private enum CodingKeys: String, CodingKey {
        case nodeId = "node_id"
        case canonicalKey = "canonical_key"
        case displayName = "display_name"
        case nodeType = "node_type"
        case domainTag = "domain_tag"
        case senseDisambig = "sense_disambig"
        case summaryShort = "summary_short"
        case vaultBridgeMd = "vault_bridge_md"
        case lifecycleState = "lifecycle_state"
        case masteryState = "mastery_state"
        case pigScore = "pig_score"
        case zipfRarity = "zipf_rarity"
        case vaultDistance = "vault_distance"
        case masteryStability = "mastery_stability"
        case masteryScore = "mastery_score"
        case sightingCount = "sighting_count"
        case distinctAppsCount = "distinct_apps_count"
        case totalDwellSec = "total_dwell_sec"
        case vaultRelPath = "vault_rel_path"
        case humanZoneHash = "human_zone_hash"
        case managedZoneHash = "managed_zone_hash"
        case lastVaultSyncAt = "last_vault_sync_at"
        case enrichmentStatus = "enrichment_status"
        case enrichedAt = "enriched_at"
        case firstSeenAt = "first_seen_at"
        case lastSeenAt = "last_seen_at"
        case lastReviewedAt = "last_reviewed_at"
        case createdAt = "created_at"
        case updatedAt = "updated_at"
    }
}

public extension NodeRecord {
    static func make(
        nodeId: String = "01HZSAMPLE00000000000000000",
        canonicalKey: String = "concept::modified-rejection-sampling",
        displayName: String = "Modified Rejection Sampling",
        nodeType: NodeType = .concept,
        domainTag: String? = "llm-inference",
        senseDisambig: String? = "Exact distribution-preserving token acceptance in speculative decoding",
        summaryShort: String? = "Accepts draft tokens with min(1, p(x)/q(x)) so the target distribution stays exact.",
        vaultBridgeMd: String? = "Connects to [[Polynomial Interpolation]]",
        lifecycleState: LifecycleState = .frontier,
        masteryState: MasteryState = .encountered,
        pigScore: Double = 0.82,
        zipfRarity: Double = 0.91,
        vaultDistance: Double = 0.74,
        masteryStability: Double = 0.2,
        masteryScore: Double = 0.15,
        sightingCount: Int64 = 4,
        distinctAppsCount: Int64 = 3,
        totalDwellSec: Int64 = 180,
        vaultRelPath: String? = nil,
        enrichmentStatus: EnrichmentStatus = .none,
        firstSeenAt: Int64 = 1_733_000_000_000,
        lastSeenAt: Int64 = 1_733_500_000_000,
        createdAt: Int64 = 1_733_000_000_000,
        updatedAt: Int64 = 1_733_500_000_000
    ) -> NodeRecord {
        NodeRecord(
            nodeId: nodeId,
            canonicalKey: canonicalKey,
            displayName: displayName,
            nodeType: nodeType,
            domainTag: domainTag,
            senseDisambig: senseDisambig,
            summaryShort: summaryShort,
            vaultBridgeMd: vaultBridgeMd,
            lifecycleState: lifecycleState,
            masteryState: masteryState,
            pigScore: pigScore,
            zipfRarity: zipfRarity,
            vaultDistance: vaultDistance,
            masteryStability: masteryStability,
            masteryScore: masteryScore,
            sightingCount: sightingCount,
            distinctAppsCount: distinctAppsCount,
            totalDwellSec: totalDwellSec,
            vaultRelPath: vaultRelPath,
            enrichmentStatus: enrichmentStatus,
            firstSeenAt: firstSeenAt,
            lastSeenAt: lastSeenAt,
            createdAt: createdAt,
            updatedAt: updatedAt
        )
    }
}

public struct NodeAliasRecord: Codable, Sendable, Equatable, Identifiable {
    public var aliasId: String
    public var nodeId: String
    public var aliasNorm: String
    public var aliasDisplay: String
    public var source: String
    public var confidence: Double
    public var createdAt: Int64
    public var id: String { aliasId }

    public init(
        aliasId: String,
        nodeId: String,
        aliasNorm: String,
        aliasDisplay: String,
        source: String,
        confidence: Double,
        createdAt: Int64
    ) {
        self.aliasId = aliasId
        self.nodeId = nodeId
        self.aliasNorm = aliasNorm
        self.aliasDisplay = aliasDisplay
        self.source = source
        self.confidence = confidence
        self.createdAt = createdAt
    }

    private enum CodingKeys: String, CodingKey {
        case aliasId = "alias_id"
        case nodeId = "node_id"
        case aliasNorm = "alias_norm"
        case aliasDisplay = "alias_display"
        case source
        case confidence
        case createdAt = "created_at"
    }
}

public struct EdgeRecord: Codable, Sendable, Equatable, Identifiable {
    public var edgeId: String
    public var sourceNodeId: String
    public var targetNodeId: String
    public var relationType: RelationType
    public var weight: Double
    public var confidence: Double
    public var provenance: EdgeProvenance
    public var rationale: String?
    public var coOccurrenceCount: Int64
    public var firstSeenAt: Int64
    public var lastSeenAt: Int64
    public var id: String { edgeId }

    public init(
        edgeId: String,
        sourceNodeId: String,
        targetNodeId: String,
        relationType: RelationType,
        weight: Double,
        confidence: Double,
        provenance: EdgeProvenance,
        rationale: String? = nil,
        coOccurrenceCount: Int64,
        firstSeenAt: Int64,
        lastSeenAt: Int64
    ) {
        self.edgeId = edgeId
        self.sourceNodeId = sourceNodeId
        self.targetNodeId = targetNodeId
        self.relationType = relationType
        self.weight = weight
        self.confidence = confidence
        self.provenance = provenance
        self.rationale = rationale
        self.coOccurrenceCount = coOccurrenceCount
        self.firstSeenAt = firstSeenAt
        self.lastSeenAt = lastSeenAt
    }

    private enum CodingKeys: String, CodingKey {
        case edgeId = "edge_id"
        case sourceNodeId = "source_node_id"
        case targetNodeId = "target_node_id"
        case relationType = "relation_type"
        case weight
        case confidence
        case provenance
        case rationale
        case coOccurrenceCount = "co_occurrence_count"
        case firstSeenAt = "first_seen_at"
        case lastSeenAt = "last_seen_at"
    }
}

public struct WorkSessionRecord: Codable, Sendable, Equatable, Identifiable {
    public var sessionId: String
    public var inferredTopic: String?
    public var primaryProjectId: String?
    public var startedAt: Int64
    public var endedAt: Int64?
    public var totalActiveSec: Int64
    public var canvasRelPath: String?
    public var id: String { sessionId }

    public init(
        sessionId: String,
        inferredTopic: String? = nil,
        primaryProjectId: String? = nil,
        startedAt: Int64,
        endedAt: Int64? = nil,
        totalActiveSec: Int64,
        canvasRelPath: String? = nil
    ) {
        self.sessionId = sessionId
        self.inferredTopic = inferredTopic
        self.primaryProjectId = primaryProjectId
        self.startedAt = startedAt
        self.endedAt = endedAt
        self.totalActiveSec = totalActiveSec
        self.canvasRelPath = canvasRelPath
    }

    private enum CodingKeys: String, CodingKey {
        case sessionId = "session_id"
        case inferredTopic = "inferred_topic"
        case primaryProjectId = "primary_project_id"
        case startedAt = "started_at"
        case endedAt = "ended_at"
        case totalActiveSec = "total_active_sec"
        case canvasRelPath = "canvas_rel_path"
    }
}

public struct ObservationRecord: Codable, Sendable, Equatable, Identifiable {
    public var obsId: String
    public var nodeId: String
    public var sessionId: String
    public var appBundleId: String
    public var appName: String
    public var windowTitleRedacted: String
    public var sourceLocator: String?
    public var captureTier: CaptureTier
    public var attentionRole: AttentionRole
    public var dwellSec: Int64
    public var switchCount: Int64
    public var wasHighlighted: Bool
    public var contextSentence: String?
    public var observedAt: Int64
    public var id: String { obsId }

    public init(
        obsId: String,
        nodeId: String,
        sessionId: String,
        appBundleId: String,
        appName: String,
        windowTitleRedacted: String,
        sourceLocator: String? = nil,
        captureTier: CaptureTier,
        attentionRole: AttentionRole,
        dwellSec: Int64,
        switchCount: Int64,
        wasHighlighted: Bool,
        contextSentence: String? = nil,
        observedAt: Int64
    ) {
        self.obsId = obsId
        self.nodeId = nodeId
        self.sessionId = sessionId
        self.appBundleId = appBundleId
        self.appName = appName
        self.windowTitleRedacted = windowTitleRedacted
        self.sourceLocator = sourceLocator
        self.captureTier = captureTier
        self.attentionRole = attentionRole
        self.dwellSec = dwellSec
        self.switchCount = switchCount
        self.wasHighlighted = wasHighlighted
        self.contextSentence = contextSentence
        self.observedAt = observedAt
    }

    private enum CodingKeys: String, CodingKey {
        case obsId = "obs_id"
        case nodeId = "node_id"
        case sessionId = "session_id"
        case appBundleId = "app_bundle_id"
        case appName = "app_name"
        case windowTitleRedacted = "window_title_redacted"
        case sourceLocator = "source_locator"
        case captureTier = "capture_tier"
        case attentionRole = "attention_role"
        case dwellSec = "dwell_sec"
        case switchCount = "switch_count"
        case wasHighlighted = "was_highlighted"
        case contextSentence = "context_sentence"
        case observedAt = "observed_at"
    }
}

public struct ReadingItemRecord: Codable, Sendable, Equatable, Identifiable {
    public var itemId: String
    public var nodeId: String
    public var rung: ReadingRung
    public var title: String
    public var venue: String
    public var url: String
    public var whyRelevant: String
    public var verificationStatus: String
    public var httpStatus: Int64?
    public var verifiedAt: Int64?
    public var userReadState: String
    public var createdAt: Int64
    public var id: String { itemId }

    public init(
        itemId: String,
        nodeId: String,
        rung: ReadingRung,
        title: String,
        venue: String,
        url: String,
        whyRelevant: String,
        verificationStatus: String,
        httpStatus: Int64? = nil,
        verifiedAt: Int64? = nil,
        userReadState: String,
        createdAt: Int64
    ) {
        self.itemId = itemId
        self.nodeId = nodeId
        self.rung = rung
        self.title = title
        self.venue = venue
        self.url = url
        self.whyRelevant = whyRelevant
        self.verificationStatus = verificationStatus
        self.httpStatus = httpStatus
        self.verifiedAt = verifiedAt
        self.userReadState = userReadState
        self.createdAt = createdAt
    }

    private enum CodingKeys: String, CodingKey {
        case itemId = "item_id"
        case nodeId = "node_id"
        case rung
        case title
        case venue
        case url
        case whyRelevant = "why_relevant"
        case verificationStatus = "verification_status"
        case httpStatus = "http_status"
        case verifiedAt = "verified_at"
        case userReadState = "user_read_state"
        case createdAt = "created_at"
    }
}

public struct AuditEntryRecord: Codable, Sendable, Equatable, Identifiable {
    public var auditId: String
    public var provider: String
    public var modelName: String?
    public var nodeId: String?
    public var payloadJson: String
    public var inputTokens: Int64
    public var outputTokens: Int64
    public var estimatedCostUsd: Double
    public var sentAt: Int64
    public var id: String { auditId }

    public init(
        auditId: String,
        provider: String,
        modelName: String? = nil,
        nodeId: String? = nil,
        payloadJson: String,
        inputTokens: Int64,
        outputTokens: Int64,
        estimatedCostUsd: Double,
        sentAt: Int64
    ) {
        self.auditId = auditId
        self.provider = provider
        self.modelName = modelName
        self.nodeId = nodeId
        self.payloadJson = payloadJson
        self.inputTokens = inputTokens
        self.outputTokens = outputTokens
        self.estimatedCostUsd = estimatedCostUsd
        self.sentAt = sentAt
    }

    private enum CodingKeys: String, CodingKey {
        case auditId = "audit_id"
        case provider
        case modelName = "model_name"
        case nodeId = "node_id"
        case payloadJson = "payload_json"
        case inputTokens = "input_tokens"
        case outputTokens = "output_tokens"
        case estimatedCostUsd = "estimated_cost_usd"
        case sentAt = "sent_at"
    }
}

public struct BlockedCaptureRecord: Codable, Sendable, Equatable, Identifiable {
    public var eventId: String
    public var bundleId: String
    public var appName: String
    public var reason: String
    public var sourceLocator: String?
    public var observedAt: Int64
    public var id: String { eventId }

    public init(
        eventId: String,
        bundleId: String,
        appName: String,
        reason: String,
        sourceLocator: String? = nil,
        observedAt: Int64
    ) {
        self.eventId = eventId
        self.bundleId = bundleId
        self.appName = appName
        self.reason = reason
        self.sourceLocator = sourceLocator
        self.observedAt = observedAt
    }

    private enum CodingKeys: String, CodingKey {
        case eventId = "event_id"
        case bundleId = "bundle_id"
        case appName = "app_name"
        case reason
        case sourceLocator = "source_locator"
        case observedAt = "observed_at"
    }
}

// MARK: - Pipeline DTOs

public struct WindowSnapshot: Codable, Sendable, Equatable {
    public var bundleId: String
    public var appName: String
    public var windowTitle: String
    public var sourceLocator: String?
    public var role: AttentionRole
    public var captureTier: CaptureTier
    public var dwellSec: Int
    public var switchCount: Int
    public var isPrivateWindow: Bool
    public var selectedText: String?
    public var viewportText: String
    public var observedAtMs: Int64

    public init(
        bundleId: String,
        appName: String,
        windowTitle: String,
        sourceLocator: String? = nil,
        role: AttentionRole,
        captureTier: CaptureTier,
        dwellSec: Int,
        switchCount: Int,
        isPrivateWindow: Bool,
        selectedText: String? = nil,
        viewportText: String,
        observedAtMs: Int64
    ) {
        self.bundleId = bundleId
        self.appName = appName
        self.windowTitle = windowTitle
        self.sourceLocator = sourceLocator
        self.role = role
        self.captureTier = captureTier
        self.dwellSec = dwellSec
        self.switchCount = switchCount
        self.isPrivateWindow = isPrivateWindow
        self.selectedText = selectedText
        self.viewportText = viewportText
        self.observedAtMs = observedAtMs
    }

    private enum CodingKeys: String, CodingKey {
        case bundleId = "bundle_id"
        case appName = "app_name"
        case windowTitle = "window_title"
        case sourceLocator = "source_locator"
        case role
        case captureTier = "capture_tier"
        case dwellSec = "dwell_sec"
        case switchCount = "switch_count"
        case isPrivateWindow = "is_private_window"
        case selectedText = "selected_text"
        case viewportText = "viewport_text"
        case observedAtMs = "observed_at_ms"
    }
}

public struct CandidateSpan: Codable, Sendable, Equatable {
    public var phrase: String
    public var normalized: String
    public var zipfRarity: Double
    public var contextSentence: String
    public var wasHighlighted: Bool

    public init(
        phrase: String,
        normalized: String,
        zipfRarity: Double,
        contextSentence: String,
        wasHighlighted: Bool
    ) {
        self.phrase = phrase
        self.normalized = normalized
        self.zipfRarity = zipfRarity
        self.contextSentence = contextSentence
        self.wasHighlighted = wasHighlighted
    }

    private enum CodingKeys: String, CodingKey {
        case phrase
        case normalized
        case zipfRarity = "zipf_rarity"
        case contextSentence = "context_sentence"
        case wasHighlighted = "was_highlighted"
    }
}

public struct PigFeatures: Codable, Sendable, Equatable {
    public var rarity: Double
    public var vaultDistance: Double
    public var attention: Double
    public var crossWindow: Double
    public var frictionBonus: Double

    public init(rarity: Double, vaultDistance: Double, attention: Double, crossWindow: Double, frictionBonus: Double) {
        self.rarity = rarity
        self.vaultDistance = vaultDistance
        self.attention = attention
        self.crossWindow = crossWindow
        self.frictionBonus = frictionBonus
    }

    private enum CodingKeys: String, CodingKey {
        case rarity
        case vaultDistance = "vault_distance"
        case attention
        case crossWindow = "cross_window"
        case frictionBonus = "friction_bonus"
    }
}

public struct ScoredConcept: Codable, Sendable, Equatable, Identifiable {
    public var nodeId: String
    public var displayName: String
    public var pigScore: Double
    public var features: PigFeatures
    public var decision: RoutingDecision
    public var id: String { nodeId }

    public init(nodeId: String, displayName: String, pigScore: Double, features: PigFeatures, decision: RoutingDecision) {
        self.nodeId = nodeId
        self.displayName = displayName
        self.pigScore = pigScore
        self.features = features
        self.decision = decision
    }

    private enum CodingKeys: String, CodingKey {
        case nodeId = "node_id"
        case displayName = "display_name"
        case pigScore = "pig_score"
        case features
        case decision
    }
}

public struct IngestOutcome: Codable, Sendable, Equatable {
    public var blockedReason: String?
    public var activeSessionId: String
    public var rawTokenCount: Int
    public var stage1CandidateSpans: [CandidateSpan]
    public var promotedOrUpdated: [ScoredConcept]
    public var suppressedMasteredIds: [String]

    public init(
        blockedReason: String? = nil,
        activeSessionId: String,
        rawTokenCount: Int,
        stage1CandidateSpans: [CandidateSpan],
        promotedOrUpdated: [ScoredConcept] = [],
        suppressedMasteredIds: [String] = []
    ) {
        self.blockedReason = blockedReason
        self.activeSessionId = activeSessionId
        self.rawTokenCount = rawTokenCount
        self.stage1CandidateSpans = stage1CandidateSpans
        self.promotedOrUpdated = promotedOrUpdated
        self.suppressedMasteredIds = suppressedMasteredIds
    }

    private enum CodingKeys: String, CodingKey {
        case blockedReason = "blocked_reason"
        case activeSessionId = "active_session_id"
        case rawTokenCount = "raw_token_count"
        case stage1CandidateSpans = "stage1_candidate_spans"
        case promotedOrUpdated = "promoted_or_updated"
        case suppressedMasteredIds = "suppressed_mastered_ids"
    }
}

public struct ExtractedRelation: Codable, Sendable, Equatable {
    public var targetName: String
    public var relationType: RelationType
    public var confidence: Double
    public var rationale: String

    public init(targetName: String, relationType: RelationType, confidence: Double, rationale: String) {
        self.targetName = targetName
        self.relationType = relationType
        self.confidence = confidence
        self.rationale = rationale
    }

    private enum CodingKeys: String, CodingKey {
        case targetName = "target_name"
        case relationType = "relation_type"
        case confidence
        case rationale
    }
}

public struct ExtractedConcept: Codable, Sendable, Equatable {
    public var canonicalName: String
    public var aliases: [String]
    public var nodeType: NodeType
    public var domainTag: String?
    public var senseDisambig: String?
    public var contextSentence: String
    public var semanticSpecificity: Double
    public var relations: [ExtractedRelation]

    public init(
        canonicalName: String,
        aliases: [String] = [],
        nodeType: NodeType,
        domainTag: String? = nil,
        senseDisambig: String? = nil,
        contextSentence: String,
        semanticSpecificity: Double,
        relations: [ExtractedRelation] = []
    ) {
        self.canonicalName = canonicalName
        self.aliases = aliases
        self.nodeType = nodeType
        self.domainTag = domainTag
        self.senseDisambig = senseDisambig
        self.contextSentence = contextSentence
        self.semanticSpecificity = semanticSpecificity
        self.relations = relations
    }

    private enum CodingKeys: String, CodingKey {
        case canonicalName = "canonical_name"
        case aliases
        case nodeType = "node_type"
        case domainTag = "domain_tag"
        case senseDisambig = "sense_disambig"
        case contextSentence = "context_sentence"
        case semanticSpecificity = "semantic_specificity"
        case relations
    }
}

public struct MlxConceptExtraction: Codable, Sendable, Equatable {
    public var sessionId: String
    public var sessionTopic: String
    public var appBundleId: String
    public var appName: String
    public var windowTitleRedacted: String
    public var sourceLocator: String?
    public var dwellSec: Int
    public var switchCount: Int
    public var wasHighlighted: Bool
    public var concepts: [ExtractedConcept]

    public init(
        sessionId: String,
        sessionTopic: String,
        appBundleId: String,
        appName: String,
        windowTitleRedacted: String,
        sourceLocator: String? = nil,
        dwellSec: Int,
        switchCount: Int,
        wasHighlighted: Bool,
        concepts: [ExtractedConcept]
    ) {
        self.sessionId = sessionId
        self.sessionTopic = sessionTopic
        self.appBundleId = appBundleId
        self.appName = appName
        self.windowTitleRedacted = windowTitleRedacted
        self.sourceLocator = sourceLocator
        self.dwellSec = dwellSec
        self.switchCount = switchCount
        self.wasHighlighted = wasHighlighted
        self.concepts = concepts
    }

    private enum CodingKeys: String, CodingKey {
        case sessionId = "session_id"
        case sessionTopic = "session_topic"
        case appBundleId = "app_bundle_id"
        case appName = "app_name"
        case windowTitleRedacted = "window_title_redacted"
        case sourceLocator = "source_locator"
        case dwellSec = "dwell_sec"
        case switchCount = "switch_count"
        case wasHighlighted = "was_highlighted"
        case concepts
    }
}

public struct GraphNeighborhood: Codable, Sendable, Equatable {
    public var center: NodeRecord
    public var neighbors: [NodeRecord]
    public var edges: [EdgeRecord]
    public var readingItems: [ReadingItemRecord]
    public var recentObservations: [ObservationRecord]
    public var aliases: [NodeAliasRecord]

    public init(
        center: NodeRecord,
        neighbors: [NodeRecord],
        edges: [EdgeRecord],
        readingItems: [ReadingItemRecord] = [],
        recentObservations: [ObservationRecord] = [],
        aliases: [NodeAliasRecord] = []
    ) {
        self.center = center
        self.neighbors = neighbors
        self.edges = edges
        self.readingItems = readingItems
        self.recentObservations = recentObservations
        self.aliases = aliases
    }

    private enum CodingKeys: String, CodingKey {
        case center
        case neighbors
        case edges
        case readingItems = "reading_items"
        case recentObservations = "recent_observations"
        case aliases
    }
}

public struct BridgeOpportunity: Codable, Sendable, Equatable, Identifiable {
    public var node: NodeRecord
    public var betweennessScore: Double
    public var connectedClusters: [String]
    public var bridgeRationale: String
    public var id: String { node.nodeId }

    public init(node: NodeRecord, betweennessScore: Double, connectedClusters: [String], bridgeRationale: String) {
        self.node = node
        self.betweennessScore = betweennessScore
        self.connectedClusters = connectedClusters
        self.bridgeRationale = bridgeRationale
    }

    private enum CodingKeys: String, CodingKey {
        case node
        case betweennessScore = "betweenness_score"
        case connectedClusters = "connected_clusters"
        case bridgeRationale = "bridge_rationale"
    }
}

public struct KnowledgeDebtItem: Codable, Sendable, Equatable, Identifiable {
    public var node: NodeRecord
    public var debtScore: Double
    public var reason: String
    public var id: String { node.nodeId }

    public init(node: NodeRecord, debtScore: Double, reason: String) {
        self.node = node
        self.debtScore = debtScore
        self.reason = reason
    }

    private enum CodingKeys: String, CodingKey {
        case node
        case debtScore = "debt_score"
        case reason
    }
}

public struct SearchFilters: Codable, Sendable, Equatable {
    public var nodeType: NodeType?
    public var lifecycleState: LifecycleState?
    public var masteryState: MasteryState?
    public var domainTag: String?
    public var limit: Int?

    public init(
        nodeType: NodeType? = nil,
        lifecycleState: LifecycleState? = nil,
        masteryState: MasteryState? = nil,
        domainTag: String? = nil,
        limit: Int? = 25
    ) {
        self.nodeType = nodeType
        self.lifecycleState = lifecycleState
        self.masteryState = masteryState
        self.domainTag = domainTag
        self.limit = limit
    }

    private enum CodingKeys: String, CodingKey {
        case nodeType = "node_type"
        case lifecycleState = "lifecycle_state"
        case masteryState = "mastery_state"
        case domainTag = "domain_tag"
        case limit
    }
}

public struct VaultSyncStats: Codable, Sendable, Equatable {
    public var scannedFiles: Int
    public var indexedNodes: Int
    public var updatedNodes: Int
    public var edgesSynced: Int
    public var errors: [String]

    public init(scannedFiles: Int, indexedNodes: Int, updatedNodes: Int, edgesSynced: Int, errors: [String] = []) {
        self.scannedFiles = scannedFiles
        self.indexedNodes = indexedNodes
        self.updatedNodes = updatedNodes
        self.edgesSynced = edgesSynced
        self.errors = errors
    }

    private enum CodingKeys: String, CodingKey {
        case scannedFiles = "scanned_files"
        case indexedNodes = "indexed_nodes"
        case updatedNodes = "updated_nodes"
        case edgesSynced = "edges_synced"
        case errors
    }
}

public struct ForgetStats: Codable, Sendable, Equatable {
    public var observationsDeleted: Int
    public var orphanRadarDeleted: Int

    public init(observationsDeleted: Int, orphanRadarDeleted: Int) {
        self.observationsDeleted = observationsDeleted
        self.orphanRadarDeleted = orphanRadarDeleted
    }

    private enum CodingKeys: String, CodingKey {
        case observationsDeleted = "observations_deleted"
        case orphanRadarDeleted = "orphan_radar_deleted"
    }
}

public struct GraphStats: Codable, Sendable, Equatable {
    public var totalNodes: Int
    public var promotedNodes: Int
    public var frontierNodes: Int
    public var radarNodes: Int
    public var masteredNodes: Int
    public var totalEdges: Int
    public var totalSessions: Int
    public var totalObservations: Int
    public var monthlySpendUsd: Double
    public var monthlyBudgetUsd: Double

    public init(
        totalNodes: Int,
        promotedNodes: Int,
        frontierNodes: Int,
        radarNodes: Int,
        masteredNodes: Int,
        totalEdges: Int,
        totalSessions: Int,
        totalObservations: Int,
        monthlySpendUsd: Double,
        monthlyBudgetUsd: Double
    ) {
        self.totalNodes = totalNodes
        self.promotedNodes = promotedNodes
        self.frontierNodes = frontierNodes
        self.radarNodes = radarNodes
        self.masteredNodes = masteredNodes
        self.totalEdges = totalEdges
        self.totalSessions = totalSessions
        self.totalObservations = totalObservations
        self.monthlySpendUsd = monthlySpendUsd
        self.monthlyBudgetUsd = monthlyBudgetUsd
    }

    private enum CodingKeys: String, CodingKey {
        case totalNodes = "total_nodes"
        case promotedNodes = "promoted_nodes"
        case frontierNodes = "frontier_nodes"
        case radarNodes = "radar_nodes"
        case masteredNodes = "mastered_nodes"
        case totalEdges = "total_edges"
        case totalSessions = "total_sessions"
        case totalObservations = "total_observations"
        case monthlySpendUsd = "monthly_spend_usd"
        case monthlyBudgetUsd = "monthly_budget_usd"
    }
}

public struct FullGraphSnapshot: Codable, Sendable, Equatable {
    public var stats: GraphStats
    public var nodes: [NodeRecord]
    public var edges: [EdgeRecord]
    public var sessions: [WorkSessionRecord]

    public init(stats: GraphStats, nodes: [NodeRecord], edges: [EdgeRecord], sessions: [WorkSessionRecord]) {
        self.stats = stats
        self.nodes = nodes
        self.edges = edges
        self.sessions = sessions
    }

    private enum CodingKeys: String, CodingKey {
        case stats
        case nodes
        case edges
        case sessions
    }
}

public struct PulseWindow: Codable, Sendable, Equatable, Identifiable {
    public var bundleId: String
    public var appName: String
    public var windowTitle: String
    public var role: AttentionRole
    public var captureTier: CaptureTier
    public var sourceLocator: String?
    public var id: String { bundleId + "\u{1f}" + windowTitle }

    public init(
        bundleId: String,
        appName: String,
        windowTitle: String,
        role: AttentionRole,
        captureTier: CaptureTier,
        sourceLocator: String? = nil
    ) {
        self.bundleId = bundleId
        self.appName = appName
        self.windowTitle = windowTitle
        self.role = role
        self.captureTier = captureTier
        self.sourceLocator = sourceLocator
    }

    private enum CodingKeys: String, CodingKey {
        case bundleId = "bundle_id"
        case appName = "app_name"
        case windowTitle = "window_title"
        case role
        case captureTier = "capture_tier"
        case sourceLocator = "source_locator"
    }
}

public struct SessionPulse: Codable, Sendable, Equatable {
    public var presence: CapturePresence
    public var session: WorkSessionRecord?
    public var focusedWindow: PulseWindow?
    public var coActiveWindows: [PulseWindow]
    public var liveConcepts: [NodeRecord]
    public var blockedReason: String?
    public var selectedText: String?

    public init(
        presence: CapturePresence,
        session: WorkSessionRecord? = nil,
        focusedWindow: PulseWindow? = nil,
        coActiveWindows: [PulseWindow] = [],
        liveConcepts: [NodeRecord] = [],
        blockedReason: String? = nil,
        selectedText: String? = nil
    ) {
        self.presence = presence
        self.session = session
        self.focusedWindow = focusedWindow
        self.coActiveWindows = coActiveWindows
        self.liveConcepts = liveConcepts
        self.blockedReason = blockedReason
        self.selectedText = selectedText
    }

    private enum CodingKeys: String, CodingKey {
        case presence
        case session
        case focusedWindow = "focused_window"
        case coActiveWindows = "co_active_windows"
        case liveConcepts = "live_concepts"
        case blockedReason = "blocked_reason"
        case selectedText = "selected_text"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        presence = try container.decodeIfPresent(CapturePresence.self, forKey: .presence) ?? .offline
        session = try container.decodeIfPresent(WorkSessionRecord.self, forKey: .session)
        focusedWindow = try container.decodeIfPresent(PulseWindow.self, forKey: .focusedWindow)
        coActiveWindows = try container.decodeIfPresent([PulseWindow].self, forKey: .coActiveWindows) ?? []
        liveConcepts = try container.decodeIfPresent([NodeRecord].self, forKey: .liveConcepts) ?? []
        blockedReason = try container.decodeIfPresent(String.self, forKey: .blockedReason)
        selectedText = try container.decodeIfPresent(String.self, forKey: .selectedText)
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(presence, forKey: .presence)
        try container.encodeIfPresent(session, forKey: .session)
        try container.encodeIfPresent(focusedWindow, forKey: .focusedWindow)
        try container.encode(coActiveWindows, forKey: .coActiveWindows)
        try container.encode(liveConcepts, forKey: .liveConcepts)
        try container.encodeIfPresent(blockedReason, forKey: .blockedReason)
        try container.encodeIfPresent(selectedText, forKey: .selectedText)
    }
}

public struct CoreHealth: Codable, Sendable, Equatable {
    public var ok: Bool
    public var version: String
    public var engine: String

    public init(ok: Bool, version: String = "", engine: String = "") {
        self.ok = ok
        self.version = version
        self.engine = engine
    }

    private enum CodingKeys: String, CodingKey {
        case ok
        case version
        case engine
    }

    public init(from decoder: Decoder) throws {
        let keyed = try decoder.container(keyedBy: CodingKeys.self)
        ok = try keyed.decodeIfPresent(Bool.self, forKey: .ok) ?? true
        version = try keyed.decodeIfPresent(String.self, forKey: .version) ?? ""
        engine = try keyed.decodeIfPresent(String.self, forKey: .engine) ?? ""
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(ok, forKey: .ok)
        try container.encode(version, forKey: .version)
        try container.encode(engine, forKey: .engine)
    }
}

public struct ModelDownloadStatus: Codable, Sendable, Equatable {
    public var phase: ModelDownloadPhase
    public var modelName: String
    public var bytesDownloaded: Int64
    public var bytesTotal: Int64
    public var message: String?

    public init(
        phase: ModelDownloadPhase,
        modelName: String,
        bytesDownloaded: Int64 = 0,
        bytesTotal: Int64 = 0,
        message: String? = nil
    ) {
        self.phase = phase
        self.modelName = modelName
        self.bytesDownloaded = bytesDownloaded
        self.bytesTotal = bytesTotal
        self.message = message
    }

    private enum CodingKeys: String, CodingKey {
        case phase
        case modelName = "model_name"
        case bytesDownloaded = "bytes_downloaded"
        case bytesTotal = "bytes_total"
        case message
    }
}
