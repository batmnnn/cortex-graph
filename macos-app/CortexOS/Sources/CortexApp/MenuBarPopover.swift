import SwiftUI
import CortexBridge

struct MenuBarStatusLabel: View {
    var presence: CapturePresence

    var body: some View {
        HStack(spacing: 5) {
            Circle()
                .fill(AppPalette.presence(presence))
                .frame(width: 8, height: 8)
            Text("Cortex")
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(presence.displayTitle)
    }
}

struct MenuBarPopover: View {
    @ObservedObject var model: CortexAppModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                header
                session
                frontier
                privacy
                footer
            }
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .frame(width: 340, height: 560)
        .preferredColorScheme(.dark)
        .background(AppPalette.ink)
        .task {
            await model.boot()
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .center, spacing: 8) {
                Circle()
                    .fill(AppPalette.presence(model.menuPresence))
                    .frame(width: 9, height: 9)
                Text(model.menuPresence.displayTitle)
                    .font(.headline)
                    .foregroundStyle(AppPalette.paper)
                Spacer()
                pauseMenu
            }
            Text(model.windowStatusLine)
                .font(.callout)
                .foregroundStyle(AppPalette.paper)
                .lineLimit(2)
            Text(transportLine)
                .font(.caption)
                .foregroundStyle(AppPalette.muted)
        }
    }

    private var pauseMenu: some View {
        Menu(model.preferences.isPaused() ? "Paused" : "Pause") {
            Button("15 minutes") { Task { await model.pause(minutes: 15) } }
            Button("1 hour") { Task { await model.pause(minutes: 60) } }
            Button("Until tomorrow") { Task { await model.pauseUntilTomorrow() } }
            if model.preferences.isPaused() {
                Divider()
                Button("Resume") { Task { await model.resumeCapture() } }
            }
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
    }

    private var session: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Session")
                .font(.caption.weight(.semibold))
                .foregroundStyle(AppPalette.muted)
            Text(model.sessionPulseLine)
                .font(.callout)
                .foregroundStyle(AppPalette.paper)
                .lineLimit(2)
        }
    }

    private var frontier: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Today's frontier")
                .font(.caption.weight(.semibold))
                .foregroundStyle(AppPalette.muted)
            if model.frontier.isEmpty {
                Text("Nothing on today's frontier.")
                    .font(.callout)
                    .foregroundStyle(AppPalette.muted)
            } else {
                ForEach(model.frontier) { node in
                    VStack(alignment: .leading, spacing: 4) {
                        HStack {
                            Text(node.displayName)
                                .font(.callout.weight(.medium))
                                .foregroundStyle(AppPalette.paper)
                                .lineLimit(1)
                            Spacer()
                            Text("PIG \(String(format: "%.2f", node.pigScore))")
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(AppPalette.amber)
                        }
                        Text(node.domainTag ?? node.nodeType.displayTitle)
                            .font(.caption)
                            .foregroundStyle(AppPalette.muted)
                            .lineLimit(1)
                        HStack(spacing: 10) {
                            Button("Promote") { Task { await model.promote(node) } }
                            Button("Known") { Task { await model.markKnown(node) } }
                            Button("Dismiss") { Task { await model.dismiss(node) } }
                        }
                        .buttonStyle(.borderless)
                        .font(.caption)
                    }
                    .padding(.vertical, 2)
                }
            }
        }
    }

    private var privacy: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let confirm = model.confirm {
                Text(confirmTitle(confirm))
                    .font(.callout)
                    .foregroundStyle(AppPalette.paper)
                HStack {
                    Button("Confirm", role: .destructive) {
                        Task { await model.performConfirmedPrivacyAction() }
                    }
                    Button("Cancel") { model.confirm = nil }
                }
                .controlSize(.small)
            } else {
                HStack {
                    Button(model.currentAppName.map { "Never capture \($0)" } ?? "Never capture this app") {
                        Task { await model.neverCaptureCurrentApp() }
                    }
                    .disabled(model.currentAppName == nil)
                }
                .font(.caption)
                HStack {
                    Button(model.currentDomain.map { "Never capture \($0)" } ?? "Never capture this domain") {
                        Task { await model.neverCaptureCurrentDomain() }
                    }
                    .disabled(model.currentDomain == nil)
                }
                .font(.caption)
                HStack {
                    Button("Forget last 15m") { model.confirm = .forget15m }
                    Button("Forget today") { model.confirm = .forgetToday }
                }
                .font(.caption)
                HStack {
                    Button("Purge this app") { model.confirm = .purgeApp }
                        .disabled(model.pulse?.focusedWindow == nil)
                    Button("Purge this domain") { model.confirm = .purgeDomain }
                        .disabled(model.currentDomain == nil)
                }
                .font(.caption)
            }
        }
    }

    private var footer: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(model.statsLine)
                .font(.caption)
                .foregroundStyle(AppPalette.muted)
            VStack(alignment: .leading, spacing: 4) {
                Text(model.spendLine)
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(spendColor)
                ProgressView(value: min(model.spendFraction, 1))
                    .tint(spendColor)
            }
            if let notice = model.notice {
                Text(notice)
                    .font(.caption)
                    .foregroundStyle(AppPalette.paper)
                    .lineLimit(3)
            }
            HStack {
                Button("Graph Studio") { model.openStudio() }
                Button("Settings") { model.openSettings() }
                Button("HUD") { model.hud.toggle() }
            }
            .controlSize(.small)
            Text("HUD  ⌘⇧K")
                .font(.caption2)
                .foregroundStyle(AppPalette.muted)
        }
    }

    private var spendColor: Color {
        if model.spendFraction >= 1 { return AppPalette.rose }
        if model.spendFraction >= 0.8 { return AppPalette.amber }
        return AppPalette.phosphor
    }

    private var transportLine: String {
        let link: String
        switch model.transport {
        case .unixSocket: link = "Unix socket"
        case .loopbackHTTP: link = "Loopback"
        case .none: link = "No link"
        }
        if model.coreVersion.isEmpty { return link }
        return "\(link) · \(model.coreVersion)"
    }

    private func confirmTitle(_ confirm: PrivacyConfirm) -> String {
        switch confirm {
        case .forget15m:
            return "Delete observations from the last 15 minutes?"
        case .forgetToday:
            return "Delete observations from today?"
        case .purgeApp:
            return "Purge every sighting from \(model.currentAppName ?? "this app")?"
        case .purgeDomain:
            return "Purge every sighting from \(model.currentDomain ?? "this domain")?"
        }
    }
}

enum AppPalette {
    static let phosphor = Color(red: 0.608, green: 0.906, blue: 0.769)
    static let amber = Color(red: 0.902, green: 0.694, blue: 0.353)
    static let rose = Color(red: 0.878, green: 0.478, blue: 0.447)
    static let cloud = Color(red: 0.561, green: 0.718, blue: 0.910)
    static let paper = Color(red: 0.957, green: 0.945, blue: 0.918)
    static let muted = Color(red: 0.659, green: 0.678, blue: 0.651)
    static let ink = Color(red: 0.063, green: 0.075, blue: 0.067)

    static func presence(_ presence: CapturePresence) -> Color {
        switch presence {
        case .activeLocal: return phosphor
        case .enrichingCloud: return cloud
        case .blockedApp: return amber
        case .paused: return muted
        case .offline: return rose
        }
    }
}
