import SwiftUI
import CortexBridge

struct SessionFilterNote: View {
    @ObservedObject var model: GraphStudioModel

    var body: some View {
        if let label = model.activeSessionLabel {
            HStack {
                Text(label)
                    .font(.caption)
                    .foregroundStyle(Color(studioHex: 0xA8ADA6))
                Button("All sessions") { model.clearSession() }
                    .controlSize(.small)
            }
            .padding(.horizontal, 16)
            .padding(.top, 10)
        }
    }
}

struct MasteryHeatmap: View {
    @ObservedObject var model: GraphStudioModel

    private struct HeatGroup: Identifiable {
        var domain: String
        var nodes: [NodeRecord]
        var id: String { domain }
    }

    private var groups: [HeatGroup] {
        let grouped = Dictionary(grouping: model.filteredNodes) { node in
            node.domainTag ?? "Untagged"
        }
        return grouped.keys.sorted().map { key in
            let nodes = (grouped[key] ?? []).sorted { lhs, rhs in
                if lhs.masteryState.heat != rhs.masteryState.heat {
                    return lhs.masteryState.heat > rhs.masteryState.heat
                }
                return lhs.displayName < rhs.displayName
            }
            return HeatGroup(domain: key, nodes: nodes)
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                SessionFilterNote(model: model)
                legend
                if groups.isEmpty {
                    ContentUnavailableView(
                        "No concepts to heat-map",
                        systemImage: "square.grid.3x3",
                        description: Text("Capture a session or widen the filters.")
                    )
                    .padding(.top, 24)
                } else {
                    ForEach(groups) { group in
                        VStack(alignment: .leading, spacing: 8) {
                            Text(group.domain)
                                .font(.headline)
                                .foregroundStyle(Color(studioHex: 0xF4F1EA))
                            LazyVGrid(columns: [GridItem(.adaptive(minimum: 108, maximum: 160), spacing: 8)], spacing: 8) {
                                ForEach(group.nodes) { node in
                                    Button {
                                        Task { await model.focusExplorer(node) }
                                    } label: {
                                        VStack(alignment: .leading, spacing: 4) {
                                            Text(node.displayName)
                                                .font(.caption.weight(.semibold))
                                                .foregroundStyle(Color(studioHex: 0x101311))
                                                .lineLimit(2)
                                                .multilineTextAlignment(.leading)
                                            Text(node.masteryState.displayTitle)
                                                .font(.caption2)
                                                .foregroundStyle(Color(studioHex: 0x101311).opacity(0.8))
                                        }
                                        .padding(8)
                                        .frame(maxWidth: .infinity, minHeight: 64, alignment: .topLeading)
                                        .background(Color(studioHex: StudioColor.mastery(node.masteryState)), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                        }
                    }
                    .padding(.horizontal, 16)
                }
            }
            .padding(.bottom, 20)
        }
    }

    private var legend: some View {
        HStack(spacing: 10) {
            ForEach(MasteryState.allCases, id: \.self) { state in
                HStack(spacing: 4) {
                    Circle()
                        .fill(Color(studioHex: StudioColor.mastery(state)))
                        .frame(width: 8, height: 8)
                    Text(state.displayTitle)
                        .font(.caption2)
                        .foregroundStyle(Color(studioHex: 0xA8ADA6))
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 12)
    }
}

struct StructuralHolesView: View {
    @ObservedObject var model: GraphStudioModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                SessionFilterNote(model: model)
                sectionTitle("Bridge concepts")
                if model.holes.isEmpty {
                    Text("No structural holes yet. They appear once separate clusters share a concept.")
                        .font(.callout)
                        .foregroundStyle(Color(studioHex: 0xA8ADA6))
                        .padding(.horizontal, 16)
                } else {
                    ForEach(model.holes) { hole in
                        Button {
                            Task { await model.focusExplorer(hole.node) }
                        } label: {
                            VStack(alignment: .leading, spacing: 4) {
                                HStack {
                                    Text(hole.node.displayName)
                                        .font(.headline)
                                        .foregroundStyle(Color(studioHex: 0xF4F1EA))
                                    Spacer()
                                    Text(StudioFormat.pig(hole.betweennessScore))
                                        .font(.caption.monospacedDigit())
                                        .foregroundStyle(Color(studioHex: 0xE6B15A))
                                }
                                Text(hole.bridgeRationale)
                                    .font(.callout)
                                    .foregroundStyle(Color(studioHex: 0xF4F1EA).opacity(0.9))
                                    .multilineTextAlignment(.leading)
                                if !hole.connectedClusters.isEmpty {
                                    Text(hole.connectedClusters.joined(separator: " · "))
                                        .font(.caption)
                                        .foregroundStyle(Color(studioHex: 0x9BE7C4))
                                }
                            }
                            .padding(12)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(Color(studioHex: 0x1C211C), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                        }
                        .buttonStyle(.plain)
                        .padding(.horizontal, 16)
                    }
                }

                sectionTitle("Knowledge debt")
                if model.debt.isEmpty {
                    Text("No recurring blind spots in this slice of the graph.")
                        .font(.callout)
                        .foregroundStyle(Color(studioHex: 0xA8ADA6))
                        .padding(.horizontal, 16)
                } else {
                    ForEach(model.debt) { item in
                        Button {
                            Task { await model.focusPath(for: item.node) }
                        } label: {
                            VStack(alignment: .leading, spacing: 4) {
                                HStack {
                                    Text(item.node.displayName)
                                        .font(.headline)
                                        .foregroundStyle(Color(studioHex: 0xF4F1EA))
                                    Spacer()
                                    Text(item.node.masteryState.displayTitle)
                                        .font(.caption)
                                        .foregroundStyle(Color(studioHex: 0xE6B15A))
                                }
                                Text(item.reason)
                                    .font(.callout)
                                    .foregroundStyle(Color(studioHex: 0xF4F1EA).opacity(0.9))
                                    .multilineTextAlignment(.leading)
                            }
                            .padding(12)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(Color(studioHex: 0x1C211C), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                        }
                        .buttonStyle(.plain)
                        .padding(.horizontal, 16)
                    }
                }
            }
            .padding(.bottom, 20)
        }
    }

    private func sectionTitle(_ title: String) -> some View {
        Text(title)
            .font(.title3.weight(.semibold))
            .foregroundStyle(Color(studioHex: 0xF4F1EA))
            .padding(.horizontal, 16)
            .padding(.top, 8)
    }
}

struct PathBuilderView: View {
    @ObservedObject var model: GraphStudioModel
    var vaultPath: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            SessionFilterNote(model: model)
            HStack {
                TextField("Concept to learn", text: $model.pathQuery)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { Task { await model.searchPathTarget() } }
                Button("Build path") { Task { await model.searchPathTarget() } }
                Button("Export canvas") { Task { await model.exportPath() } }
                    .disabled(model.pathTargetID == nil && model.path.isEmpty)
            }
            .padding(16)

            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    if !model.pathSuggestions.isEmpty {
                        Text("Start from")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(Color(studioHex: 0xA8ADA6))
                        ForEach(model.pathSuggestions) { node in
                            Button {
                                model.pathQuery = node.displayName
                                Task { await model.buildPath(targetID: node.nodeId) }
                            } label: {
                                HStack {
                                    Text(node.displayName)
                                        .foregroundStyle(Color(studioHex: 0xF4F1EA))
                                    Spacer()
                                    Text("PIG \(StudioFormat.pig(node.pigScore))")
                                        .font(.caption.monospacedDigit())
                                        .foregroundStyle(Color(studioHex: 0xA8ADA6))
                                }
                            }
                            .buttonStyle(.plain)
                        }
                    }

                    if model.path.isEmpty {
                        ContentUnavailableView(
                            "No path yet",
                            systemImage: "point.topleft.down.curvedto.point.bottomright.up",
                            description: Text("Pick a concept. The plan starts from what you already know and ends at the target.")
                        )
                        .padding(.top, 12)
                    } else {
                        Text("Study order")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(Color(studioHex: 0xA8ADA6))
                            .padding(.top, 8)
                        ForEach(Array(model.path.enumerated()), id: \.offset) { index, node in
                            HStack(alignment: .top, spacing: 10) {
                                Text("\(index + 1)")
                                    .font(.caption.monospacedDigit().weight(.semibold))
                                    .foregroundStyle(Color(studioHex: 0x101311))
                                    .frame(width: 22, height: 22)
                                    .background(Color(studioHex: StudioColor.mastery(node.masteryState)), in: Circle())
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(node.displayName)
                                        .font(.body.weight(.medium))
                                        .foregroundStyle(Color(studioHex: 0xF4F1EA))
                                    Text("\(node.masteryState.displayTitle) · \(node.nodeType.displayTitle)")
                                        .font(.caption)
                                        .foregroundStyle(Color(studioHex: 0xA8ADA6))
                                    if let summary = node.summaryShort, !summary.isEmpty {
                                        Text(summary)
                                            .font(.caption)
                                            .foregroundStyle(Color(studioHex: 0xF4F1EA).opacity(0.85))
                                    }
                                }
                                Spacer()
                                if node.vaultRelPath != nil {
                                    Button("Open") {
                                        if let relative = node.vaultRelPath {
                                            _ = ObsidianDeepLink.openInObsidian(vaultPath: vaultPath, relativeFile: relative)
                                        }
                                    }
                                    .controlSize(.small)
                                }
                            }
                            .padding(.vertical, 4)
                        }
                    }
                }
                .padding(.horizontal, 16)
                .padding(.bottom, 20)
            }
        }
    }
}

