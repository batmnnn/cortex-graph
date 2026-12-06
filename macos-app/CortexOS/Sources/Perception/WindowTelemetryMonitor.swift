import AppKit
import CoreGraphics
import CortexBridge
import Foundation

// MARK: - Shared capture vocabulary
//
// `AttentionRole` and `CaptureTier` come from CortexBridge so the app target
// has one ontology. Perception-only events stay local.

public enum CapturePauseReason: String, Sendable, Codable, Equatable, Hashable {
    case idle
    case displaySleep
    case systemSleep
}

public enum ObservationReason: String, Sendable, Codable, Equatable, Hashable {
    case started
    case focusChanged
    case spaceChanged
    case settled
    case dwellHeartbeat
    case idlePaused
    case displaySlept
    case systemSlept
    case resumed
}

/// Global Quartz window bounds. Origin is the top-left of the primary display.
public struct WindowBounds: Sendable, Codable, Equatable, Hashable {
    public var x: Double
    public var y: Double
    public var width: Double
    public var height: Double

    public init(x: Double, y: Double, width: Double, height: Double) {
        self.x = x
        self.y = y
        self.width = width
        self.height = height
    }

    public init(_ rect: CGRect) {
        self.init(x: Double(rect.origin.x), y: Double(rect.origin.y), width: Double(rect.width), height: Double(rect.height))
    }

    public var cgRect: CGRect {
        CGRect(x: x, y: y, width: width, height: height)
    }

    public var area: Double { max(0, width) * max(0, height) }

    /// AX positions use Cocoa's bottom-left origin. `primaryHeight` is the
    /// height of the screen that contains Cocoa's (0, 0).
    public func cocoaRect(primaryHeight: Double) -> WindowBounds {
        WindowBounds(x: x, y: primaryHeight - y - height, width: width, height: height)
    }
}

public struct TrackedWindow: Sendable, Codable, Equatable, Hashable {
    public let windowID: UInt32
    public let pid: Int32
    public let bundleIdentifier: String
    public let appName: String
    public let title: String
    public let displayID: UInt32
    public let bounds: WindowBounds
    public let role: AttentionRole
    public let isPrivateWindow: Bool

    public init(
        windowID: UInt32,
        pid: Int32,
        bundleIdentifier: String,
        appName: String,
        title: String,
        displayID: UInt32,
        bounds: WindowBounds,
        role: AttentionRole,
        isPrivateWindow: Bool
    ) {
        self.windowID = windowID
        self.pid = pid
        self.bundleIdentifier = bundleIdentifier
        self.appName = appName
        self.title = title
        self.displayID = displayID
        self.bounds = bounds
        self.role = role
        self.isPrivateWindow = isPrivateWindow
    }

    /// Identity used by the tab ping-pong detector. Title is included so tab
    /// switches inside one window ID still count as A ↔ B.
    public var focusKey: String {
        "\(bundleIdentifier)\u{1e}\(windowID)\u{1e}\(title)"
    }
}

public enum PrivacyDenyList {
    public static let passwordAndVaultBundleIDs: Set<String> = [
        "com.1password.1password",
        "com.agilebits.onepassword7",
        "com.agilebits.onepassword4",
        "com.lastpass.lastpassmacdesktop",
        "com.lastpass.lastpass",
        "com.bitwarden.desktop",
        "com.dashlane.dashlanephonefinal",
        "org.keepassxc.keepassxc",
        "com.apple.keychainaccess",
        "com.apple.passwords",
    ]

    public static let directMessageBundleIDs: Set<String> = [
        "com.apple.mobilesms",
        "com.apple.ichat",
        "net.whatsapp.whatsapp",
        "net.whatsapp.whatsapp.mac",
        "org.whispersystems.signal-desktop",
        "ru.keepcoder.telegram",
        "org.telegram.desktop",
        "com.tdesktop.telegram",
    ]

    public static let systemChromeBundleIDs: Set<String> = [
        "com.apple.dock",
        "com.apple.controlcenter",
        "com.apple.notificationcenterui",
        "com.apple.systemuiserver",
        "com.apple.windowmanager",
        "com.apple.wallpaper",
        "com.apple.spotlight",
        "com.apple.screencaptureui",
        "com.apple.finder.desktop",
    ]

