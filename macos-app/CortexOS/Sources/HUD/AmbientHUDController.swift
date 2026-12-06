import Foundation
import CortexBridge
#if os(macOS)
import AppKit
import SwiftUI
import CoreGraphics

private enum CarbonMods {
    static let command: UInt32 = 1 << 8
    static let shift: UInt32 = 1 << 9
    static let option: UInt32 = 1 << 11
    static let control: UInt32 = 1 << 12
}

private enum HotkeyCode {
    static let toggleHUD: UInt32 = 1
    static let panicPause: UInt32 = 2
    static let keyK: UInt32 = 0x28
    static let keyP: UInt32 = 0x23
}

private enum HotkeyRuntime {
    static weak var controller: AmbientHUDController?
    static var eventTap: CFMachPort?
    static var eventSource: CFRunLoopSource?
    static var panicOnly = false

    static func consume(_ event: CGEvent) -> Bool {
        let code = UInt32(event.getIntegerValueField(.keyboardEventKeycode))
        let flags = event.flags.intersection([.maskCommand, .maskShift, .maskAlternate, .maskControl])
        let hud = code == HotkeyCode.keyK && flags == [.maskCommand, .maskShift]
        let panic = code == HotkeyCode.keyP && flags == [.maskCommand, .maskAlternate, .maskControl]
        if panicOnly && hud {
            return false
        }
        let identifier: UInt32
        if hud {
            identifier = HotkeyCode.toggleHUD
        } else if panic {
            identifier = HotkeyCode.panicPause
        } else {
            return false
        }
        Task { @MainActor in
            HotkeyRuntime.controller?.handleHotkey(id: identifier)
        }
        return true
    }
}

private let cortexHotkeyThunk: @convention(c) (UInt32, UnsafeMutableRawPointer?) -> Void = { hotkeyID, context in
    guard let context else { return }
    let controller = Unmanaged<AmbientHUDController>.fromOpaque(context).takeUnretainedValue()
    Task { @MainActor in
        controller.handleHotkey(id: hotkeyID)
    }
}

private let cortexEventTapCallback: CGEventTapCallBack = { _, type, event, _ in
    if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
        if let tap = HotkeyRuntime.eventTap {
            CGEvent.tapEnable(tap: tap, enable: true)
        }
        return Unmanaged.passUnretained(event)
    }
    guard type == .keyDown else {
        return Unmanaged.passUnretained(event)
    }
    if HotkeyRuntime.consume(event) {
        return nil
    }
    return Unmanaged.passUnretained(event)
}

private final class HUDPanel: NSPanel {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}

/// Non-activating floating HUD. `Cmd+Shift+K` toggles it without activating the app.
/// `Cmd+Opt+Ctrl+P` is the panic pause (until tomorrow) via `onPanicPause`.
@MainActor
public final class AmbientHUDController: ObservableObject {
    @Published public private(set) var snapshot = HUDSnapshot()

    public var highlightProvider: @MainActor () -> String? = { nil }
    public var onPanicPause: (@MainActor () -> Void)?
    public var vaultPathProvider: @MainActor () -> String? = { nil }

    private let client: CortexCoreClient
    private var panel: HUDPanel?
    private var keyMonitor: Any?
    private var started = false
    private var lastToggle = Date.distantPast
    private var reloadTask: Task<Void, Never>?
    private var bannerTask: Task<Void, Never>?

    public init(client: CortexCoreClient) {
        self.client = client
    }

    public func start() {
        guard !started else { return }
        started = true
        HotkeyRuntime.controller = self
        prewarm()
        installHotkey()
    }

    public func stop() {
        started = false
        cortex_hotkey_shutdown()
        removeEventTap()
        removeKeyMonitor()
        reloadTask?.cancel()
        panel?.orderOut(nil)
        panel?.contentView = nil
        panel = nil
        if HotkeyRuntime.controller === self {
            HotkeyRuntime.controller = nil
        }
    }

    public func toggle(highlightedText: String? = nil) {
        let now = Date()
        guard now.timeIntervalSince(lastToggle) > 0.2 else { return }
        lastToggle = now
        if panel?.isVisible == true {
            dismiss()
        } else {
            let text = highlightedText ?? highlightProvider()
            show(highlightedText: text)
        }
    }

    public func dismiss() {
        panel?.orderOut(nil)
        removeKeyMonitor()
    }

    public func select(_ index: Int) {
        guard snapshot.concepts.indices.contains(index) else { return }
        snapshot.selectedIndex = index
    }

    public func promote(_ row: HUDConceptRow) {
        Task {
            do {
                let path = try await client.promoteNode(nodeId: row.id, triggerEnrichment: true)
                showBanner("Promoted · \(path)")
                await reload()
            } catch is CancellationError {
                return
            } catch {
                showBanner(error.localizedDescription)
            }
        }
    }

    public func mastered(_ row: HUDConceptRow) {
        Task {
            do {
                try await client.markMastered(nodeId: row.id)
                showBanner("Marked mastered")
                await reload()
            } catch is CancellationError {
                return
            } catch {
                showBanner(error.localizedDescription)
            }
        }
    }

