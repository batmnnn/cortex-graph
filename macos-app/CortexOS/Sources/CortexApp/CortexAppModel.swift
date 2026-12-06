import Foundation
import CortexBridge
import CortexHUD

enum PrivacyConfirm: Equatable {
    case forget15m
    case forgetToday
    case purgeApp
    case purgeDomain
}

@MainActor
final class CortexAppModel: ObservableObject {
    let client: CortexCoreClient
    let bookmarks: VaultBookmarkStore
    let hud: AmbientHUDController

    @Published var preferences: CortexPreferences
    @Published var pulse: SessionPulse?
    @Published var frontier: [NodeRecord] = []
    @Published var stats: GraphStats?
    @Published var coreOnline = false
    @Published var coreVersion = ""
    @Published var transport: CortexTransport = .none
    @Published var notice: String?
    @Published var confirm: PrivacyConfirm?

    private var booted = false
    private var wantsOnboarding = false
    private var refreshLoop: Task<Void, Never>?
    private var noticeTask: Task<Void, Never>?
    private var persistTask: Task<Void, Never>?
    private var openOnboarding: (@MainActor () -> Void)?
    private var openStudioWindow: (@MainActor () -> Void)?
    private var openSettingsWindow: (@MainActor () -> Void)?

    init() {
        let client = CortexCoreClient()
        self.client = client
        self.hud = AmbientHUDController(client: client)
        self.bookmarks = VaultBookmarkStore()
        self.preferences = PreferencesStore.load()
    }

    var menuPresence: CapturePresence {
        if preferences.isPaused() { return .paused }
        if !coreOnline { return .offline }
        return pulse?.presence ?? .offline
    }

    var windowStatusLine: String {
        if preferences.isPaused() {
            if let ms = preferences.pausedUntilEpochMs {
                let when = Date(timeIntervalSince1970: TimeInterval(ms) / 1000)
                return "Paused until \(when.formatted(date: .abbreviated, time: .shortened))"
            }
            return "Paused"
        }
        guard coreOnline, let pulse else {
            return coreOnline ? "Waiting for a window" : "Core offline"
        }
        if pulse.presence == .blockedApp {
            return "Blocked: \(pulse.focusedWindow?.appName ?? "this app")"
        }
        if let reason = pulse.blockedReason, !reason.isEmpty {
            return "Blocked: \(reason)"
        }
        if let window = pulse.focusedWindow {
            return "Observing: \(window.appName) · \(window.captureTier.displayTitle)"
        }
        return pulse.presence.displayTitle
    }

    var sessionPulseLine: String {
        guard let pulse else { return "No active session" }
        var names: [String] = []
        if let focused = pulse.focusedWindow?.appName {
            names.append(focused)
        }
        for window in pulse.coActiveWindows where !names.contains(window.appName) {
            names.append(window.appName)
        }
        let apps = names.joined(separator: " + ")
        if let topic = pulse.session?.inferredTopic, !topic.isEmpty {
            return apps.isEmpty ? topic : "\(topic) · \(apps)"
        }
        return apps.isEmpty ? "No active session" : apps
    }

    var statsLine: String {
        guard let stats else { return "Graph stats unavailable" }
        return "\(stats.totalNodes) nodes · \(stats.totalEdges) typed edges"
    }

    var spendFraction: Double {
        let budget = stats?.monthlyBudgetUsd ?? preferences.monthlyBudgetUsd
        guard budget > 0 else { return 0 }
        return (stats?.monthlySpendUsd ?? 0) / budget
    }

    var spendLine: String {
        let budget = stats?.monthlyBudgetUsd ?? preferences.monthlyBudgetUsd
        let spent = stats?.monthlySpendUsd ?? 0
        return "\(Self.money(spent)) / \(Self.money(budget))"
    }

    var currentAppName: String? {
        pulse?.focusedWindow?.appName
    }

