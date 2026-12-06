import SwiftUI
import CortexBridge

public struct GraphStudioView: View {
    @StateObject private var model: GraphStudioModel
    private let vaultPath: @MainActor () -> String?

    public init(client: CortexCoreClient, vaultPath: @escaping @MainActor () -> String? = { nil }) {
        _model = StateObject(wrappedValue: GraphStudioModel(client: client))
        self.vaultPath = vaultPath
    }

    public var body: some View {
        NavigationSplitView {
            List(selection: Binding<StudioSection?>(
                get: { model.section },
                set: { section in
                    if let section { model.section = section }
                }
            )) {
                ForEach(StudioSection.allCases) { section in
                    Label(section.title, systemImage: section.symbol)
                        .tag(Optional(section))
                }
            }
            .listStyle(.sidebar)
            .navigationSplitViewColumnWidth(min: 196, ideal: 220, max: 260)
            .navigationTitle("Cortex")
        } detail: {
            VStack(spacing: 0) {
                if let banner = model.banner {
                    Text(banner)
                        .font(.callout)
                        .foregroundStyle(Color(studioHex: 0xF4F1EA))
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)
                        .background(Color(studioHex: 0x9BE7C4).opacity(0.14))
                }
                detail
            }
        }
        .toolbar {
            ToolbarItemGroup {
                Button("Refresh") {
                    Task { await model.refresh() }
                }
                if model.section == .explorer {
                    Button("Export canvas") {
                        Task { await model.exportSession() }
                    }
                }
                if model.section == .path {
                    Button("Export path") {
                        Task { await model.exportPath() }
                    }
                }
            }
        }
        .onChange(of: model.searchText) { _, _ in
            model.noteSearchChanged()
        }
        .task {
            await model.loadIfNeeded()
        }
        .preferredColorScheme(.dark)
        .frame(minWidth: 960, minHeight: 640)
    }

    @ViewBuilder
    private var detail: some View {
        if model.snapshot == nil {
            ContentUnavailableView(
                model.isLoading ? "Loading the graph" : "Knowledge core is offline",
                systemImage: "point.3.connected.trianglepath.dotted",
                description: Text(model.isLoading
                    ? "Reading the local knowledge graph."
                    : "Start cortex-server, or check ~/.cortex/cortex.sock.")
            )
        } else {
            switch model.section {
            case .explorer:
                explorer
            case .heatmap:
                MasteryHeatmap(model: model)
            case .holes:
                StructuralHolesView(model: model)
            case .path:
                PathBuilderView(model: model, vaultPath: vaultPath())
            case .audit:
                AuditInspector(model: model)
            }
        }
    }

    private var explorer: some View {
        VStack(spacing: 0) {
            filterBar
            HStack(spacing: 0) {
                ZStack {
                    if model.displayNodes.isEmpty {
                        ContentUnavailableView(
                            "Nothing matches these filters",
                            systemImage: "line.3.horizontal.decrease.circle",
                            description: Text("Widen the type, mastery, domain, or edge filters.")
                        )
                    } else if model.canvasNodes.isEmpty {
                        ProgressView("Laying out the graph")
                    } else {
                        GraphCanvas(
                            nodes: model.canvasNodes,
                            edges: model.canvasEdges,
                            onSelect: { id in Task { await model.select(id) } },
                            onMove: { id, x, y in model.moveNode(id: id, x: x, y: y) }
                        )
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                Divider()
                NodeInspector(model: model, vaultPath: vaultPath())
                    .frame(width: 300)
            }
            sessionScrubber
        }
    }

    private var filterBar: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                Picker("Layout", selection: Binding(
                    get: { model.layoutMode },
                    set: { model.setLayout($0) }
                )) {
                    ForEach(LayoutMode.allCases) { mode in
                        Text(mode.title).tag(mode)
                    }
                }
                .pickerStyle(.segmented)
                .frame(width: 168)

                Menu {
                    Button("All types") { model.resetTypes() }
                    Divider()
                    ForEach(NodeType.allCases, id: \.self) { type in
                        Button {
                            model.toggleType(type)
                        } label: {
                            if model.nodeTypes.contains(type) {
                                Label(type.displayTitle, systemImage: "checkmark")
                            } else {
                                Text(type.displayTitle)
                            }
                        }
                    }
                } label: {
                    Text("Types")
                }

                Menu {
                    Button("All mastery") { model.resetMastery() }
                    Divider()
                    ForEach(MasteryState.allCases, id: \.self) { state in
                        Button {
                            model.toggleMastery(state)
                        } label: {
                            if model.mastery.contains(state) {
                                Label(state.displayTitle, systemImage: "checkmark")
                            } else {
                                Text(state.displayTitle)
                            }
                        }
                    }
                } label: {
                    Text("Mastery")
                }

                Menu {
                    Button("All domains") { model.setDomain(nil) }
                    Divider()
                    ForEach(model.domains, id: \.self) { tag in
                        Button {
                            model.setDomain(tag)
                        } label: {
                            if model.domain == tag {
                                Label(tag, systemImage: "checkmark")
                            } else {
                                Text(tag)
                            }
                        }
                    }
                } label: {
                    Text(model.domain ?? "Domain")
                }

                TextField("Search concepts", text: $model.searchText)
                    .textFieldStyle(.roundedBorder)
                    .frame(width: 200)
                    .onSubmit { Task { await model.submitSearch() } }

                Menu {
                    ForEach(RelationPreset.allCases) { preset in
                        Button(preset.title) { model.apply(preset) }
                    }
                    Divider()
                    ForEach(RelationType.allCases, id: \.self) { relation in
                        Button {
                            model.toggleRelation(relation)
                        } label: {
                            if model.relations.contains(relation) {
                                Label(relation.displayTitle, systemImage: "checkmark")
                            } else {
                                Text(relation.displayTitle)
                            }
                        }
                    }
                } label: {
                    Text(model.relationMenuTitle)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
        }
        .background(Color(studioHex: 0x171A17))
    }

    @ViewBuilder
    private var sessionScrubber: some View {
        if !model.orderedSessions.isEmpty {
            HStack(spacing: 10) {
                Text(model.scrubberLabel)
                    .font(.caption)
                    .foregroundStyle(Color(studioHex: 0xA8ADA6))
                    .lineLimit(1)
                    .frame(width: 220, alignment: .leading)
                Slider(
                    value: Binding(get: { model.scrubberPosition }, set: { model.setScrubber($0) }),
                    in: 0...Double(model.orderedSessions.count),
                    step: 1
                )
                Button("All") { model.clearSession() }
                    .controlSize(.small)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(Color(studioHex: 0x171A17))
        }
    }
}

struct NodeInspector: View {
    @ObservedObject var model: GraphStudioModel
    var vaultPath: String?

    var body: some View {
        ScrollView {
            if let node = model.selectedNode {
                VStack(alignment: .leading, spacing: 12) {
                    Text(node.displayName)
                        .font(.title3.weight(.semibold))
                        .foregroundStyle(Color(studioHex: 0xF4F1EA))
                    Text("\(node.nodeType.displayTitle) · \(node.lifecycleState.displayTitle) · \(node.masteryState.displayTitle)")
                        .font(.caption)
                        .foregroundStyle(Color(studioHex: 0xA8ADA6))
                    if let domain = node.domainTag {
                        Text(domain)
                            .font(.caption)
                            .foregroundStyle(Color(studioHex: 0xE6B15A))
                    }
                    HStack {
                        metric("PIG", StudioFormat.pig(node.pigScore))
                        metric("Seen", "\(node.sightingCount)×")
                        metric("Apps", "\(node.distinctAppsCount)")
                    }
                    if let summary = node.summaryShort, !summary.isEmpty {
                        Text(summary)
                            .font(.callout)
                            .foregroundStyle(Color(studioHex: 0xF4F1EA))
                    }
                    if let bridge = node.vaultBridgeMd, !bridge.isEmpty {
                        Text(bridge)
                            .font(.callout)
                            .foregroundStyle(Color(studioHex: 0x9BE7C4))
                    }
                    actionRow
                    aliases
                    readings
                }
                .padding(14)
                .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                ContentUnavailableView(
                    "Select a concept",
                    systemImage: "circle.circle",
                    description: Text("Tap a node to promote it, mark it mastered, or open it in Obsidian.")
                )
                .padding(.top, 40)
            }
        }
        .background(Color(studioHex: 0x141714))
    }

    private var actionRow: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Button("Promote") { Task { await model.promoteSelected() } }
                Button("Mastered") { Task { await model.masterSelected() } }
                Button("Dismiss") { Task { await model.dismissSelected() } }
            }
            HStack {
                Button("Open") { model.openSelected(vaultPath: vaultPath) }
                Button("Path") {
                    if let node = model.selectedNode {
                        Task { await model.focusPath(for: node) }
                    }
                }
                Button("Refresh") { Task { await model.refreshSelectedSynthesis() } }
            }
        }
        .buttonStyle(.bordered)
        .controlSize(.small)
    }

    @ViewBuilder
    private var aliases: some View {
        let aliases = model.neighborhood?.aliases ?? []
        VStack(alignment: .leading, spacing: 6) {
            Text("Merged aliases")
                .font(.caption.weight(.semibold))
                .foregroundStyle(Color(studioHex: 0xA8ADA6))
            if aliases.isEmpty {
                Text("No aliases on this node.")
                    .font(.caption)
                    .foregroundStyle(Color(studioHex: 0xA8ADA6))
            } else {
                ForEach(aliases) { alias in
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(alias.aliasDisplay)
                                .font(.callout)
                            Text("\(alias.source) · \(Int((alias.confidence * 100).rounded()))%")
                                .font(.caption2)
                                .foregroundStyle(Color(studioHex: 0xA8ADA6))
                        }
                        Spacer()
                        Button("Split") { Task { await model.split(alias) } }
                            .controlSize(.small)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private var readings: some View {
        let items = model.neighborhood?.readingItems ?? []
        if !items.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                Text("Reading")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(Color(studioHex: 0xA8ADA6))
                ForEach(items) { item in
                    VStack(alignment: .leading, spacing: 2) {
                        if let url = URL(string: item.url), url.scheme != nil {
                            Link(item.title, destination: url)
                        } else {
                            Text(item.title)
                        }
                        Text("\(item.rung.displayTitle) · \(item.venue)")
                            .font(.caption2)
                            .foregroundStyle(Color(studioHex: 0xA8ADA6))
                    }
                }
            }
        }
    }

    private func metric(_ title: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title)
                .font(.caption2)
                .foregroundStyle(Color(studioHex: 0xA8ADA6))
            Text(value)
                .font(.callout.monospacedDigit())
                .foregroundStyle(Color(studioHex: 0xF4F1EA))
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
