import SwiftUI
import CortexBridge

public enum HUDMode: String, Equatable, Sendable {
    case concepts
    case learningPath
}

public struct HUDConceptRow: Identifiable, Equatable {
    public var id: String
    public var node: NodeRecord
    public var gloss: String
    public var sightingLine: String
    public var vaultBridge: String?

    public init(node: NodeRecord) {
        id = node.nodeId
        self.node = node
        let glossSource = node.summaryShort ?? node.senseDisambig ?? node.domainTag
        gloss = glossSource?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty == false
            ? (glossSource ?? "No gloss yet.")
            : "No gloss yet."
        if node.sightingCount <= 1 {
            sightingLine = "First sighting"
        } else {
            sightingLine = "Seen \(node.sightingCount)× · \(max(node.distinctAppsCount, 1)) apps"
        }
        if let bridge = node.vaultBridgeMd?.trimmingCharacters(in: .whitespacesAndNewlines), !bridge.isEmpty {
            vaultBridge = bridge
        } else {
            vaultBridge = nil
        }
    }
}

public struct HUDSnapshot: Equatable {
    public var presence: CapturePresence
    public var windowLine: String
    public var sessionLine: String
    public var concepts: [HUDConceptRow]
    public var path: [NodeRecord]
    public var mode: HUDMode
    public var selectedIndex: Int
    public var banner: String?
    public var highlight: String?
    public var isLoading: Bool

    public init(
        presence: CapturePresence = .offline,
        windowLine: String = "Core offline",
        sessionLine: String = "",
        concepts: [HUDConceptRow] = [],
        path: [NodeRecord] = [],
        mode: HUDMode = .concepts,
        selectedIndex: Int = 0,
        banner: String? = nil,
        highlight: String? = nil,
        isLoading: Bool = false
    ) {
        self.presence = presence
        self.windowLine = windowLine
        self.sessionLine = sessionLine
        self.concepts = concepts
        self.path = path
        self.mode = mode
        self.selectedIndex = selectedIndex
        self.banner = banner
        self.highlight = highlight
        self.isLoading = isLoading
    }
}

public struct AmbientHUDView: View {
    public var snapshot: HUDSnapshot
    public var onSelect: (Int) -> Void
    public var onPromote: (HUDConceptRow) -> Void
    public var onMastered: (HUDConceptRow) -> Void
    public var onOpen: (HUDConceptRow) -> Void
    public var onPath: (HUDConceptRow) -> Void
    public var onDismiss: () -> Void
    public var onPromoteHighlight: () -> Void
    public var onBack: () -> Void

