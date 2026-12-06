import SwiftUI
import CortexBridge
import CortexHUD
import CortexGraphStudio
#if os(macOS)
import AppKit
#endif

#if os(macOS)
final class CortexAppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.accessory)
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }
}
#endif

@main
struct CortexOSApp: App {
    #if os(macOS)
    @NSApplicationDelegateAdaptor(CortexAppDelegate.self) private var appDelegate
    #endif
    @StateObject private var model = CortexAppModel()
    @Environment(\.openWindow) private var openWindow

    var body: some Scene {
        MenuBarExtra {
            MenuBarPopover(model: model)
        } label: {
            MenuBarStatusLabel(presence: model.menuPresence)
                .task { await installAndBoot() }
        }
        .menuBarExtraStyle(.window)
        .commands {
            CommandGroup(replacing: .newItem) { }
            CommandMenu("Cortex") {
                Button("Knowledge Graph Studio") { model.openStudio() }
                Button("Settings…") { model.openSettings() }
                Divider()
                Button("Pause for 15 minutes") { Task { await model.pause(minutes: 15) } }
                Button("Pause for 1 hour") { Task { await model.pause(minutes: 60) } }
                Button("Pause until tomorrow") { Task { await model.pauseUntilTomorrow() } }
                Button("Resume capture") { Task { await model.resumeCapture() } }
            }
        }

        Window("Knowledge Graph", id: "graph-studio") {
            GraphStudioView(client: model.client, vaultPath: { model.preferences.vaultDisplayPath })
        }
        .defaultSize(width: 1180, height: 760)

        Window("Welcome to Cortex", id: "onboarding") {
            OnboardingView(model: model)
        }
        .defaultSize(width: 660, height: 560)
        .windowResizability(.contentSize)

        Settings {
            SettingsView(model: model)
        }
    }

    private func installAndBoot() async {
        #if os(macOS)
        model.installOpeners(
            onboarding: {
                openWindow(id: "onboarding")
                NSApp.activate()
            },
            studio: {
                openWindow(id: "graph-studio")
                NSApp.activate()
            },
            settings: {
                NSApp.activate()
                NSApp.sendAction(Selector(("showSettingsWindow:")), to: nil, from: nil)
            }
        )
        #endif
        await model.boot()
    }
}