    public static var ocrDeniedBundleIDs: Set<String> {
        passwordAndVaultBundleIDs.union(directMessageBundleIDs)
    }

    public static func isHardDenied(_ bundleIdentifier: String) -> Bool {
        passwordAndVaultBundleIDs.contains(bundleIdentifier.lowercased())
    }

    public static func isDirectMessageApp(_ bundleIdentifier: String) -> Bool {
        directMessageBundleIDs.contains(bundleIdentifier.lowercased())
    }

    public static func redactsTitle(_ bundleIdentifier: String) -> Bool {
        isHardDenied(bundleIdentifier) || isDirectMessageApp(bundleIdentifier)
    }
}

public enum PrivateWindowHint {
    /// Strong private-browsing markers. Bare "private" is intentionally not a
    /// match so a page titled "Private Equity" is not aborted.
    public static func matchesMarker(_ text: String) -> Bool {
        let value = text.lowercased()
        if value.contains("incognito") || value.contains("inprivate") || value.contains("private browsing") {
            return true
        }
        if value.contains("(private)") || value.contains("[private]") {
            return true
        }
        if value.hasSuffix(" - private") || value.hasSuffix(" — private") || value.hasSuffix(" – private") {
            return true
        }
        return false
    }

    public static func isBrowser(bundleIdentifier: String, appName: String) -> Bool {
        let bundle = bundleIdentifier.lowercased()
        if browserBundles.contains(bundle) { return true }
        return browserNames.contains(appName.trimmingCharacters(in: .whitespacesAndNewlines).lowercased())
    }

    public static func isPrivate(title: String, bundleIdentifier: String, appName: String) -> Bool {
        guard isBrowser(bundleIdentifier: bundleIdentifier, appName: appName) else { return false }
        return matchesMarker(title)
    }

    private static let browserBundles: Set<String> = [
        "com.apple.safari",
        "com.google.chrome",
        "com.google.chrome.canary",
        "com.brave.browser",
        "org.mozilla.firefox",
        "org.mozilla.nightly",
        "company.thebrowser.browser",
    ]

    private static let browserNames: Set<String> = [
        "safari", "google chrome", "chrome", "google chrome canary",
        "brave browser", "brave", "firefox", "firefox developer edition", "arc",
    ]
}

/// Logistic dwell curve anchored to PRD §4.2:
/// < 3s → ≤ 0.10, ~15s → ~0.55, ≥ 60s → ≥ 0.85, clipped at 0.99.
public enum AttentionCurve {
    public static func score(activeDwellSeconds t: TimeInterval) -> Double {
        let k = 0.20
        let midpoint = 14.0
        let logistic = 1.0 / (1.0 + exp(-k * (t - midpoint)))
        if logistic.isNaN { return 0 }
        return min(0.99, max(0, logistic))
    }
}

public enum FrictionBonus {
    public static let highlight = 0.10
    public static let pingPong = 0.06
    public static let cap = 0.15

    public static func combined(highlighted: Bool, pingPong: Bool) -> Double {
        let raw = (highlighted ? highlight : 0) + (pingPong ? Self.pingPong : 0)
        return min(cap, raw)
    }
}

/// A ↔ B focus alternation. PIG adds `frictionBonus` when the two windows
/// also share domain terms (PRD §4.2).
public struct PingPongFriction: Sendable, Codable, Equatable {
    public let windowA: TrackedWindow
    public let windowB: TrackedWindow
    public let alternations: Int
    public let withinSeconds: TimeInterval
    public let frictionBonus: Double

    public init(windowA: TrackedWindow, windowB: TrackedWindow, alternations: Int, withinSeconds: TimeInterval, frictionBonus: Double) {
        self.windowA = windowA
        self.windowB = windowB
        self.alternations = alternations
        self.withinSeconds = withinSeconds
        self.frictionBonus = frictionBonus
    }
}

public struct ObservedWindowEvent: Sendable, Codable, Equatable {
    public let focused: TrackedWindow?
    public let coActive: [TrackedWindow]
    public let activeDwellSeconds: TimeInterval
    public let attentionScore: Double
    public let pingPong: PingPongFriction?
    public let switchCount: Int
    public let sessionSwitchCount: Int
    public let isSettled: Bool
    public let capturePaused: Bool
    public let pauseReason: CapturePauseReason?
    public let secondsSinceLastInput: TimeInterval
    public let reason: ObservationReason
    public let observedAt: Date

