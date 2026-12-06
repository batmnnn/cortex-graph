import Foundation
#if canImport(Darwin)
import Darwin
#endif
import CortexBridge

enum StudioSection: String, CaseIterable, Identifiable, Hashable {
    case explorer
    case heatmap
    case holes
    case path
    case audit

    var id: String { rawValue }

    var title: String {
        switch self {
        case .explorer: return "Graph"
        case .heatmap: return "Mastery Heatmap"
        case .holes: return "Structural Holes"
        case .path: return "Prerequisite Path"
        case .audit: return "Outbound Audit"
        }
    }

    var symbol: String {
        switch self {
        case .explorer: return "point.3.connected.trianglepath.dotted"
        case .heatmap: return "square.grid.3x3.fill"
        case .holes: return "circle.hexagongrid"
        case .path: return "point.topleft.down.curvedto.point.bottomright.up"
        case .audit: return "doc.text.magnifyingglass"
        }
    }
}

enum RelationPreset: String, CaseIterable, Identifiable, Equatable {
    case all
    case prerequisites
    case vaultBridges
    case coOccurrence

    var id: String { rawValue }

    var title: String {
        switch self {
        case .all: return "All edges"
        case .prerequisites: return "Prerequisites"
        case .vaultBridges: return "Vault bridges"
        case .coOccurrence: return "Co-occurrence"
        }
    }

    var relations: Set<RelationType> {
        switch self {
        case .all: return Set(RelationType.allCases)
        case .prerequisites: return [.prerequisiteOf]
        case .vaultBridges: return [.prerequisiteOf, .bridgesVault]
        case .coOccurrence: return [.coOccurredWith]
        }
    }
}

enum AuditPane: String, CaseIterable, Identifiable, Hashable {
    case outbound
    case blocked

    var id: String { rawValue }

    var title: String {
        switch self {
        case .outbound: return "Cloud calls"
        case .blocked: return "Blocked captures"
        }
    }
}

struct StudioCanvasNode: Identifiable, Equatable {
    var id: String
    var title: String
    var x: Double
    var y: Double
    var radius: Double
    var fill: UInt32
    var ring: UInt32
    var selected: Bool
    var label: Bool
}

struct StudioCanvasEdge: Identifiable, Equatable {
    var id: String
    var x1: Double
    var y1: Double
    var x2: Double
    var y2: Double
    var color: UInt32
    var curved: Bool
}

enum StudioFormat {
    static func time(_ ms: Int64) -> String {
        Date(timeIntervalSince1970: TimeInterval(ms) / 1000)
            .formatted(date: .abbreviated, time: .shortened)
    }

    static func money(_ value: Double) -> String {
        if abs(value) < 0.01 && value != 0 {
            return String(format: "$%.4f", value)
        }
        return String(format: "$%.2f", value)
    }

    static func pig(_ value: Double) -> String {
        String(format: "%.2f", value)
    }

    static func prettyJSON(_ raw: String) -> String {
        guard let data = raw.data(using: .utf8),
              let object = try? JSONSerialization.jsonObject(with: data),
              JSONSerialization.isValidJSONObject(object),
              let pretty = try? JSONSerialization.data(withJSONObject: object, options: [.prettyPrinted, .sortedKeys]),
              let text = String(data: pretty, encoding: .utf8) else {
            return raw
        }
        return text
    }
}

enum StudioColor {
    static func mastery(_ state: MasteryState) -> UInt32 {
        switch state {
        case .unseen: return 0x3C433C
        case .encountered: return 0x8C6A2E
        case .learning: return 0xB87A28
        case .applied: return 0x6E9A45
        case .mastered: return 0x3FBF7A
        case .fading: return 0xA15A54
        }
    }

    static func lifecycle(_ state: LifecycleState) -> UInt32 {
        switch state {
        case .radar: return 0x6E756C
        case .frontier: return 0xE6B15A
        case .promoted: return 0x9BE7C4
        case .archived: return 0x5C615C
        case .suppressed: return 0xE07A72
        }
    }

    static func relation(_ type: RelationType) -> UInt32 {
        switch type {
        case .prerequisiteOf: return 0xE6B15A
        case .bridgesVault: return 0x9BE7C4
        case .coOccurredWith: return 0x6E756C
        default: return 0x8FB7E8
        }
    }
}

@MainActor
final class GraphStudioModel: ObservableObject {
    let client: CortexCoreClient

