import Foundation
import IOKit.ps

public enum ThermalLevel: String, Sendable, Codable, Equatable {
    case nominal
    case fair
    case serious
    case critical

    public var isPressured: Bool { self == .serious || self == .critical }
}

public enum PowerSource: String, Sendable, Codable, Equatable {
    case ac
    case battery
    case unknown
}

public enum MemoryPressureLevel: String, Sendable, Codable, Equatable {
    case normal
    case warning
    case critical

    public var isPressured: Bool { self == .warning || self == .critical }
}

public struct PressureDecision: Sendable, Equatable {
    public let allowsVisionOCR: Bool
    public let allowsMLXInference: Bool
    public let deferMLXToBatchQueue: Bool
}

/// PRD §4.4. Serious/critical thermal state, battery under 20% while unplugged,
/// or memory pressure pauses Tier-2 OCR and defers Stage-2 MLX. Tier-0 telemetry
/// is unaffected. `.fair` thermal state does not pause capture.
public enum ResourcePolicy {
    public static let lowBatteryPercent = 20.0

    public static func assess(
        thermal: ThermalLevel,
        powerSource: PowerSource,
        batteryPercent: Double?,
        memory: MemoryPressureLevel
    ) -> PressureDecision {
        let thermalPressure = thermal.isPressured
        let memoryPressure = memory.isPressured
        let batteryPressure: Bool
        if let batteryPercent, batteryPercent < lowBatteryPercent, powerSource != .ac {
            batteryPressure = true
        } else {
            batteryPressure = false
        }
        let throttle = thermalPressure || memoryPressure || batteryPressure
        return PressureDecision(
            allowsVisionOCR: !throttle,
            allowsMLXInference: !throttle,
            deferMLXToBatchQueue: throttle
        )
    }
}

public struct SystemPressureSnapshot: Sendable, Equatable {
    public let thermal: ThermalLevel
    public let powerSource: PowerSource
    public let batteryPercent: Double?
    public let isCharging: Bool
    public let memory: MemoryPressureLevel
    public let allowsVisionOCR: Bool
    public let allowsMLXInference: Bool
    public let deferMLXToBatchQueue: Bool
    public let sampledAt: Date

    public init(
        thermal: ThermalLevel,
        powerSource: PowerSource,
        batteryPercent: Double?,
        isCharging: Bool,
        memory: MemoryPressureLevel,
        sampledAt: Date = Date()
    ) {
        let decision = ResourcePolicy.assess(
            thermal: thermal,
            powerSource: powerSource,
            batteryPercent: batteryPercent,
            memory: memory
        )
        self.thermal = thermal
        self.powerSource = powerSource
        self.batteryPercent = batteryPercent
        self.isCharging = isCharging
        self.memory = memory
        self.allowsVisionOCR = decision.allowsVisionOCR
        self.allowsMLXInference = decision.allowsMLXInference
        self.deferMLXToBatchQueue = decision.deferMLXToBatchQueue
        self.sampledAt = sampledAt
    }

    func samePressure(as other: SystemPressureSnapshot) -> Bool {
        thermal == other.thermal
            && powerSource == other.powerSource
            && batteryPercent == other.batteryPercent
            && isCharging == other.isCharging
            && memory == other.memory
            && allowsVisionOCR == other.allowsVisionOCR
            && allowsMLXInference == other.allowsMLXInference
    }
}

/// Watches thermal state, battery percentage, and memory pressure. Wire
/// `setMemoryPressureHandler` to `MLXConceptExtractor.handleMemoryPressure`
/// so a warning unloads VRAM immediately, and pass `snapshot.allowsVisionOCR`
/// into `VisionOCRFallback.attempt`.
public final class ThermalBatteryGuard: @unchecked Sendable {
    public let changes: AsyncStream<SystemPressureSnapshot>