    public init(
        focused: TrackedWindow?,
        coActive: [TrackedWindow],
        activeDwellSeconds: TimeInterval,
        attentionScore: Double,
        pingPong: PingPongFriction?,
        switchCount: Int,
        sessionSwitchCount: Int,
        isSettled: Bool,
        capturePaused: Bool,
        pauseReason: CapturePauseReason?,
        secondsSinceLastInput: TimeInterval,
        reason: ObservationReason,
        observedAt: Date
    ) {
        self.focused = focused
        self.coActive = coActive
        self.activeDwellSeconds = activeDwellSeconds
        self.attentionScore = attentionScore
        self.pingPong = pingPong
        self.switchCount = switchCount
        self.sessionSwitchCount = sessionSwitchCount
        self.isSettled = isSettled
        self.capturePaused = capturePaused
        self.pauseReason = pauseReason
        self.secondsSinceLastInput = secondsSinceLastInput
        self.reason = reason
        self.observedAt = observedAt
    }
}

/// Volatile Tier-1 / Tier-2 payload. `viewportText` lives in RAM only and must
/// not be written to disk or logs.
public struct PerceptionWindowSnapshot: Sendable, Equatable, Codable {
    public let bundleID: String
    public let appName: String
    public let windowTitle: String
    public let sourceLocator: String?
    public let role: AttentionRole
    public let captureTier: CaptureTier
    public let dwellSec: UInt32
    public let switchCount: UInt32
    public let isPrivateWindow: Bool
    public let selectedText: String?
    public let viewportText: String
    public let observedAtMS: Int64

    public init(
        bundleID: String,
        appName: String,
        windowTitle: String,
        sourceLocator: String?,
        role: AttentionRole,
        captureTier: CaptureTier,
        dwellSec: UInt32,
        switchCount: UInt32,
        isPrivateWindow: Bool,
        selectedText: String?,
        viewportText: String,
        observedAtMS: Int64
    ) {
        self.bundleID = bundleID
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
        self.observedAtMS = observedAtMS
    }

    enum CodingKeys: String, CodingKey {
        case bundleID = "bundle_id"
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
        case observedAtMS = "observed_at_ms"
    }

    public static func assemble(
        event: ObservedWindowEvent,
        window: TrackedWindow,
        captureTier: CaptureTier,
        sourceLocator: String?,
        selectedText: String?,
        viewportText: String,
        isPrivateWindow: Bool
    ) -> PerceptionWindowSnapshot {
        let dwell = event.activeDwellSeconds.isFinite ? max(0, event.activeDwellSeconds) : 0
        let switches = max(0, event.switchCount)
        return PerceptionWindowSnapshot(
            bundleID: window.bundleIdentifier,
            appName: window.appName,
            windowTitle: window.title,
            sourceLocator: sourceLocator,
            role: window.role,
            captureTier: captureTier,
            dwellSec: UInt32(min(Double(UInt32.max), dwell)),
            switchCount: UInt32(min(Int(UInt32.max), switches)),
            isPrivateWindow: isPrivateWindow || window.isPrivateWindow,
            selectedText: selectedText,
            viewportText: viewportText,
            observedAtMS: Int64(event.observedAt.timeIntervalSince1970 * 1000)
        )
    }

    /// Bridge DTO the core ingest path already decodes.
    public func windowSnapshot() -> WindowSnapshot {
        WindowSnapshot(
            bundleId: bundleID,
            appName: appName,
            windowTitle: windowTitle,
            sourceLocator: sourceLocator,
            role: role,
            captureTier: captureTier,
            dwellSec: Int(dwellSec),
            switchCount: Int(switchCount),
            isPrivateWindow: isPrivateWindow,
            selectedText: selectedText,
            viewportText: viewportText,
            observedAtMs: observedAtMS
        )
    }
}