    @Published var section: StudioSection = .explorer
    @Published var layoutMode: LayoutMode = .force
    @Published var relationPreset: RelationPreset? = .all
    @Published var relations: Set<RelationType> = Set(RelationType.allCases)
    @Published var nodeTypes: Set<NodeType> = Set(NodeType.allCases)
    @Published var mastery: Set<MasteryState> = Set(MasteryState.allCases)
    @Published var domain: String?
    @Published var sessionID: String?
    @Published var searchText = ""
    @Published var pathQuery = ""
    @Published var auditQuery = ""
    @Published var auditPane: AuditPane = .outbound
    @Published var snapshot: FullGraphSnapshot?
    @Published var positions: [String: GraphPoint] = [:]
    @Published var selectedID: String?
    @Published var neighborhood: GraphNeighborhood?
    @Published var holes: [BridgeOpportunity] = []
    @Published var debt: [KnowledgeDebtItem] = []
    @Published var path: [NodeRecord] = []
    @Published var pathTargetID: String?
    @Published var audit: [AuditEntryRecord] = []
    @Published var blocked: [BlockedCaptureRecord] = []
    @Published var blockedUnavailable = false
    @Published var selectedAuditID: String?
    @Published var banner: String?
    @Published var isLoading = false
    @Published var coreOnline = false

    private var pins: [String: GraphPoint] = [:]
    private var layoutToken = 0
    private var didLoad = false
    private var searchTask: Task<Void, Never>?

    init(client: CortexCoreClient) {
        self.client = client
    }

    var relationMenuTitle: String {
        relationPreset?.title ?? "Custom edges"
    }

    var orderedSessions: [WorkSessionRecord] {
        (snapshot?.sessions ?? []).sorted { $0.startedAt < $1.startedAt }
    }

    var selectedSession: WorkSessionRecord? {
        guard let sessionID else { return nil }
        return orderedSessions.first { $0.sessionId == sessionID }
    }

    var scrubberPosition: Double {
        guard let sessionID, let index = orderedSessions.firstIndex(where: { $0.sessionId == sessionID }) else {
            return 0
        }
        return Double(index + 1)
    }

    var scrubberLabel: String {
        guard let session = selectedSession else { return "All sessions" }
        let topic = session.inferredTopic ?? "Session"
        return "\(topic) · \(StudioFormat.time(session.startedAt))"
    }

    var activeSessionLabel: String? {
        guard sessionID != nil else { return nil }
        return scrubberLabel
    }

    var domains: [String] {
        let tags = snapshot?.nodes.compactMap(\.domainTag) ?? []
        return Array(Set(tags)).sorted()
    }

    var selectedNode: NodeRecord? {
        guard let selectedID else { return nil }
        return snapshot?.nodes.first { $0.nodeId == selectedID }
    }

    var filteredNodes: [NodeRecord] {
        guard let snapshot else { return [] }
        let query = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        return snapshot.nodes.filter { node in
            nodeTypes.contains(node.nodeType)
                && mastery.contains(node.masteryState)
                && (domain == nil || node.domainTag == domain)
                && matches(node, session: selectedSession)
                && (query.isEmpty
                    || node.displayName.localizedCaseInsensitiveContains(query)
                    || node.canonicalKey.localizedCaseInsensitiveContains(query))
        }
    }

    var displayNodes: [NodeRecord] {
        var nodes = filteredNodes.sorted { lhs, rhs in
            let left = rank(lhs)
            let right = rank(rhs)
            if left != right { return left > right }
            if lhs.pigScore != rhs.pigScore { return lhs.pigScore > rhs.pigScore }
            return lhs.displayName < rhs.displayName
        }
        if nodes.count > 220 {
            var kept = Array(nodes.prefix(220))
            if let selectedID,
               let selected = nodes.first(where: { $0.nodeId == selectedID }),
               !kept.contains(where: { $0.nodeId == selectedID }) {
                kept.removeLast()
                kept.append(selected)
            }
            nodes = kept
        }
        return nodes
    }

    var displayEdges: [EdgeRecord] {
        guard let snapshot else { return [] }
        let ids = Set(displayNodes.map(\.nodeId))
        return snapshot.edges.filter { edge in
            relations.contains(edge.relationType)
                && ids.contains(edge.sourceNodeId)
                && ids.contains(edge.targetNodeId)
        }
    }