struct AuditInspector: View {
    @ObservedObject var model: GraphStudioModel

    var body: some View {
        VStack(spacing: 0) {
            Picker("Log", selection: $model.auditPane) {
                ForEach(AuditPane.allCases) { pane in
                    Text(pane.title).tag(pane)
                }
            }
            .pickerStyle(.segmented)
            .padding(12)
            .frame(maxWidth: 360)

            switch model.auditPane {
            case .outbound:
                outbound
            case .blocked:
                blocked
            }
        }
    }

    private var outbound: some View {
        HStack(spacing: 0) {
            VStack(spacing: 0) {
                TextField("Search provider, model, or payload", text: $model.auditQuery)
                    .textFieldStyle(.roundedBorder)
                    .padding(10)
                List(selection: $model.selectedAuditID) {
                    ForEach(model.visibleAudit) { entry in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(entry.modelName.map { "\(entry.provider) · \($0)" } ?? entry.provider)
                                .font(.callout.weight(.medium))
                            Text(StudioFormat.time(entry.sentAt))
                                .font(.caption)
                                .foregroundStyle(Color(studioHex: 0xA8ADA6))
                            Text("\(entry.inputTokens) in · \(entry.outputTokens) out · \(StudioFormat.money(entry.estimatedCostUsd))")
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(Color(studioHex: 0xE6B15A))
                        }
                        .tag(Optional(entry.auditId))
                    }
                }
                .listStyle(.inset)
            }
            .frame(minWidth: 280, idealWidth: 340, maxWidth: 400)
            Divider()
            ScrollView {
                if let entry = model.selectedAudit {
                    VStack(alignment: .leading, spacing: 8) {
                        Text(StudioFormat.time(entry.sentAt))
                            .font(.caption)
                            .foregroundStyle(Color(studioHex: 0xA8ADA6))
                        Text("\(entry.inputTokens) input tokens · \(entry.outputTokens) output tokens · \(StudioFormat.money(entry.estimatedCostUsd))")
                            .font(.callout)
                        Text(StudioFormat.prettyJSON(entry.payloadJson))
                            .font(.system(.body, design: .monospaced))
                            .foregroundStyle(Color(studioHex: 0xF4F1EA))
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .padding(16)
                } else {
                    ContentUnavailableView(
                        "No outbound calls",
                        systemImage: "doc.text.magnifyingglass",
                        description: Text("Cloud payloads show up here after an enrichment runs.")
                    )
                }
            }
        }
    }