public struct WindowTelemetryConfiguration: Sendable {
    public var idlePauseThreshold: TimeInterval
    public var pingPongWindow: TimeInterval
    public var pingPongMinimumAlternations: Int
    public var settleDelay: TimeInterval
    public var dwellHeartbeat: TimeInterval
    public var tickInterval: TimeInterval
    public var maxCoActiveWindows: Int
    public var ignoredBundleIDs: Set<String>
    public var ignoreOwnProcess: Bool

    public init(
        idlePauseThreshold: TimeInterval = 45,
        pingPongWindow: TimeInterval = 90,
        pingPongMinimumAlternations: Int = 3,
        settleDelay: TimeInterval = 1.5,
        dwellHeartbeat: TimeInterval = 5,
        tickInterval: TimeInterval = 1,
        maxCoActiveWindows: Int = 12,
        ignoredBundleIDs: Set<String> = PrivacyDenyList.systemChromeBundleIDs,
        ignoreOwnProcess: Bool = true
    ) {
        self.idlePauseThreshold = idlePauseThreshold
        self.pingPongWindow = pingPongWindow
        self.pingPongMinimumAlternations = pingPongMinimumAlternations
        self.settleDelay = settleDelay
        self.dwellHeartbeat = dwellHeartbeat
        self.tickInterval = tickInterval
        self.maxCoActiveWindows = maxCoActiveWindows
        self.ignoredBundleIDs = Set(ignoredBundleIDs.map { $0.lowercased() })
        self.ignoreOwnProcess = ignoreOwnProcess
    }
}

/// Tier-0 window-server monitor. Always on, metadata only, no pixels and no
/// keystrokes. Capture pauses when input has been idle for more than 45s or
/// the display / system is asleep.
public final class WindowTelemetryMonitor: @unchecked Sendable {
    public let events: AsyncStream<ObservedWindowEvent>
    public let configuration: WindowTelemetryConfiguration

    private let continuation: AsyncStream<ObservedWindowEvent>.Continuation
    private let queue = DispatchQueue(label: "os.cortex.perception.telemetry")
    private let lock = NSLock()
    private var started = false
    private var tokens: [NSObjectProtocol] = []
    private var timer: DispatchSourceTimer?
    private var settleItem: DispatchWorkItem?
    private var latestEvent: ObservedWindowEvent?

    private var displayAsleep = false
    private var systemAsleep = false
    private var capturePaused = false
    private var pause: CapturePauseReason?
    private var currentFocused: TrackedWindow?
    private var currentCoActive: [TrackedWindow] = []
    private var currentFocusKey: String?
    private var dwellBase: TimeInterval = 0
    private var dwellResumedAt: Date?
    private var emittedSettle = false
    private var lastContentEmit: Date?
    private var sessionSwitchCount = 0
    private var switchTimes: [Date] = []
    private var pingPong = PingPongTracker()
    private let ignoredPIDs: Set<Int32>

    public init(configuration: WindowTelemetryConfiguration = WindowTelemetryConfiguration()) {
        self.configuration = configuration
        var ignored: Set<Int32> = []
        if configuration.ignoreOwnProcess {
            ignored.insert(ProcessInfo.processInfo.processIdentifier)
        }
        self.ignoredPIDs = ignored
        let pair = AsyncStream.makeStream(
            of: ObservedWindowEvent.self,
            bufferingPolicy: .bufferingNewest(32)
        )
        self.events = pair.stream
        self.continuation = pair.continuation
        pair.continuation.onTermination = { [weak self] _ in
            self?.stop()
        }
    }

    deinit {
        stop()
        continuation.finish()
    }

    public func start() {
        lock.lock()
        if started {
            lock.unlock()
            return
        }
        started = true
        lock.unlock()

        let installed = makeObservers()
        let timer = DispatchSource.makeTimerSource(queue: queue)
        let millis = max(200, Int(configuration.tickInterval * 1000))
        timer.schedule(deadline: .now() + .milliseconds(millis), repeating: .milliseconds(millis), leeway: .milliseconds(200))
        timer.setEventHandler { [weak self] in
            self?.refresh(reason: .dwellHeartbeat)
        }
        timer.resume()
        lock.lock()
        let stillRunning = started
        if stillRunning {
            tokens.append(contentsOf: installed)
            self.timer = timer
        }
        lock.unlock()
        if !stillRunning {
            timer.cancel()
            let center = NSWorkspace.shared.notificationCenter
            installed.forEach { center.removeObserver($0) }
            return
        }
        queue.async { [weak self] in
            self?.refresh(reason: .started)
        }
    }