    var neighborIDs: Set<String> {
        guard let selectedID else { return [] }
        var ids = Set<String>()
        for edge in displayEdges {
            if edge.sourceNodeId == selectedID { ids.insert(edge.targetNodeId) }
            if edge.targetNodeId == selectedID { ids.insert(edge.sourceNodeId) }
        }
        return ids
    }

    var canvasNodes: [StudioCanvasNode] {
        let nodes = displayNodes
        let neighbors = neighborIDs
        let labelAll = nodes.count <= 36
        return nodes.compactMap { node in
            guard let point = positions[node.nodeId] else { return nil }
            let selected = node.nodeId == selectedID
            let sightings = Double(node.sightingCount)
            let radius = 9.0 + min(11.0, (log(sightings + 1) / log(2.0)) * 2.2)
            return StudioCanvasNode(
                id: node.nodeId,
                title: node.displayName,
                x: point.x,
                y: point.y,
                radius: radius,
                fill: StudioColor.mastery(node.masteryState),
                ring: selected ? 0xF4F1EA : StudioColor.lifecycle(node.lifecycleState),
                selected: selected,
                label: selected || labelAll || neighbors.contains(node.nodeId)
            )
        }
    }

    var canvasEdges: [StudioCanvasEdge] {
        displayEdges.compactMap { edge in
            guard let source = positions[edge.sourceNodeId], let target = positions[edge.targetNodeId] else {
                return nil
            }
            return StudioCanvasEdge(
                id: edge.edgeId,
                x1: source.x,
                y1: source.y,
                x2: target.x,
                y2: target.y,
                color: StudioColor.relation(edge.relationType),
                curved: edge.relationType == .bridgesVault
            )
        }
    }