    private var blocked: some View {
        Group {
            if model.blockedUnavailable && model.blocked.isEmpty {
                ContentUnavailableView(
                    "Blocked captures are unavailable",
                    systemImage: "hand.raised",
                    description: Text("The core does not report the privacy firewall log yet.")
                )
            } else if model.blocked.isEmpty {
                ContentUnavailableView(
                    "Nothing was blocked",
                    systemImage: "checkmark.shield",
                    description: Text("Password managers, banks, messengers, and secret files stay off the graph.")
                )
            } else {
                List(model.blocked) { event in
                    VStack(alignment: .leading, spacing: 3) {
                        Text(event.appName)
                            .font(.body.weight(.medium))
                        Text(event.reason)
                            .font(.callout)
                            .foregroundStyle(Color(studioHex: 0xE6B15A))
                        Text("\(event.bundleId) · \(StudioFormat.time(event.observedAt))")
                            .font(.caption)
                            .foregroundStyle(Color(studioHex: 0xA8ADA6))
                        if let locator = event.sourceLocator, !locator.isEmpty {
                            Text(locator)
                                .font(.caption)
                                .foregroundStyle(Color(studioHex: 0xA8ADA6))
                                .lineLimit(1)
                        }
                    }
                    .padding(.vertical, 4)
                }
                .listStyle(.inset)
            }
        }
    }
}