    public func stop() {
        lock.lock()
        started = false
        let item = settleItem
        settleItem = nil
        let timer = self.timer
        self.timer = nil
        let tokens = self.tokens
        self.tokens = []
        lock.unlock()
        item?.cancel()
        timer?.cancel()
        let center = NSWorkspace.shared.notificationCenter
        for token in tokens {
            center.removeObserver(token)
        }
    }

    public func latest() -> ObservedWindowEvent? {
        lock.lock()
        defer { lock.unlock() }
        return latestEvent
    }

    // MARK: - Signals

    private enum HostSignal {
        case activate
        case space
        case displaySleep
        case displayWake
        case systemSleep
        case systemWake
    }

    private func makeObservers() -> [NSObjectProtocol] {
        let center = NSWorkspace.shared.notificationCenter
        let pairs: [(Notification.Name, HostSignal)] = [
            (NSWorkspace.didActivateApplicationNotification, .activate),
            (NSWorkspace.activeSpaceDidChangeNotification, .space),
            (NSWorkspace.screensDidSleepNotification, .displaySleep),
            (NSWorkspace.screensDidWakeNotification, .displayWake),
            (NSWorkspace.willSleepNotification, .systemSleep),
            (NSWorkspace.didWakeNotification, .systemWake),
        ]
        return pairs.map { (name, signal) in
            center.addObserver(forName: name, object: NSWorkspace.shared, queue: nil) { [weak self] _ in
                self?.enqueue(signal)
            }
        }
    }

    private func enqueue(_ signal: HostSignal) {
        queue.async { [weak self] in
            guard let self, self.isRunning else { return }
            switch signal {
            case .displaySleep:
                self.displayAsleep = true
                self.refresh(reason: .displaySlept)
            case .displayWake:
                self.displayAsleep = false
                self.refresh(reason: .resumed)
            case .systemSleep:
                self.systemAsleep = true
                self.refresh(reason: .systemSlept)
            case .systemWake:
                self.systemAsleep = false
                self.displayAsleep = false
                self.refresh(reason: .resumed)
            case .activate:
                self.refresh(reason: .focusChanged)
            case .space:
                self.refresh(reason: .spaceChanged)
            }
        }
    }

    private var isRunning: Bool {
        lock.lock()
        defer { lock.unlock() }
        return started
    }