    var currentDomain: String? {
        guard let locator = pulse?.focusedWindow?.sourceLocator else { return nil }
        guard let host = URL(string: locator)?.host, !host.isEmpty else { return nil }
        return host
    }

    func installOpeners(
        onboarding: @escaping @MainActor () -> Void,
        studio: @escaping @MainActor () -> Void,
        settings: @escaping @MainActor () -> Void
    ) {
        openOnboarding = onboarding
        openStudioWindow = studio
        openSettingsWindow = settings
        if wantsOnboarding {
            wantsOnboarding = false
            onboarding()
        }
    }

    func openStudio() {
        openStudioWindow?()
    }

    func openSettings() {
        openSettingsWindow?()
    }

    func boot() async {
        guard !booted else { return }
        booted = true
        _ = bookmarks.restoreAccess()
        if preferences.vaultDisplayPath == nil {
            preferences.vaultDisplayPath = bookmarks.vaultURL?.path
        }
        hud.vaultPathProvider = { [weak self] in
            self?.preferences.vaultDisplayPath
        }
        hud.highlightProvider = { [weak self] in
            let text = self?.pulse?.selectedText?.trimmingCharacters(in: .whitespacesAndNewlines)
            if text?.isEmpty == false {
                return text
            }
            return nil
        }
        hud.onPanicPause = { [weak self] in
            Task { await self?.pauseUntilTomorrow() }
        }
        hud.start()
        await CortexHostRegistry.shared.start(client: client, preferences: preferences)
        if !preferences.onboardingComplete {
            if let openOnboarding {
                openOnboarding()
            } else {
                wantsOnboarding = true
            }
        }
        await refresh()
        refreshLoop = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 4_000_000_000)
                await self?.refresh()
            }
        }
    }

    func refresh() async {
        do {
            let health = try await client.ping()
            coreOnline = health.ok
            coreVersion = health.version
            transport = await client.lastTransport
            stats = try? await client.graphStats()
            pulse = try? await client.activeSessionPulse()
            if let queue = try? await client.frontierQueue(limit: 5) {
                frontier = queue
            }
        } catch {
            coreOnline = false
            transport = await client.lastTransport
        }
    }

    func connectVault() async {
        do {
            guard let url = try bookmarks.chooseVault() else { return }
            preferences.vaultDisplayPath = url.path
            await persist()
            Task {
                _ = try? await client.syncObsidianVaultFull()
            }
            showNotice(bookmarks.looksLikeVault(url)
                ? "Obsidian vault connected."
                : "Folder connected. No .obsidian directory yet.")
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func pause(minutes: Int) async {
        let until = Date().addingTimeInterval(TimeInterval(minutes * 60))
        let label = minutes >= 60 ? "Paused for 1 hour" : "Paused for 15 minutes"
        await setPause(until: until, notice: label)
    }

    func pauseUntilTomorrow() async {
        let start = Calendar.current.startOfDay(for: Date())
        let tomorrow = Calendar.current.date(byAdding: .day, value: 1, to: start) ?? Date().addingTimeInterval(86_400)
        await setPause(until: tomorrow, notice: "Paused until tomorrow")
    }

    func resumeCapture() async {
        preferences.pausedUntilEpochMs = nil
        await persist()
        do {
            try await client.setPause(untilEpochMs: nil)
            showNotice("Capture resumed")
        } catch {
            showNotice("Resumed on this Mac. The core did not acknowledge it.")
        }
        await refresh()
    }

    func neverCaptureCurrentApp() async {
        guard let window = pulse?.focusedWindow else {
            showNotice("No active window.")
            return
        }
        if !preferences.customBlockedBundleIds.contains(window.bundleId) {
            preferences.customBlockedBundleIds.append(window.bundleId)
        }
        await persist()
        do {
            try await client.neverCapture(bundleId: window.bundleId, domain: nil)
            showNotice("Never capture \(window.appName)")
        } catch {
            showNotice("Saved locally. The core did not acknowledge it.")
        }
    }

    func neverCaptureCurrentDomain() async {
        guard let domain = currentDomain else {
            showNotice("This window has no domain.")
            return
        }
        if !preferences.customBlockedDomains.contains(domain) {
            preferences.customBlockedDomains.append(domain)
        }
        await persist()
        do {
            try await client.neverCapture(bundleId: nil, domain: domain)
            showNotice("Never capture \(domain)")
        } catch {
            showNotice("Saved locally. The core did not acknowledge it.")
        }
    }

    func performConfirmedPrivacyAction() async {
        guard let confirm else { return }
        let action = confirm
        self.confirm = nil
        switch action {
        case .forget15m:
            await forget(since: Date().addingTimeInterval(-15 * 60))
        case .forgetToday:
            await forget(since: Calendar.current.startOfDay(for: Date()))
        case .purgeApp:
            if let id = pulse?.focusedWindow?.bundleId {
                await purge(id)
            }
        case .purgeDomain:
            if let domain = currentDomain {
                await purge(domain)
            }
        }
    }

    func promote(_ node: NodeRecord) async {
        do {
            let written = try await client.promoteNode(nodeId: node.nodeId, triggerEnrichment: true)
            showNotice("Promoted · \(written)")
            await refresh()
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func markKnown(_ node: NodeRecord) async {
        do {
            try await client.markMastered(nodeId: node.nodeId)
            showNotice("Marked \(node.displayName) mastered")
            await refresh()
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func dismiss(_ node: NodeRecord) async {
        do {
            try await client.dismissNode(nodeId: node.nodeId)
            frontier.removeAll { $0.nodeId == node.nodeId }
            showNotice("Dismissed \(node.displayName)")
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func finishOnboarding() async {
        preferences.onboardingComplete = true
        preferences.onboardingStep = 3
        preferences.rebuildDenylist()
        await persist()
    }

    func schedulePersist() {
        persistTask?.cancel()
        persistTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 350_000_000)
            guard !Task.isCancelled else { return }
            await self?.persist()
        }
    }

    func persist() async {
        if preferences.monthlyBudgetUsd < 0 { preferences.monthlyBudgetUsd = 0 }
        if preferences.dailyPromotionCap < 1 { preferences.dailyPromotionCap = 1 }
        if preferences.dailyPromotionCap > 40 { preferences.dailyPromotionCap = 40 }
        preferences.rebuildDenylist()
        do {
            try PreferencesStore.save(preferences)
        } catch {
            showNotice(error.localizedDescription)
        }
        await CortexHostRegistry.shared.preferencesDidChange(preferences)
        _ = try? await client.updatePreferences(preferences)
    }

    private func setPause(until: Date, notice text: String) async {
        preferences.pausedUntilEpochMs = Int64(until.timeIntervalSince1970 * 1000)
        await persist()
        do {
            try await client.setPause(untilEpochMs: preferences.pausedUntilEpochMs)
            showNotice(text)
        } catch {
            showNotice("\(text). The core did not acknowledge it.")
        }
    }

    private func forget(since: Date) async {
        let ms = Int64(since.timeIntervalSince1970 * 1000)
        do {
            let stats = try await client.forgetSince(sinceEpochMs: ms)
            showNotice("Removed \(stats.observationsDeleted) observations.")
            await refresh()
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    private func purge(_ identifier: String) async {
        do {
            let stats = try await client.forgetDomainOrApp(identifier: identifier)
            showNotice("Purged \(stats.observationsDeleted) observations.")
            await refresh()
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    private func showNotice(_ text: String) {
        notice = text
        noticeTask?.cancel()
        noticeTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 3_500_000_000)
            guard !Task.isCancelled else { return }
            self?.notice = nil
        }
    }

    private static func money(_ value: Double) -> String {
        String(format: "$%.2f", value)
    }
}