    public func openInObsidian(_ row: HUDConceptRow) {
        guard let relative = row.node.vaultRelPath, !relative.isEmpty else {
            showBanner("Not in the vault yet. Promote it first.")
            return
        }
        let opened = ObsidianDeepLink.openInObsidian(vaultPath: vaultPathProvider(), relativeFile: relative)
        if !opened {
            showBanner("Couldn't open Obsidian.")
        }
    }

    public func showPath(_ row: HUDConceptRow) {
        if let index = snapshot.concepts.firstIndex(where: { $0.id == row.id }) {
            snapshot.selectedIndex = index
        }
        snapshot.mode = .learningPath
        snapshot.path = []
        snapshot.isLoading = true
        Task {
            do {
                let path = try await client.findLearningPath(targetNodeId: row.id)
                snapshot.path = path
                snapshot.isLoading = false
                if path.isEmpty {
                    showBanner("No prerequisite path yet.")
                }
            } catch is CancellationError {
                return
            } catch {
                snapshot.isLoading = false
                showBanner(error.localizedDescription)
            }
        }
    }

    public func showConcepts() {
        snapshot.mode = .concepts
    }

    public func promoteHighlight() {
        guard let text = snapshot.highlight, !text.isEmpty else { return }
        Task {
            do {
                let path = try await client.promoteHighlight(text: text)
                showBanner("Promoted · \(path)")
                await reload()
            } catch is CancellationError {
                return
            } catch {
                showBanner(error.localizedDescription)
            }
        }
    }

    fileprivate func handleHotkey(id: UInt32) {
        if id == HotkeyCode.panicPause {
            onPanicPause?()
            showBanner("Paused until tomorrow")
            return
        }
        toggle()
    }

    fileprivate func handleKey(_ event: NSEvent) -> NSEvent? {
        let blocked = event.modifierFlags.intersection([.command, .option, .control])
        if !blocked.isEmpty {
            return event
        }
        switch event.keyCode {
        case 36, 76:
            if let row = selectedRow {
                promote(row)
            }
            return nil
        case 53:
            dismiss()
            return nil
        case 125:
            moveSelection(1)
            return nil
        case 126:
            moveSelection(-1)
            return nil
        default:
            break
        }
        switch event.charactersIgnoringModifiers?.lowercased() {
        case "m":
            if let row = selectedRow { mastered(row) }
            return nil
        case "o":
            if let row = selectedRow { openInObsidian(row) }
            return nil
        case "p":
            if let row = selectedRow { showPath(row) }
            return nil
        default:
            return event
        }
    }

    private var selectedRow: HUDConceptRow? {
        guard snapshot.concepts.indices.contains(snapshot.selectedIndex) else { return nil }
        return snapshot.concepts[snapshot.selectedIndex]
    }

    private func moveSelection(_ delta: Int) {
        guard !snapshot.concepts.isEmpty else { return }
        let count = snapshot.concepts.count
        let next = (snapshot.selectedIndex + delta + count) % count
        snapshot.selectedIndex = next
    }

    private func show(highlightedText: String?) {
        prewarm()
        guard let panel else { return }
        if let highlightedText {
            let trimmed = highlightedText.trimmingCharacters(in: .whitespacesAndNewlines)
            snapshot.highlight = trimmed.isEmpty ? nil : trimmed
        } else {
            snapshot.highlight = nil
        }
        snapshot.mode = .concepts
        position(panel)
        panel.orderFrontRegardless()
        panel.makeKey()
        installKeyMonitor()
        reloadTask?.cancel()
        reloadTask = Task { await self.reload() }
    }

    private func reload() async {
        snapshot.isLoading = true
        let highlight = snapshot.highlight
        do {
            let pulse = try await client.activeSessionPulse()
            var rows = pulse.liveConcepts.map(HUDConceptRow.init(node:))
            let frontier = try await client.frontierQueue(limit: 8)
            var seen = Set(rows.map(\.id))
            for node in frontier where seen.insert(node.nodeId).inserted {
                rows.append(HUDConceptRow(node: node))
            }
            if let highlight, !highlight.isEmpty {
                let matches = try await client.inspectHighlight(text: highlight)
                let pinned = matches.map(HUDConceptRow.init(node:))
                let pinnedIDs = Set(pinned.map(\.id))
                rows = pinned + rows.filter { !pinnedIDs.contains($0.id) }
            }
            if Task.isCancelled { return }
            snapshot.concepts = Array(rows.prefix(8))
            if snapshot.selectedIndex >= snapshot.concepts.count {
                snapshot.selectedIndex = 0
            }
            snapshot.presence = pulse.presence
            snapshot.windowLine = windowLine(for: pulse)
            snapshot.sessionLine = sessionLine(for: pulse)
            snapshot.isLoading = false
        } catch is CancellationError {
            return
        } catch {
            if Task.isCancelled { return }
            snapshot.isLoading = false
            snapshot.presence = .offline
            snapshot.windowLine = "Core offline"
            showBanner(error.localizedDescription)
        }
    }