    private func refresh(reason: ObservationReason, now: Date = Date()) {
        guard isRunning else { return }
        let idleSeconds = IdleProbe.secondsSinceLastInput()
        let asleep = displayAsleep || systemAsleep
        let idle = idleSeconds > configuration.idlePauseThreshold
        if asleep || idle {
            freezeDwell(now)
            cancelSettle()
            let nextPause: CapturePauseReason = displayAsleep ? .displaySleep : (systemAsleep ? .systemSleep : .idle)
            let changed = !capturePaused || pause != nextPause
            capturePaused = true
            pause = nextPause
            if changed {
                let emit: ObservationReason = asleep ? (displayAsleep ? .displaySlept : .systemSlept) : .idlePaused
                publish(makeEvent(reason: emit, now: now, idleSeconds: idleSeconds))
            }
            return
        }

        let resumed = capturePaused
        if resumed {
            capturePaused = false
            pause = nil
            resumeDwell(now)
        }

        let host = hostSnapshot()
        let listed = WindowListReader.snapshot(
            host: host,
            ignoredBundles: configuration.ignoredBundleIDs,
            ignoredPIDs: ignoredPIDs
        )
        let focusedRaw = WindowListReader.chooseFocused(from: listed, frontPID: host.frontPID)
        currentFocused = focusedRaw.map { WindowListReader.track($0, role: .focused) }
        if let focusedRaw {
            currentCoActive = listed
                .filter { $0.windowID != focusedRaw.windowID && $0.layer == 0 && $0.bounds.area >= 48 * 32 }
                .prefix(configuration.maxCoActiveWindows)
                .map { WindowListReader.track($0, role: .coActive) }
        } else {
            currentCoActive = []
        }

        let key = currentFocused?.focusKey
        let previousKey = currentFocusKey
        let changedFocus = key != previousKey
        if changedFocus {
            if previousKey != nil, key != nil {
                sessionSwitchCount += 1
                switchTimes.append(now)
                if let window = currentFocused {
                    pingPong.record(window, at: now)
                }
            }
            currentFocusKey = key
            resetDwell(now)
            emittedSettle = false
            lastContentEmit = nil
            if key != nil {
                armSettle(after: configuration.settleDelay)
            } else {
                cancelSettle()
            }
            let emit: ObservationReason = (reason == .started && previousKey == nil) ? .started : .focusChanged
            publish(makeEvent(reason: emit, now: now, idleSeconds: idleSeconds))
            return
        }

        if resumed {
            let settled = isSettled(now)
            publish(makeEvent(reason: .resumed, now: now, idleSeconds: idleSeconds))
            if settled {
                emittedSettle = true
                lastContentEmit = now
            } else if key != nil {
                armSettle(after: max(0, configuration.settleDelay - activeDwell(now)))
            }
            return
        }

        if reason == .spaceChanged {
            publish(makeEvent(reason: .spaceChanged, now: now, idleSeconds: idleSeconds))
            return
        }

        if isSettled(now), !emittedSettle {
            emittedSettle = true
            lastContentEmit = now
            publish(makeEvent(reason: .settled, now: now, idleSeconds: idleSeconds))
            return
        }

        if isSettled(now), let lastContentEmit, now.timeIntervalSince(lastContentEmit) >= configuration.dwellHeartbeat {
            self.lastContentEmit = now
            publish(makeEvent(reason: .dwellHeartbeat, now: now, idleSeconds: idleSeconds))
        }
    }

    private func makeEvent(reason: ObservationReason, now: Date, idleSeconds: TimeInterval) -> ObservedWindowEvent {
        switchTimes.removeAll { now.timeIntervalSince($0) > configuration.pingPongWindow }
        let dwell = capturePaused ? dwellBase : activeDwell(now)
        let friction = pingPong.friction(
            now: now,
            window: configuration.pingPongWindow,
            minimum: configuration.pingPongMinimumAlternations
        )
        return ObservedWindowEvent(
            focused: currentFocused,
            coActive: currentCoActive,
            activeDwellSeconds: dwell,
            attentionScore: AttentionCurve.score(activeDwellSeconds: dwell),
            pingPong: friction,
            switchCount: switchTimes.count,
            sessionSwitchCount: sessionSwitchCount,
            isSettled: !capturePaused && dwell >= configuration.settleDelay && currentFocused != nil,
            capturePaused: capturePaused,
            pauseReason: pause,
            secondsSinceLastInput: idleSeconds,
            reason: reason,
            observedAt: now
        )
    }

    private func publish(_ event: ObservedWindowEvent) {
        lock.lock()
        latestEvent = event
        lock.unlock()
        continuation.yield(event)
    }

    private func isSettled(_ now: Date) -> Bool {
        currentFocused != nil && activeDwell(now) >= configuration.settleDelay
    }

    private func activeDwell(_ now: Date) -> TimeInterval {
        let running = dwellResumedAt.map { now.timeIntervalSince($0) } ?? 0
        return max(0, dwellBase + max(0, running))
    }

    private func freezeDwell(_ now: Date) {
        if let start = dwellResumedAt {
            dwellBase += max(0, now.timeIntervalSince(start))
            dwellResumedAt = nil
        }
    }

    private func resumeDwell(_ now: Date) {
        if dwellResumedAt == nil {
            dwellResumedAt = now
        }
    }

    private func resetDwell(_ now: Date) {
        dwellBase = 0
        dwellResumedAt = capturePaused ? nil : now
    }

    private func armSettle(after delay: TimeInterval) {
        let work = DispatchWorkItem { [weak self] in
            self?.refresh(reason: .settled)
        }
        lock.lock()
        settleItem?.cancel()
        settleItem = work
        lock.unlock()
        queue.asyncAfter(deadline: .now() + delay, execute: work)
    }

