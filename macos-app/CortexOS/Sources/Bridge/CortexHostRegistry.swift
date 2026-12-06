import Foundation

/// Perception implements this and assigns itself to `CortexHostRegistry.shared.capture`
/// before, or from, the host boot. The shell calls `start` once the menu bar is up.
@MainActor
public protocol CortexCaptureDriving: AnyObject {
    func start(client: CortexCoreClient, preferences: CortexPreferences) async
    func preferencesDidChange(_ preferences: CortexPreferences) async
    func stop()
}

/// LocalAI implements this and assigns itself to `CortexHostRegistry.shared.localModel`.
@MainActor
public protocol CortexLocalModeling: AnyObject {
    func start(client: CortexCoreClient, preferences: CortexPreferences) async
    func preferencesDidChange(_ preferences: CortexPreferences) async
    func stop()
}

@MainActor
public final class CortexHostRegistry {
    public static let shared = CortexHostRegistry()

    public var capture: (any CortexCaptureDriving)?
    public var localModel: (any CortexLocalModeling)?

    public func start(client: CortexCoreClient, preferences: CortexPreferences) async {
        await capture?.start(client: client, preferences: preferences)
        await localModel?.start(client: client, preferences: preferences)
    }

    public func preferencesDidChange(_ preferences: CortexPreferences) async {
        await capture?.preferencesDidChange(preferences)
        await localModel?.preferencesDidChange(preferences)
    }

    public func stop() async {
        await capture?.stop()
        await localModel?.stop()
    }
}