    private let continuation: AsyncStream<SystemPressureSnapshot>.Continuation
    private let queue = DispatchQueue(label: "os.cortex.perception.pressure")
    private let queueKey = DispatchSpecificKey<UInt8>()
    private let lock = NSLock()
    private var started = false
    private var stored: SystemPressureSnapshot
    private var tokens: [NSObjectProtocol] = []
    private var batteryTimer: DispatchSourceTimer?
    private var memorySource: (any DispatchSourceProtocol)?
    private var memoryHandler: (@Sendable (MemoryPressureLevel) -> Void)?

    public init() {
        let initial = SystemPressureSnapshot(
            thermal: ThermalLevel.current(),
            powerSource: .unknown,
            batteryPercent: nil,
            isCharging: false,
            memory: .normal
        )
        stored = initial
        queue.setSpecific(key: queueKey, value: 1)
        let pair = AsyncStream.makeStream(
            of: SystemPressureSnapshot.self,
            bufferingPolicy: .bufferingNewest(8)
        )
        changes = pair.stream
        continuation = pair.continuation
        pair.continuation.onTermination = { [weak self] _ in
            self?.stop()
        }
    }

    deinit {
        stop()
        continuation.finish()
    }

    public var snapshot: SystemPressureSnapshot {
        lock.lock()
        defer { lock.unlock() }
        return stored
    }

    public func setMemoryPressureHandler(_ handler: (@Sendable (MemoryPressureLevel) -> Void)?) {
        lock.lock()
        memoryHandler = handler
        lock.unlock()
    }

    public func start() {
        lock.lock()
        if started {
            lock.unlock()
            return
        }
        started = true
        lock.unlock()

        let thermal = NotificationCenter.default.addObserver(
            forName: ProcessInfo.thermalStateDidChangeNotification,
            object: nil,
            queue: nil
        ) { [weak self] _ in
            self?.queue.async { self?.refresh(force: false) }
        }
        let power = NotificationCenter.default.addObserver(
            forName: .NSProcessInfoPowerStateDidChange,
            object: nil,
            queue: nil
        ) { [weak self] _ in
            self?.queue.async { self?.refresh(force: false) }
        }
        let source = DispatchSource.makeMemoryPressureSource(eventMask: [.normal, .warning, .critical], queue: queue)
        source.setEventHandler { [weak self] in
            self?.handleMemory(source.data)
        }
        source.resume()

        let timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(deadline: .now() + .seconds(30), repeating: .seconds(30), leeway: .seconds(5))
        timer.setEventHandler { [weak self] in
            self?.refresh(force: false)
        }
        timer.resume()

        lock.lock()
        let stillRunning = started
        if stillRunning {
            tokens = [thermal, power]
            memorySource = source
            batteryTimer = timer
        }
        lock.unlock()
        if !stillRunning {
            timer.cancel()
            source.cancel()
            NotificationCenter.default.removeObserver(thermal)
            NotificationCenter.default.removeObserver(power)
            return
        }

        queue.async { [weak self] in
            self?.refresh(force: true)
        }
    }

    public func stop() {
        lock.lock()
        started = false
        let tokens = self.tokens
        self.tokens = []
        let timer = batteryTimer
        batteryTimer = nil
        let source = memorySource
        memorySource = nil
        lock.unlock()
        timer?.cancel()
        source?.cancel()
        for token in tokens {
            NotificationCenter.default.removeObserver(token)
        }
    }

    @discardableResult
    public func refresh() -> SystemPressureSnapshot {
        if DispatchQueue.getSpecific(key: queueKey) == 1 {
            return refresh(force: true)
        }
        return queue.sync { self.refresh(force: true) }
    }

    @discardableResult
    private func refresh(force: Bool) -> SystemPressureSnapshot {
        let power = BatteryProbe.read()
        let next = SystemPressureSnapshot(
            thermal: ThermalLevel.current(),
            powerSource: power.source,
            batteryPercent: power.percent,
            isCharging: power.charging,
            memory: .normal,
            sampledAt: Date()
        )
        return publish(next, force: force, replaceMemory: false)
    }