    private func windowLine(for pulse: SessionPulse) -> String {
        if let reason = pulse.blockedReason, !reason.isEmpty {
            return "Blocked: \(reason)"
        }
        if let window = pulse.focusedWindow {
            return "Observing: \(window.appName) · \(window.captureTier.displayTitle)"
        }
        return "Nothing focused"
    }

    private func sessionLine(for pulse: SessionPulse) -> String {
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
        return apps
    }

    private func showBanner(_ text: String) {
        snapshot.banner = text
        bannerTask?.cancel()
        bannerTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 3_500_000_000)
            guard !Task.isCancelled else { return }
            self?.snapshot.banner = nil
        }
    }

    private func prewarm() {
        guard panel == nil else { return }
        let panel = HUDPanel(
            contentRect: NSRect(x: 0, y: 0, width: 440, height: 560),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        panel.level = .floating
        panel.isFloatingPanel = true
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        panel.hidesOnDeactivate = false
        panel.becomesKeyOnlyIfNeeded = false
        panel.isReleasedWhenClosed = false
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.animationBehavior = .none
        panel.titleVisibility = .hidden
        panel.titlebarAppearsTransparent = true
        panel.isMovableByWindowBackground = true
        panel.appearance = NSAppearance(named: .vibrantDark)
        let host = NSHostingView(rootView: HUDRootView(controller: self))
        host.frame = NSRect(x: 0, y: 0, width: 440, height: 560)
        host.autoresizingMask = [.width, .height]
        panel.contentView = host
        panel.setContentSize(NSSize(width: 440, height: 560))
        panel.orderOut(nil)
        self.panel = panel
    }

    private func position(_ panel: HUDPanel) {
        let mouse = NSEvent.mouseLocation
        let screen = NSScreen.screens.first(where: { $0.frame.contains(mouse) }) ?? NSScreen.main
        guard let screen else { return }
        let visible = screen.visibleFrame
        let size = panel.frame.size
        let origin = NSPoint(
            x: visible.midX - size.width / 2,
            y: visible.maxY - size.height - 8
        )
        panel.setFrameOrigin(origin)
    }

    private func installHotkey() {
        let context = Unmanaged.passUnretained(self).toOpaque()
        let installed = cortex_hotkey_install(cortexHotkeyThunk, context)
        let hud = cortex_hotkey_register(
            HotkeyCode.keyK,
            CarbonMods.command | CarbonMods.shift,
            HotkeyCode.toggleHUD
        )
        let panic = cortex_hotkey_register(
            HotkeyCode.keyP,
            CarbonMods.command | CarbonMods.option | CarbonMods.control,
            HotkeyCode.panicPause
        )
        if installed == 0 && hud == 0 {
            if panic != 0 {
                HotkeyRuntime.panicOnly = true
                installEventTap()
            }
            return
        }
        cortex_hotkey_shutdown()
        HotkeyRuntime.panicOnly = false
        installEventTap()
    }

    private func installEventTap() {
        guard HotkeyRuntime.eventTap == nil else { return }
        let mask = CGEventMask(1 << CGEventType.keyDown.rawValue)
        guard let tap = CGEvent.tapCreate(
            tap: .cgSessionEventTap,
            place: .headInsertEventTap,
            options: .defaultTap,
            eventsOfInterest: mask,
            callback: cortexEventTapCallback,
            userInfo: nil
        ) else {
            return
        }
        let source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, tap, 0)
        CFRunLoopAddSource(CFRunLoopGetMain(), source, .commonModes)
        CGEvent.tapEnable(tap: tap, enable: true)
        HotkeyRuntime.eventTap = tap
        HotkeyRuntime.eventSource = source
    }

    private func removeEventTap() {
        if let tap = HotkeyRuntime.eventTap {
            CGEvent.tapEnable(tap: tap, enable: false)
        }
        if let source = HotkeyRuntime.eventSource {
            CFRunLoopRemoveSource(CFRunLoopGetMain(), source, .commonModes)
        }
        HotkeyRuntime.eventTap = nil
        HotkeyRuntime.eventSource = nil
        HotkeyRuntime.panicOnly = false
    }

    private func installKeyMonitor() {
        guard keyMonitor == nil else { return }
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            MainActor.assumeIsolated {
                guard let controller = HotkeyRuntime.controller, controller.panel?.isKeyWindow == true else {
                    return event
                }
                return controller.handleKey(event)
            }
        }
    }

    private func removeKeyMonitor() {
        if let keyMonitor {
            NSEvent.removeMonitor(keyMonitor)
        }
        keyMonitor = nil
    }
}

private struct HUDRootView: View {
    @ObservedObject var controller: AmbientHUDController

    var body: some View {
        AmbientHUDView(
            snapshot: controller.snapshot,
            onSelect: { controller.select($0) },
            onPromote: { controller.promote($0) },
            onMastered: { controller.mastered($0) },
            onOpen: { controller.openInObsidian($0) },
            onPath: { controller.showPath($0) },
            onDismiss: { controller.dismiss() },
            onPromoteHighlight: { controller.promoteHighlight() },
            onBack: { controller.showConcepts() }
        )
    }
}
#endif
