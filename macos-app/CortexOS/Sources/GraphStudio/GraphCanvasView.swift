import SwiftUI

struct GraphCanvas: View {
    var nodes: [StudioCanvasNode]
    var edges: [StudioCanvasEdge]
    var onSelect: (String) -> Void
    var onMove: (String, Double, Double) -> Void

    @State private var scale: CGFloat = 1
    @State private var pinchOrigin: CGFloat = 1
    @State private var offset: CGSize = .zero
    @State private var drag: CanvasDrag?

    var body: some View {
        GeometryReader { geo in
            ZStack(alignment: .bottomLeading) {
                Canvas { context, size in
                    let ink = Path(CGRect(origin: .zero, size: size))
                    context.fill(ink, with: .color(Color(studioHex: 0x101311)))
                    for edge in edges {
                        var path = Path()
                        let start = viewPoint(x: edge.x1, y: edge.y1, size: size)
                        let end = viewPoint(x: edge.x2, y: edge.y2, size: size)
                        path.move(to: start)
                        if edge.curved {
                            let mid = CGPoint(
                                x: (start.x + end.x) / 2 + (end.y - start.y) * 0.12,
                                y: (start.y + end.y) / 2 + (start.x - end.x) * 0.12
                            )
                            path.addQuadCurve(to: end, control: mid)
                        } else {
                            path.addLine(to: end)
                        }
                        context.stroke(path, with: .color(Color(studioHex: edge.color).opacity(0.85)), lineWidth: 1.15)
                    }
                    for node in nodes {
                        let center = viewPoint(x: node.x, y: node.y, size: size)
                        let radius = CGFloat(node.radius) * scale
                        let rect = CGRect(x: center.x - radius, y: center.y - radius, width: radius * 2, height: radius * 2)
                        let circle = Path(ellipseIn: rect)
                        context.fill(circle, with: .color(Color(studioHex: node.fill)))
                        context.stroke(
                            circle,
                            with: .color(Color(studioHex: node.ring)),
                            lineWidth: node.selected ? 2.4 : 1
                        )
                        if node.label {
                            let title = truncated(node.title)
                            let text = Text(title)
                                .font(.system(size: 11, weight: node.selected ? .semibold : .regular))
                                .foregroundStyle(Color(studioHex: 0xF4F1EA))
                            context.draw(text, at: CGPoint(x: center.x, y: center.y + radius + 8), anchor: .top)
                        }
                    }
                }
                .gesture(dragGesture(in: geo.size))
                .simultaneousGesture(magnifyGesture)

                HStack(spacing: 6) {
                    Button("−") { setScale(scale - 0.15) }
                    Button("Fit") {
                        setScale(1)
                        offset = .zero
                    }
                    Button("+") { setScale(scale + 0.15) }
                    Text("\(nodes.count) shown")
                        .font(.caption)
                        .foregroundStyle(Color(studioHex: 0xA8ADA6))
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .padding(10)
            }
        }
        .background(Color(studioHex: 0x101311))
    }

    private var magnifyGesture: some Gesture {
        MagnifyGesture()
            .onChanged { value in
                scale = min(2.8, max(0.35, pinchOrigin * value.magnification))
            }
            .onEnded { _ in
                pinchOrigin = scale
            }
    }

    private func setScale(_ value: CGFloat) {
        scale = min(2.8, max(0.35, value))
        pinchOrigin = scale
    }

    private func dragGesture(in size: CGSize) -> some Gesture {
        DragGesture(minimumDistance: 0)
            .onChanged { value in
                if drag == nil {
                    let world = worldPoint(value.startLocation, size: size)
                    if let id = hit(world), let node = nodes.first(where: { $0.id == id }) {
                        drag = .node(id: id, origin: GraphPoint(x: node.x, y: node.y))
                    } else {
                        drag = .pan(origin: offset)
                    }
                }
                switch drag {
                case .pan(let origin):
                    offset = CGSize(
                        width: origin.width + value.translation.width,
                        height: origin.height + value.translation.height
                    )
                case .node(let id, let origin):
                    let dx = Double(value.translation.width / max(scale, 0.2))
                    let dy = Double(value.translation.height / max(scale, 0.2))
                    onMove(id, origin.x + dx, origin.y + dy)
                case nil:
                    break
                }
            }
            .onEnded { value in
                let moved = (value.translation.width * value.translation.width + value.translation.height * value.translation.height).squareRoot()
                if moved < 4 {
                    let world = worldPoint(value.startLocation, size: size)
                    if let id = hit(world) {
                        onSelect(id)
                    }
                }
                drag = nil
            }
    }

    private func viewPoint(x: Double, y: Double, size: CGSize) -> CGPoint {
        let dx = (x - GraphLayoutEngine.worldWidth / 2) * Double(scale)
        let dy = (y - GraphLayoutEngine.worldHeight / 2) * Double(scale)
        return CGPoint(
            x: size.width / 2 + offset.width + CGFloat(dx),
            y: size.height / 2 + offset.height + CGFloat(dy)
        )
    }

    private func worldPoint(_ point: CGPoint, size: CGSize) -> CGPoint {
        let safe = max(scale, 0.2)
        let x = (point.x - size.width / 2 - offset.width) / safe
        let y = (point.y - size.height / 2 - offset.height) / safe
        return CGPoint(
            x: x + CGFloat(GraphLayoutEngine.worldWidth / 2),
            y: y + CGFloat(GraphLayoutEngine.worldHeight / 2)
        )
    }

    private func hit(_ world: CGPoint) -> String? {
        var best: String?
        var bestDistance = Double.greatestFiniteMagnitude
        for node in nodes {
            let dx = Double(world.x) - node.x
            let dy = Double(world.y) - node.y
            let distance = (dx * dx + dy * dy).squareRoot()
            if distance <= node.radius + 8, distance < bestDistance {
                best = node.id
                bestDistance = distance
            }
        }
        return best
    }

    private func truncated(_ title: String) -> String {
        if title.count <= 22 { return title }
        return String(title.prefix(21)) + "…"
    }
}

private enum CanvasDrag {
    case pan(origin: CGSize)
    case node(id: String, origin: GraphPoint)
}

extension Color {
    init(studioHex: UInt32) {
        let red = Double((studioHex >> 16) & 0xFF) / 255
        let green = Double((studioHex >> 8) & 0xFF) / 255
        let blue = Double(studioHex & 0xFF) / 255
        self.init(.sRGB, red: red, green: green, blue: blue)
    }
}