    var visibleAudit: [AuditEntryRecord] {
        let query = auditQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return audit }
        return audit.filter { entry in
            entry.provider.localizedCaseInsensitiveContains(query)
                || (entry.modelName?.localizedCaseInsensitiveContains(query) ?? false)
                || (entry.nodeId?.localizedCaseInsensitiveContains(query) ?? false)
                || entry.payloadJson.localizedCaseInsensitiveContains(query)
        }
    }

    var selectedAudit: AuditEntryRecord? {
        guard let selectedAuditID else { return visibleAudit.first }
        return audit.first { $0.auditId == selectedAuditID } ?? visibleAudit.first
    }

    var pathSuggestions: [NodeRecord] {
        let query = pathQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        let pool = filteredNodes.isEmpty ? (snapshot?.nodes ?? []) : filteredNodes
        let matched: [NodeRecord]
        if query.isEmpty {
            matched = pool
        } else {
            matched = pool.filter {
                $0.displayName.localizedCaseInsensitiveContains(query)
                    || $0.canonicalKey.localizedCaseInsensitiveContains(query)
            }
        }
        return Array(matched.sorted { $0.pigScore > $1.pigScore }.prefix(6))
    }

    func loadIfNeeded() async {
        guard !didLoad else { return }
        didLoad = true
        await refresh()
    }

    func refresh() async {
        isLoading = snapshot == nil
        defer { isLoading = false }
        do {
            snapshot = try await client.fullGraphSnapshot(nodeLimit: 250)
            coreOnline = true
        } catch {
            coreOnline = false
            banner = error.localizedDescription
        }
        if let found = try? await client.structuralHoles(limit: 12) {
            holes = found
        }
        if let found = try? await client.knowledgeDebt(limit: 12) {
            debt = found
        }
        if let found = try? await client.listOutboundAudit(limit: 80, offset: 0) {
            audit = found
            if selectedAuditID == nil {
                selectedAuditID = found.first?.auditId
            }
        }
        do {
            blocked = try await client.listBlockedCaptures(limit: 40)
            blockedUnavailable = false
        } catch let error as CortexCoreError where error.isMethodNotFound {
            blockedUnavailable = true
        } catch {
            blockedUnavailable = true
        }
        scheduleLayout(resetPins: true)
    }

    func noteSearchChanged() {
        searchTask?.cancel()
        searchTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 160_000_000)
            guard !Task.isCancelled else { return }
            self?.scheduleLayout(resetPins: true)
        }
    }

    func submitSearch() async {
        searchTask?.cancel()
        let query = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else {
            scheduleLayout(resetPins: true)
            return
        }
        do {
            let found = try await client.searchKgb(query: query, filters: SearchFilters(limit: 30))
            merge(found)
            scheduleLayout(resetPins: true)
        } catch {
            banner = error.localizedDescription
            scheduleLayout(resetPins: true)
        }
    }

    func setLayout(_ mode: LayoutMode) {
        layoutMode = mode
        scheduleLayout(resetPins: false)
    }

    func apply(_ preset: RelationPreset) {
        relationPreset = preset
        relations = preset.relations
        scheduleLayout(resetPins: true)
    }

    func toggleRelation(_ relation: RelationType) {
        if relations.contains(relation) {
            relations.remove(relation)
        } else {
            relations.insert(relation)
        }
        relationPreset = RelationPreset.allCases.first { $0.relations == relations }
        scheduleLayout(resetPins: true)
    }

    func toggleType(_ type: NodeType) {
        if nodeTypes.contains(type) {
            nodeTypes.remove(type)
        } else {
            nodeTypes.insert(type)
        }
        scheduleLayout(resetPins: true)
    }

    func resetTypes() {
        nodeTypes = Set(NodeType.allCases)
        scheduleLayout(resetPins: true)
    }

    func toggleMastery(_ state: MasteryState) {
        if mastery.contains(state) {
            mastery.remove(state)
        } else {
            mastery.insert(state)
        }
        scheduleLayout(resetPins: true)
    }

    func resetMastery() {
        mastery = Set(MasteryState.allCases)
        scheduleLayout(resetPins: true)
    }

    func setDomain(_ tag: String?) {
        domain = tag
        scheduleLayout(resetPins: true)
    }

    func setScrubber(_ raw: Double) {
        let index = Int(raw.rounded())
        let next: String?
        if index <= 0 || orderedSessions.isEmpty {
            next = nil
        } else {
            let clamped = min(index - 1, orderedSessions.count - 1)
            next = orderedSessions[clamped].sessionId
        }
        guard next != sessionID else { return }
        sessionID = next
        scheduleLayout(resetPins: true)
    }

    func clearSession() {
        guard sessionID != nil else { return }
        sessionID = nil
        scheduleLayout(resetPins: true)
    }

    func select(_ id: String) async {
        selectedID = id
        if layoutMode == .radial {
            scheduleLayout(resetPins: false)
        }
        do {
            neighborhood = try await client.neighborhood(nodeId: id, depth: 1)
        } catch {
            neighborhood = nil
        }
    }

    func moveNode(id: String, x: Double, y: Double) {
        let point = GraphPoint(x: x, y: y)
        pins[id] = point
        positions[id] = point
    }

    func focusExplorer(_ node: NodeRecord) async {
        section = .explorer
        merge([node])
        if !nodeTypes.contains(node.nodeType) { nodeTypes.insert(node.nodeType) }
        if !mastery.contains(node.masteryState) { mastery.insert(node.masteryState) }
        await select(node.nodeId)
        scheduleLayout(resetPins: false)
    }

    func focusPath(for node: NodeRecord) async {
        section = .path
        pathQuery = node.displayName
        await buildPath(targetID: node.nodeId)
    }

    func promoteSelected() async {
        guard let id = selectedID else { return }
        do {
            let written = try await client.promoteNode(nodeId: id, triggerEnrichment: true)
            banner = "Promoted · \(written)"
            await refresh()
            await select(id)
        } catch {
            banner = error.localizedDescription
        }
    }

    func masterSelected() async {
        guard let id = selectedID else { return }
        do {
            try await client.markMastered(nodeId: id)
            banner = "Marked mastered"
            await refresh()
            await select(id)
        } catch {
            banner = error.localizedDescription
        }
    }

    func dismissSelected() async {
        guard let id = selectedID else { return }
        do {
            try await client.dismissNode(nodeId: id)
            banner = "Dismissed"
            await refresh()
        } catch {
            banner = error.localizedDescription
        }
    }

    func refreshSelectedSynthesis() async {
        guard let id = selectedID else { return }
        do {
            let text = try await client.refreshSynthesis(nodeId: id)
            banner = text.isEmpty ? "Synthesis refreshed." : text
            await refresh()
            await select(id)
        } catch let error as CortexCoreError where error.isMethodNotFound {
            banner = "The core does not refresh synthesis yet."
        } catch {
            banner = error.localizedDescription
        }
    }

    func openSelected(vaultPath: String?) {
        guard let node = selectedNode else { return }
        guard let relative = node.vaultRelPath, !relative.isEmpty else {
            banner = "Not in the vault yet."
            return
        }
        if !ObsidianDeepLink.openInObsidian(vaultPath: vaultPath, relativeFile: relative) {
            banner = "Couldn't open Obsidian."
        }
    }

    func split(_ alias: NodeAliasRecord) async {
        do {
            let node = try await client.splitMergedAlias(aliasId: alias.aliasId)
            banner = "Split \(alias.aliasDisplay) into its own node."
            await refresh()
            await select(node.nodeId)
        } catch {
            banner = error.localizedDescription
        }
    }

    func buildPath(targetID: String) async {
        pathTargetID = targetID
        do {
            path = try await client.findLearningPath(targetNodeId: targetID)
            if path.isEmpty {
                banner = "No prerequisite path from what you already know."
            }
        } catch {
            path = []
            banner = error.localizedDescription
        }
    }

    func searchPathTarget() async {
        let query = pathQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return }
        if let local = (snapshot?.nodes ?? []).first(where: {
            $0.displayName.localizedCaseInsensitiveContains(query) || $0.canonicalKey.localizedCaseInsensitiveContains(query)
        }) {
            await buildPath(targetID: local.nodeId)
            return
        }
        do {
            path = try await client.findLearningPath(matching: query)
            pathTargetID = path.last?.nodeId
            if path.isEmpty {
                banner = "No prerequisite path for \(query)."
            }
        } catch {
            banner = error.localizedDescription
        }
    }

    func exportSession() async {
        let id = sessionID ?? snapshot?.sessions.max(by: { $0.startedAt < $1.startedAt })?.sessionId
        guard let id else {
            banner = "No session to export."
            return
        }
        do {
            let path = try await client.exportSessionCanvas(sessionId: id)
            banner = "Wrote \(path)"
        } catch let error as CortexCoreError where error.isMethodNotFound {
            banner = "The core does not export canvases yet."
        } catch {
            banner = error.localizedDescription
        }
    }

    func exportPath() async {
        guard let target = pathTargetID ?? path.last?.nodeId else {
            banner = "Build a path first."
            return
        }
        do {
            let written = try await client.exportLearningCanvas(targetNodeId: target)
            banner = "Wrote \(written)"
        } catch let error as CortexCoreError where error.isMethodNotFound {
            banner = "The core does not export path canvases yet."
        } catch {
            banner = error.localizedDescription
        }
    }

    func scheduleLayout(resetPins: Bool) {
        if resetPins { pins.removeAll() }
        layoutToken &+= 1
        let token = layoutToken
        let nodes = displayNodes
        let edges = displayEdges
        let mode = layoutMode
        let center = selectedID
        let kept = pins
        let ids = nodes.map(\.nodeId)
        var indexByID: [String: Int] = [:]
        for (index, id) in ids.enumerated() {
            indexByID[id] = index
        }
        let links: [GraphLayoutEngine.Link] = edges.compactMap { edge in
            guard let source = indexByID[edge.sourceNodeId], let target = indexByID[edge.targetNodeId] else {
                return nil
            }
            return GraphLayoutEngine.Link(source: source, target: target)
        }
        Task {
            let computed = await Task.detached(priority: .userInitiated) {
                GraphLayoutEngine.layout(ids: ids, links: links, mode: mode, centerID: center)
            }.value
            guard token == self.layoutToken else { return }
            var merged = computed
            for (id, point) in kept where merged[id] != nil {
                merged[id] = point
            }
            positions = merged
        }
    }

    private func merge(_ nodes: [NodeRecord]) {
        guard var current = snapshot else { return }
        var byID: [String: NodeRecord] = [:]
        for node in current.nodes {
            byID[node.nodeId] = node
        }
        for node in nodes {
            byID[node.nodeId] = node
        }
        current.nodes = Array(byID.values)
        snapshot = current
    }

    private func matches(_ node: NodeRecord, session: WorkSessionRecord?) -> Bool {
        guard let session else { return true }
        let end = session.endedAt ?? Int64(Date().timeIntervalSince1970 * 1000)
        return node.lastSeenAt >= session.startedAt && node.lastSeenAt <= end
    }

    private func rank(_ node: NodeRecord) -> Int {
        switch node.lifecycleState {
        case .promoted: return 3
        case .frontier: return 2
        case .radar: return 1
        case .archived, .suppressed: return 0
        }
    }
}