    private func handleMemory(_ event: DispatchSource.MemoryPressureEvent) {
        let level: MemoryPressureLevel
        if event.contains(.critical) {
            level = .critical
        } else if event.contains(.warning) {
            level = .warning
        } else {
            level = .normal
        }
        let power = BatteryProbe.read()
        let next = SystemPressureSnapshot(
            thermal: ThermalLevel.current(),
            powerSource: power.source,
            batteryPercent: power.percent,
            isCharging: power.charging,
            memory: level,
            sampledAt: Date()
        )
        _ = publish(next, force: true, replaceMemory: true)
        guard level.isPressured else { return }
        lock.lock()
        let handler = memoryHandler
        lock.unlock()
        handler?(level)
    }

    private func publish(_ next: SystemPressureSnapshot, force: Bool, replaceMemory: Bool) -> SystemPressureSnapshot {
        lock.lock()
        let merged = SystemPressureSnapshot(
            thermal: next.thermal,
            powerSource: next.powerSource,
            batteryPercent: next.batteryPercent,
            isCharging: next.isCharging,
            memory: replaceMemory ? next.memory : stored.memory,
            sampledAt: next.sampledAt
        )
        let changed = force || !stored.samePressure(as: merged)
        if changed { stored = merged }
        let value = stored
        lock.unlock()
        if changed { continuation.yield(value) }
        return value
    }
}

extension ThermalLevel {
    static func current() -> ThermalLevel {
        switch ProcessInfo.processInfo.thermalState {
        case .nominal: return .nominal
        case .fair: return .fair
        case .serious: return .serious
        case .critical: return .critical
        @unknown default: return .serious
        }
    }
}

private enum BatteryProbe {
    struct Reading {
        var source: PowerSource
        var percent: Double?
        var charging: Bool
    }

    static func read() -> Reading {
        guard let snapshot = IOPSCopyPowerSourcesInfo()?.takeRetainedValue() else {
            return Reading(source: .unknown, percent: nil, charging: false)
        }
        guard let list = IOPSCopyPowerSourcesList(snapshot)?.takeRetainedValue() else {
            return Reading(source: .unknown, percent: nil, charging: false)
        }
        let items = list as NSArray
        var chosen: [String: Any]?
        var fallback: [String: Any]?
        for case let item as CFTypeRef in items {
            guard let description = IOPSGetPowerSourceDescription(snapshot, item)?.takeUnretainedValue() else { continue }
            let info = dictionary(description)
            if info.isEmpty { continue }
            fallback = fallback ?? info
            let transport = (info[kIOPSTransportTypeKey as String] as? String)?.lowercased()
            if transport == (kIOPSInternalType as String).lowercased() || transport == "internal" {
                chosen = info
                break
            }
        }
        guard let info = chosen ?? fallback else {
            return Reading(source: .ac, percent: nil, charging: false)
        }
        let state = info[kIOPSPowerSourceStateKey as String] as? String
        let source: PowerSource
        if state == (kIOPSBatteryPowerValue as String) {
            source = .battery
        } else if state == (kIOPSACPowerValue as String) {
            source = .ac
        } else {
            source = .unknown
        }
        let current = number(info[kIOPSCurrentCapacityKey as String])
        let maxCapacity = number(info[kIOPSMaxCapacityKey as String])
        let percent: Double?
        if let current, let maxCapacity, maxCapacity > 0 {
            percent = min(100, max(0, (current / maxCapacity) * 100))
        } else {
            percent = current
        }
        let charging = boolValue(info[kIOPSIsChargingKey as String])
        return Reading(source: source, percent: percent, charging: charging)
    }

    private static func dictionary(_ value: CFDictionary) -> [String: Any] {
        var result: [String: Any] = [:]
        for (key, raw) in value as NSDictionary {
            if let key = key as? String {
                result[key] = raw
            }
        }
        return result
    }

    private static func number(_ value: Any?) -> Double? {
        switch value {
        case let number as NSNumber: return number.doubleValue
        case let number as Double: return number
        case let number as Int: return Double(number)
        default: return nil
        }
    }

    private static func boolValue(_ value: Any?) -> Bool {
        switch value {
        case let flag as Bool: return flag
        case let number as NSNumber: return number.boolValue
        default: return false
        }
    }
}