    private func cancelSettle() {
        lock.lock()
        settleItem?.cancel()
        settleItem = nil
        lock.unlock()
    }

    private func hostSnapshot() -> HostSnapshot {
        let read = { HostSnapshot.capture() }
        if Thread.isMainThread {
            return read()
        }
        return DispatchQueue.main.sync(execute: read)
    }
}

// MARK: - Idle probe

private enum IdleProbe {
    /// `kCGAnyInputEventType` is the `~0` sentinel. The Swift overlay types it
    /// as a plain `CGEventType` raw value; `CGEventSource` treats `UInt32.max`
    /// as "any input" when reporting idle time. This is not an event tap and
    /// does not require Input Monitoring.
    static func secondsSinceLastInput() -> TimeInterval {
        let anyInput = CGEventType(rawValue: UInt32.max)
        let seconds = CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: anyInput)
        if !seconds.isFinite || seconds < 0 { return 0 }
        return seconds
    }
}

// MARK: - Window list

private struct HostSnapshot {
    var frontPID: Int32?
    var screens: [(frame: CGRect, id: UInt32)]
    var primaryHeight: Double

    static func capture() -> HostSnapshot {
        let screens: [(frame: CGRect, id: UInt32)] = NSScreen.screens.map { screen in
            let key = NSDeviceDescriptionKey(rawValue: "NSScreenNumber")
            let number = screen.deviceDescription[key] as? NSNumber
            return (screen.frame, number?.uint32Value ?? 0)
        }
        let primary = NSScreen.screens.first { $0.frame.contains(CGPoint(x: 1, y: 1)) }?.frame.height
            ?? NSScreen.main?.frame.height
            ?? 0
        return HostSnapshot(
            frontPID: NSWorkspace.shared.frontmostApplication?.processIdentifier,
            screens: screens,
            primaryHeight: Double(primary)
        )
    }

    func displayID(containingQuartz bounds: WindowBounds) -> UInt32 {
        let cocoa = bounds.cocoaRect(primaryHeight: primaryHeight).cgRect
        let center = CGPoint(x: cocoa.midX, y: cocoa.midY)
        if let screen = screens.first(where: { $0.frame.contains(center) }) {
            return screen.id
        }
        return screens.first?.id ?? 0
    }
}

private enum WindowListReader {
    struct RawWindow {
        var windowID: UInt32
        var pid: Int32
        var ownerName: String
        var title: String
        var bounds: WindowBounds
        var layer: Int
        var bundleIdentifier: String
        var appName: String
        var displayID: UInt32
    }