    public init(
        snapshot: HUDSnapshot,
        onSelect: @escaping (Int) -> Void = { _ in },
        onPromote: @escaping (HUDConceptRow) -> Void = { _ in },
        onMastered: @escaping (HUDConceptRow) -> Void = { _ in },
        onOpen: @escaping (HUDConceptRow) -> Void = { _ in },
        onPath: @escaping (HUDConceptRow) -> Void = { _ in },
        onDismiss: @escaping () -> Void = {},
        onPromoteHighlight: @escaping () -> Void = {},
        onBack: @escaping () -> Void = {}
    ) {
        self.snapshot = snapshot
        self.onSelect = onSelect
        self.onMastered = onMastered
        self.onPromote = onPromote
        self.onOpen = onOpen
        self.onPath = onPath
        self.onDismiss = onDismiss
        self.onPromoteHighlight = onPromoteHighlight
        self.onBack = onBack
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            header
            if let highlight = snapshot.highlight {
                highlightCard(highlight)
            }
            if let banner = snapshot.banner {
                Text(banner)
                    .font(.system(size: 12))
                    .foregroundStyle(HUDPalette.paper)
                    .lineLimit(2)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(HUDPalette.phosphor.opacity(0.14), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            }
            if snapshot.mode == .learningPath {
                pathList
            } else {
                conceptList
            }
            footer
        }
        .padding(16)
        .frame(width: 440, height: 560, alignment: .top)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 18, style: .continuous)
                .strokeBorder(Color.white.opacity(0.14), lineWidth: 1)
        )
        .preferredColorScheme(.dark)
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Circle()
                    .fill(HUDPalette.presence(snapshot.presence))
                    .frame(width: 8, height: 8)
                Text("CORTEX")
                    .font(.system(size: 11, weight: .semibold))
                    .tracking(1.6)
                    .foregroundStyle(HUDPalette.muted)
                Spacer()
                Text("⌘⇧K")
                    .font(.system(size: 11, weight: .medium, design: .rounded))
                    .foregroundStyle(HUDPalette.muted)
                Button(action: onDismiss) {
                    Image(systemName: "xmark")
                        .font(.system(size: 11, weight: .bold))
                        .foregroundStyle(HUDPalette.muted)
                }
                .buttonStyle(.plain)
                .help("Dismiss")
            }
            Text(snapshot.presence.displayTitle)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(HUDPalette.paper)
            Text(snapshot.windowLine)
                .font(.system(size: 12))
                .foregroundStyle(HUDPalette.muted)
                .lineLimit(1)
            if !snapshot.sessionLine.isEmpty {
                Text(snapshot.sessionLine)
                    .font(.system(size: 12))
                    .foregroundStyle(HUDPalette.paper.opacity(0.86))
                    .lineLimit(2)
            }
        }
    }

    private func highlightCard(_ text: String) -> some View {
        HStack(alignment: .center, spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text("HIGHLIGHT")
                    .font(.system(size: 10, weight: .semibold))
                    .tracking(1.2)
                    .foregroundStyle(HUDPalette.amber)
                Text(text)
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(HUDPalette.paper)
                    .lineLimit(2)
            }
            Spacer(minLength: 8)
            Button("Promote", action: onPromoteHighlight)
                .buttonStyle(.borderedProminent)
                .tint(HUDPalette.phosphor)
                .controlSize(.small)
        }
        .padding(10)
        .background(Color.white.opacity(0.05), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }

    private var conceptList: some View {
        ScrollView {
            if snapshot.concepts.isEmpty {
                Text(snapshot.isLoading ? "Reading the core…" : "No concepts on this screen yet.")
                    .font(.system(size: 13))
                    .foregroundStyle(HUDPalette.muted)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.top, 8)
            } else {
                LazyVStack(spacing: 8) {
                    ForEach(Array(snapshot.concepts.enumerated()), id: \.element.id) { index, row in
                        conceptCard(row, index: index, selected: index == snapshot.selectedIndex)
                    }
                }
            }
        }
        .frame(maxHeight: .infinity)
    }

    private func conceptCard(_ row: HUDConceptRow, index: Int, selected: Bool) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline) {
                Text(row.node.displayName)
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(HUDPalette.paper)
                    .lineLimit(2)
                Spacer(minLength: 8)
                Text(String(format: "%.2f", row.node.pigScore))
                    .font(.system(size: 12, weight: .medium, design: .monospaced))
                    .foregroundStyle(HUDPalette.phosphor)
            }
            HStack(spacing: 6) {
                Text(row.node.nodeType.displayTitle)
                Text("·")
                Text(row.node.masteryState.displayTitle)
                Text("·")
                Text(row.sightingLine)
            }
            .font(.system(size: 11))
            .foregroundStyle(HUDPalette.muted)
            .lineLimit(1)
            Text(row.gloss)
                .font(.system(size: 12))
                .foregroundStyle(HUDPalette.paper.opacity(0.9))
                .lineLimit(2)
            if let bridge = row.vaultBridge {
                Label(bridge, systemImage: "link")
                    .font(.system(size: 12))
                    .foregroundStyle(HUDPalette.phosphor)
                    .lineLimit(2)
            }
            if selected {
                HStack(spacing: 8) {
                    Button("Promote") { onPromote(row) }
                        .buttonStyle(.borderedProminent)
                        .tint(HUDPalette.phosphor)
                    Button("Mastered") { onMastered(row) }
                    Button("Obsidian") { onOpen(row) }
                    Button("Path") { onPath(row) }
                }
                .controlSize(.small)
                .font(.system(size: 11))
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(selected ? Color.white.opacity(0.07) : Color.white.opacity(0.03))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(selected ? HUDPalette.phosphor.opacity(0.7) : Color.white.opacity(0.06), lineWidth: 1)
        )
        .contentShape(Rectangle())
        .onTapGesture { onSelect(index) }
    }

    private var pathList: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("PREREQUISITE PATH")
                    .font(.system(size: 10, weight: .semibold))
                    .tracking(1.2)
                    .foregroundStyle(HUDPalette.muted)
                Spacer()
                Button("Concepts", action: onBack)
                    .controlSize(.small)
            }
            ScrollView {
                if snapshot.path.isEmpty {
                    Text(snapshot.isLoading ? "Building the path…" : "No prerequisite path yet.")
                        .font(.system(size: 13))
                        .foregroundStyle(HUDPalette.muted)
                        .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(snapshot.path.enumerated()), id: \.element.nodeId) { index, node in
                            HStack(alignment: .top, spacing: 10) {
                                Text("\(index + 1)")
                                    .font(.system(size: 11, weight: .bold, design: .rounded))
                                    .foregroundStyle(node.masteryState == .mastered ? HUDPalette.phosphor : HUDPalette.amber)
                                    .frame(width: 16)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(node.displayName)
                                        .font(.system(size: 13, weight: .semibold))
                                        .foregroundStyle(HUDPalette.paper)
                                    Text(node.masteryState == .mastered ? "Already mastered" : node.nodeType.displayTitle)
                                        .font(.system(size: 11))
                                        .foregroundStyle(HUDPalette.muted)
                                }
                                Spacer()
                            }
                            .padding(.vertical, 7)
                        }
                    }
                }
            }
        }
        .frame(maxHeight: .infinity)
    }

    private var footer: some View {
        HStack(spacing: 12) {
            keyCap("Enter", "Promote")
            keyCap("M", "Mastered")
            keyCap("O", "Obsidian")
            keyCap("P", "Path")
            keyCap("Esc", "Dismiss")
            if snapshot.isLoading {
                Spacer()
                ProgressView()
                    .controlSize(.small)
            }
        }
    }

    private func keyCap(_ key: String, _ label: String) -> some View {
        HStack(spacing: 4) {
            Text(key)
                .font(.system(size: 10, weight: .semibold, design: .rounded))
                .padding(.horizontal, 4)
                .padding(.vertical, 2)
                .background(Color.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 4, style: .continuous))
            Text(label)
                .font(.system(size: 10))
                .foregroundStyle(HUDPalette.muted)
        }
    }
}

enum HUDPalette {
    static let phosphor = Color(hex: 0x9BE7C4)
    static let amber = Color(hex: 0xE6B15A)
    static let rose = Color(hex: 0xE07A72)
    static let cloud = Color(hex: 0x8FB7E8)
    static let paper = Color(hex: 0xF4F1EA)
    static let muted = Color(hex: 0xA8ADA6)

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

extension Color {
    init(hex: UInt32, alpha: Double = 1) {
        let red = Double((hex >> 16) & 0xFF) / 255
        let green = Double((hex >> 8) & 0xFF) / 255
        let blue = Double(hex & 0xFF) / 255
        self.init(.sRGB, red: red, green: green, blue: blue, opacity: alpha)
    }
}

#if DEBUG
#Preview("Ambient HUD") {
    AmbientHUDView(
        snapshot: HUDSnapshot(
            presence: .activeLocal,
            windowLine: "Observing: Arc · AXUIElement",
            sessionLine: "Speculative decoding · Arc + Cursor",
            concepts: [HUDConceptRow(node: .make())],
            selectedIndex: 0
        )
    )
    .padding()
    .background(Color.black)
}
#endif
