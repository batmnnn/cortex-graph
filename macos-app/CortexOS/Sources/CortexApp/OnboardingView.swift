import SwiftUI
import CortexBridge

struct OnboardingView: View {
    @ObservedObject var model: CortexAppModel
    @Environment(\.dismiss) private var dismiss
    @State private var trusted = false
    @State private var modelStatus: ModelDownloadStatus?
    @State private var modelNote = "The local model downloads in the background when the core is running. Capture works before it finishes."
    @State private var apiKey = ""
    @State private var keyNote: String?

    private var step: Int {
        min(max(model.preferences.onboardingStep, 0), 3)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Step \(step + 1) of 4")
                .font(.caption.weight(.semibold))
                .foregroundStyle(AppPalette.muted)
            Text(title)
                .font(.title2.weight(.semibold))
                .foregroundStyle(AppPalette.paper)
            Text(subtitle)
                .font(.callout)
                .foregroundStyle(AppPalette.muted)
                .fixedSize(horizontal: false, vertical: true)
            content
            Spacer(minLength: 0)
            if let notice = model.notice {
                Text(notice)
                    .font(.caption)
                    .foregroundStyle(AppPalette.paper)
            }
            HStack {
                if step > 0 {
                    Button("Back") { Task { await goBack() } }
                }
                Spacer()
                Button(step == 3 ? "Start Cortex" : "Continue") {
                    Task { await goForward() }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(step == 1 && !trusted)
            }
        }
        .padding(24)
        .frame(width: 640, height: 540)
        .preferredColorScheme(.dark)
        .background(AppPalette.ink)
        .task(id: step) {
            trusted = AccessibilityTrust.isProcessTrusted(prompt: false)
            guard step == 1 else { return }
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 1_000_000_000)
                trusted = AccessibilityTrust.isProcessTrusted(prompt: false)
            }
        }
        .task(id: "\(step)-\(model.preferences.airGapped)") {
            guard step == 3, model.preferences.airGapped else { return }
            while !Task.isCancelled {
                await refreshModelStatus()
                if modelStatus?.phase != .downloading { return }
                try? await Task.sleep(nanoseconds: 2_000_000_000)
            }
        }
    }

    private var title: String {
        switch step {
        case 0: return "Connect your vault"
        case 1: return "Allow Accessibility"
        case 2: return "Privacy shield"
        default: return "How should Cortex think?"
        }
    }

    private var subtitle: String {
        switch step {
        case 0:
            return "Pick an Obsidian vault, or a folder for a new one. Cortex keeps a security-scoped bookmark and indexes Markdown in the background."
        case 1:
            return "Cortex reads the text of the window you are studying. It does not record keystrokes, does not ask for Full Disk Access, and skips secure password fields."
        case 2:
            return "These stay off the graph. Incognito windows are blocked too. You can change any of this later."
        default:
            return "Hybrid uses on-device MLX plus a cloud key you bring. Air-gapped never leaves the Mac. Capture works before a model finishes downloading."
        }
    }

    @ViewBuilder
    private var content: some View {
        switch step {
        case 0: vaultStep
        case 1: accessStep
        case 2: shieldStep
        default: modeStep
        }
    }

    private var vaultStep: some View {
        VStack(alignment: .leading, spacing: 10) {
            Button("Choose Vault Folder") {
                Task { await model.connectVault() }
            }
            if let path = model.preferences.vaultDisplayPath {
                Text(path)
                    .font(.caption.monospaced())
                    .foregroundStyle(AppPalette.paper)
                    .lineLimit(2)
                Text(vaultCaption)
                    .font(.caption)
                    .foregroundStyle(AppPalette.phosphor)
            }
            Text("I already know")
                .font(.caption.weight(.semibold))
                .foregroundStyle(AppPalette.muted)
                .padding(.top, 4)
            familiarChips
        }
    }

    private var vaultCaption: String {
        guard let path = model.preferences.vaultDisplayPath else { return "" }
        let url = URL(fileURLWithPath: path)
        if model.bookmarks.looksLikeVault(url) {
            return "Obsidian vault found."
        }
        return "No .obsidian folder yet. Cortex will still index Markdown here."
    }

    private var familiarChips: some View {
        let choices = [
            ("software-engineering", "Software engineering"),
            ("python", "Python"),
            ("machine-learning", "Machine learning"),
            ("mathematics", "Mathematics"),
            ("systems", "Systems")
        ]
        return FlowChips(choices: choices, selected: model.preferences.familiarDomains) { id in
            if let index = model.preferences.familiarDomains.firstIndex(of: id) {
                model.preferences.familiarDomains.remove(at: index)
            } else {
                model.preferences.familiarDomains.append(id)
            }
        }
    }

    private var accessStep: some View {
        VStack(alignment: .leading, spacing: 10) {
            Label(
                trusted ? "Accessibility is on" : "Waiting for Accessibility",
                systemImage: trusted ? "checkmark.circle.fill" : "circle"
            )
            .foregroundStyle(trusted ? AppPalette.phosphor : AppPalette.amber)
            HStack {
                Button("Allow Accessibility") {
                    _ = AccessibilityTrust.isProcessTrusted(prompt: true)
                    trusted = AccessibilityTrust.isProcessTrusted(prompt: false)
                }
                Button("Open System Settings") {
                    AccessibilityTrust.revealSystemSettings()
                }
            }
            Button("Use manual capture for now") {
                Task { await goForward() }
            }
            .buttonStyle(.borderless)
            Text("Manual capture still works from the HUD with ⌘⇧K.")
                .font(.caption)
                .foregroundStyle(AppPalette.muted)
        }
    }

    private var shieldStep: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(model.preferences.shield) { category in
                Toggle(isOn: shieldBinding(category.id)) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(category.title)
                        Text(category.detail)
                            .font(.caption)
                            .foregroundStyle(AppPalette.muted)
                    }
                }
            }
            Toggle("Incognito and private windows", isOn: $model.preferences.blockPrivateWindows)
        }
    }

    private var modeStep: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: 10) {
                modeCard(
                    title: "Hybrid",
                    detail: "Local MLX plus a cloud key. Monthly spend stays inside the cap.",
                    selected: !model.preferences.airGapped
                ) {
                    model.preferences.setAirGapped(false)
                }
                modeCard(
                    title: "Air-gapped",
                    detail: "Local MLX only. No cloud enrichment leaves this Mac.",
                    selected: model.preferences.airGapped
                ) {
                    model.preferences.setAirGapped(true)
                }
            }
            if model.preferences.airGapped {
                Text(modelNote)
                    .font(.caption)
                    .foregroundStyle(modelStatus?.phase == .ready ? AppPalette.phosphor : AppPalette.muted)
                if modelStatus?.phase == .downloading {
                    if let status = modelStatus, status.bytesTotal > 0 {
                        ProgressView(value: Double(status.bytesDownloaded), total: Double(status.bytesTotal))
                        Text("\(status.bytesDownloaded) / \(status.bytesTotal) bytes")
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(AppPalette.muted)
                    } else {
                        ProgressView()
                            .controlSize(.small)
                    }
                }
            } else {
                Picker("Provider", selection: $model.preferences.preferredProvider) {
                    ForEach(CloudProvider.allCases) { provider in
                        Text(provider.displayName).tag(provider)
                    }
                }
                SecureField("API key, optional", text: $apiKey)
                    .textFieldStyle(.roundedBorder)
                HStack {
                    Button("Save key") { saveKey() }
                        .disabled(apiKey.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    if let keyNote {
                        Text(keyNote)
                            .font(.caption)
                            .foregroundStyle(AppPalette.muted)
                    }
                }
                Text("The key stays in the Keychain. You can add it later in Settings.")
                    .font(.caption)
                    .foregroundStyle(AppPalette.muted)
            }
        }
    }

    private func modeCard(title: String, detail: String, selected: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 6) {
                Text(title)
                    .font(.headline)
                    .foregroundStyle(AppPalette.paper)
                Text(detail)
                    .font(.caption)
                    .foregroundStyle(AppPalette.muted)
                    .multilineTextAlignment(.leading)
            }
            .padding(12)
            .frame(maxWidth: .infinity, minHeight: 96, alignment: .topLeading)
            .background(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(selected ? AppPalette.phosphor.opacity(0.16) : Color.white.opacity(0.04))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .stroke(selected ? AppPalette.phosphor : Color.white.opacity(0.08), lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
    }

    private func shieldBinding(_ id: String) -> Binding<Bool> {
        Binding(
            get: { model.preferences.shield.first { $0.id == id }?.isEnabled ?? false },
            set: { newValue in
                guard let index = model.preferences.shield.firstIndex(where: { $0.id == id }) else { return }
                model.preferences.shield[index].isEnabled = newValue
            }
        )
    }

    private func saveKey() {
        do {
            try KeychainStore.saveAPIKey(apiKey, provider: model.preferences.preferredProvider)
            apiKey = ""
            keyNote = "Key stored in the Keychain."
        } catch {
            keyNote = error.localizedDescription
        }
    }

    private func refreshModelStatus() async {
        do {
            let status = try await model.client.modelStatus()
            modelStatus = status
            switch status.phase {
            case .ready:
                modelNote = status.modelName.isEmpty ? "Local model is ready." : "\(status.modelName) is ready."
            case .downloading:
                modelNote = status.message ?? "Downloading \(status.modelName)."
            case .failed:
                modelNote = status.message ?? "The model download failed. Capture still works."
            case .idle:
                modelNote = "The local model downloads in the background when the core is running."
            }
        } catch {
            modelStatus = nil
            modelNote = "Model status is unavailable until cortex-server is running. Capture still works."
        }
    }

    private func goForward() async {
        if step >= 3 {
            await model.finishOnboarding()
            dismiss()
            return
        }
        model.preferences.onboardingStep = step + 1
        await model.persist()
    }

    private func goBack() async {
        guard step > 0 else { return }
        model.preferences.onboardingStep = step - 1
        await model.persist()
    }
}

private struct FlowChips: View {
    var choices: [(id: String, title: String)]
    var selected: [String]
    var toggle: (String) -> Void

    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 6)], alignment: .leading, spacing: 6) {
            ForEach(choices, id: \.id) { choice in
                let on = selected.contains(choice.id)
                Button(choice.title) { toggle(choice.id) }
                    .buttonStyle(.bordered)
                    .tint(on ? AppPalette.phosphor : AppPalette.muted)
                    .controlSize(.small)
            }
        }
    }
}
