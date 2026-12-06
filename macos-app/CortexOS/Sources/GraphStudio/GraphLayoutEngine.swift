import Foundation
#if canImport(Darwin)
import Darwin
#endif

struct GraphPoint: Equatable, Sendable {
    var x: Double
    var y: Double
}

enum GraphLayoutEngine {
    static let worldWidth = 1200.0
    static let worldHeight = 800.0

    struct Link: Sendable {
        var source: Int
        var target: Int
    }

    static func layout(
        ids: [String],
        links: [Link],
        mode: LayoutMode,
        centerID: String?
    ) -> [String: GraphPoint] {
        switch mode {
        case .force:
            return force(ids: ids, links: links)
        case .radial:
            return radial(ids: ids, links: links, centerID: centerID)
        }
    }

    private static func force(ids: [String], links: [Link]) -> [String: GraphPoint] {
        let count = ids.count
        guard count > 0 else { return [:] }
        if count == 1 {
            return [ids[0]: GraphPoint(x: worldWidth / 2, y: worldHeight / 2)]
        }
        var xs = [Double](repeating: 0, count: count)
        var ys = [Double](repeating: 0, count: count)
        let cx = worldWidth / 2
        let cy = worldHeight / 2
        let ring = min(worldWidth, worldHeight) * 0.32
        for index in 0..<count {
            let angle = (Double(index) / Double(count)) * Double.pi * 2
            xs[index] = cx + cos(angle) * ring
            ys[index] = cy + sin(angle) * ring
        }
        let area = worldWidth * worldHeight
        let k = sqrt(area / Double(count))
        let iterations = 120
        let margin = 40.0
        var dispX = [Double](repeating: 0, count: count)
        var dispY = [Double](repeating: 0, count: count)
        for iteration in 0..<iterations {
            let temperature = (min(worldWidth, worldHeight) / 8.0) * (1.0 - Double(iteration) / Double(iterations))
            for index in 0..<count {
                dispX[index] = 0
                dispY[index] = 0
            }
            if count < 240 {
                for left in 0..<count {
                    for right in (left + 1)..<count {
                        var dx = xs[left] - xs[right]
                        var dy = ys[left] - ys[right]
                        var distance = hypot(dx, dy)
                        if distance < 0.01 {
                            distance = 0.01
                            dx = 1
                            dy = 0
                        }
                        let repulsion = (k * k) / distance
                        let ox = (dx / distance) * repulsion
                        let oy = (dy / distance) * repulsion
                        dispX[left] += ox
                        dispY[left] += oy
                        dispX[right] -= ox
                        dispY[right] -= oy
                    }
                }
            }
            for link in links {
                guard link.source >= 0, link.target >= 0, link.source < count, link.target < count else { continue }
                var dx = xs[link.source] - xs[link.target]
                var dy = ys[link.source] - ys[link.target]
                var distance = hypot(dx, dy)
                if distance < 0.01 {
                    distance = 0.01
                    dx = 1
                    dy = 0
                }
                let attraction = (distance * distance) / k
                let ox = (dx / distance) * attraction
                let oy = (dy / distance) * attraction
                dispX[link.source] -= ox
                dispY[link.source] -= oy
                dispX[link.target] += ox
                dispY[link.target] += oy
            }
            for index in 0..<count {
                let distance = max(hypot(dispX[index], dispY[index]), 0.01)
                let limited = min(distance, max(temperature, 0.4))
                xs[index] += (dispX[index] / distance) * limited
                ys[index] += (dispY[index] / distance) * limited
                xs[index] = min(max(xs[index], margin), worldWidth - margin)
                ys[index] = min(max(ys[index], margin), worldHeight - margin)
            }
        }
        var result: [String: GraphPoint] = [:]
        for index in 0..<count {
            result[ids[index]] = GraphPoint(x: xs[index], y: ys[index])
        }
        return result
    }

    private static func radial(ids: [String], links: [Link], centerID: String?) -> [String: GraphPoint] {
        let count = ids.count
        guard count > 0 else { return [:] }
        let centerIndex = centerID.flatMap { ids.firstIndex(of: $0) } ?? 0
        var adjacency = Array(repeating: [Int](), count: count)
        for link in links {
            guard link.source >= 0, link.target >= 0, link.source < count, link.target < count else { continue }
            adjacency[link.source].append(link.target)
            adjacency[link.target].append(link.source)
        }
        var hop = Array(repeating: -1, count: count)
        hop[centerIndex] = 0
        var queue = [centerIndex]
        var cursor = 0
        while cursor < queue.count {
            let current = queue[cursor]
            cursor += 1
            for next in adjacency[current] where hop[next] == -1 {
                hop[next] = hop[current] + 1
                queue.append(next)
            }
        }
        let maxHop = max(hop.max() ?? 0, 1)
        var buckets = Array(repeating: [Int](), count: maxHop + 1)
        var orphans: [Int] = []
        for index in 0..<count {
            if hop[index] < 0 {
                orphans.append(index)
            } else if index != centerIndex {
                buckets[hop[index]].append(index)
            }
        }
        var result: [String: GraphPoint] = [:]
        result[ids[centerIndex]] = GraphPoint(x: worldWidth / 2, y: worldHeight / 2)
        for depth in 1...maxHop {
            let ring = buckets[depth]
            place(ring, radius: 90.0 + Double(depth) * 120.0, ids: ids, into: &result)
        }
        place(orphans, radius: 90.0 + Double(maxHop + 1) * 120.0, ids: ids, into: &result)
        return result
    }

    private static func place(_ indexes: [Int], radius: Double, ids: [String], into result: inout [String: GraphPoint]) {
        guard !indexes.isEmpty else { return }
        let clamped = min(radius, min(worldWidth, worldHeight) / 2.0 - 36.0)
        for (offset, index) in indexes.enumerated() {
            let angle = (Double(offset) / Double(indexes.count)) * Double.pi * 2 - Double.pi / 2
            result[ids[index]] = GraphPoint(
                x: worldWidth / 2 + cos(angle) * clamped,
                y: worldHeight / 2 + sin(angle) * clamped
            )
        }
    }
}

enum LayoutMode: String, CaseIterable, Identifiable, Hashable, Sendable {
    case force
    case radial

    var id: String { rawValue }

    var title: String {
        switch self {
        case .force: return "Force"
        case .radial: return "Radial"
        }
    }
}