    static func snapshot(host: HostSnapshot, ignoredBundles: Set<String>, ignoredPIDs: Set<Int32>) -> [RawWindow] {
        let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
        guard let info = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] else {
            return []
        }
        var bundleCache: [Int32: (bundle: String, name: String)] = [:]
        var windows: [RawWindow] = []
        windows.reserveCapacity(info.count)
        for item in info {
            let layer = intValue(item[kCGWindowLayer as String]) ?? 0
            if layer < 0 { continue }
            let pid = int32Value(item[kCGWindowOwnerPID as String]) ?? -1
            if ignoredPIDs.contains(pid) { continue }
            let windowID = uint32Value(item[kCGWindowNumber as String]) ?? 0
            if windowID == 0 { continue }
            if let alpha = doubleValue(item[kCGWindowAlpha as String]), alpha < 0.05 { continue }
            let owner = (item[kCGWindowOwnerName as String] as? String) ?? ""
            if owner == "Window Server" || owner == "Dock" || owner == "SystemUIServer" { continue }
            let cached: (bundle: String, name: String)
            if let existing = bundleCache[pid] {
                cached = existing
            } else {
                let running = NSRunningApplication(processIdentifier: pid)
                cached = (
                    bundle: (running?.bundleIdentifier ?? "").lowercased(),
                    name: running?.localizedName ?? owner
                )
                bundleCache[pid] = cached
            }
            if ignoredBundles.contains(cached.bundle) { continue }
            let bounds = boundsValue(item[kCGWindowBounds as String]) ?? WindowBounds(x: 0, y: 0, width: 0, height: 0)
            if layer != 0 && (bounds.width < 48 || bounds.height < 32) { continue }
            let title = (item[kCGWindowName as String] as? String) ?? ""
            windows.append(RawWindow(
                windowID: windowID,
                pid: pid,
                ownerName: owner,
                title: title,
                bounds: bounds,
                layer: layer,
                bundleIdentifier: cached.bundle,
                appName: cached.name.isEmpty ? owner : cached.name,
                displayID: host.displayID(containingQuartz: bounds)
            ))
        }
        return windows
    }

    static func chooseFocused(from windows: [RawWindow], frontPID: Int32?) -> RawWindow? {
        if let frontPID {
            let owned = windows.filter { $0.pid == frontPID }
            return owned.first { $0.layer == 0 } ?? owned.first
        }
        return windows.first { $0.layer == 0 } ?? windows.first
    }

    static func track(_ raw: RawWindow, role: AttentionRole) -> TrackedWindow {
        let isPrivate = PrivateWindowHint.isPrivate(
            title: raw.title,
            bundleIdentifier: raw.bundleIdentifier,
            appName: raw.appName
        )
        let redact = isPrivate || PrivacyDenyList.redactsTitle(raw.bundleIdentifier)
        return TrackedWindow(
            windowID: raw.windowID,
            pid: raw.pid,
            bundleIdentifier: raw.bundleIdentifier,
            appName: raw.appName,
            title: redact ? "" : raw.title,
            displayID: raw.displayID,
            bounds: raw.bounds,
            role: role,
            isPrivateWindow: isPrivate
        )
    }

    private static func intValue(_ any: Any?) -> Int? {
        switch any {
        case let value as Int: return value
        case let value as NSNumber: return value.intValue
        default: return nil
        }
    }

    private static func int32Value(_ any: Any?) -> Int32? {
        switch any {
        case let value as Int32: return value
        case let value as NSNumber: return value.int32Value
        default: return nil
        }
    }

    private static func uint32Value(_ any: Any?) -> UInt32? {
        switch any {
        case let value as UInt32: return value
        case let value as NSNumber: return value.uint32Value
        default: return nil
        }
    }

    private static func doubleValue(_ any: Any?) -> Double? {
        switch any {
        case let value as Double: return value
        case let value as NSNumber: return value.doubleValue
        default: return nil
        }
    }

    private static func boundsValue(_ any: Any?) -> WindowBounds? {
        if let dict = any as? NSDictionary, let rect = CGRect(dictionaryRepresentation: dict) {
            return WindowBounds(rect)
        }
        return nil
    }
}

// MARK: - Ping-pong

private struct PingPongTracker {
    private struct Sample {
        var key: String
        var at: Date
        var window: TrackedWindow
    }

    private var samples: [Sample] = []

    mutating func record(_ window: TrackedWindow, at: Date) {
        let key = window.focusKey
        if samples.last?.key == key { return }
        samples.append(Sample(key: key, at: at, window: window))
        if samples.count > 48 {
            samples.removeFirst(samples.count - 48)
        }
    }

    mutating func friction(now: Date, window: TimeInterval, minimum: Int) -> PingPongFriction? {
        samples.removeAll { now.timeIntervalSince($0.at) > window }
        guard samples.count >= 2, minimum > 0 else { return nil }
        var counts: [String: Int] = [:]
        var ends: [String: (TrackedWindow, TrackedWindow)] = [:]
        for index in 1..<samples.count {
            let previous = samples[index - 1]
            let current = samples[index]
            if previous.key == current.key { continue }
            let pair: String
            let ordered: (TrackedWindow, TrackedWindow)
            if previous.key < current.key {
                pair = previous.key + "\u{1f}" + current.key
                ordered = (previous.window, current.window)
            } else {
                pair = current.key + "\u{1f}" + previous.key
                ordered = (current.window, previous.window)
            }
            counts[pair, default: 0] += 1
            ends[pair] = ordered
        }
        guard let best = counts.max(by: { $0.value < $1.value }),
              best.value >= minimum,
              let pair = ends[best.key] else {
            return nil
        }
        return PingPongFriction(
            windowA: pair.0,
            windowB: pair.1,
            alternations: best.value,
            withinSeconds: window,
            frictionBonus: FrictionBonus.pingPong
        )
    }
}
