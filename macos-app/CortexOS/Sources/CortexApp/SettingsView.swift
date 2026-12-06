import SwiftUI
import CortexBridge

struct SettingsView: View {
    @ObservedObject var model: CortexAppModel
    @State private var bundleDraft = ""
    @State private var domainDraft = ""
    @State private var apiKey = ""
    @State private var keyStored = false
    @State private var keyNote: String?
    @State private var didSeed = false

    var body: some View {
        Form {
            Section("Signal") {
                Picker("Strictness", selection: $model.preferences.strictness) {
                    ForEach(StrictnessProfile.allCases, id: \.self) { profile in
                        Text(profile.displayTitle).tag(profile)
                    }
                }
                Text(model.preferences.strictness.summary)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Text("Auto-promote \(threshold(model.preferences.strictness.autoPromoteThreshold)) · frontier \(threshold(model.preferences.strictness.frontierThreshold)) · radar \(threshold(model.preferences.strictness.radarThreshold))")
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
                Stepper(value: $model.preferences.dailyPromotionCap, in: 1...40) {
                    Text("Daily promotion cap: \(model.preferences.dailyPromotionCap)")
                }
            }

            Section("Budget") {
                TextField(
                    "Monthly cap (USD)",
                    value: $model.preferences.monthlyBudgetUsd,
                    format: .number.precision(.fractionLength(0...2))
                )
                Text("Cloud enrichment stops for the month once this cap is reached. Default is $5.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            Section("Blocked apps") {
                Text("One bundle identifier per line.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                TextEditor(text: $bundleDraft)
                    .font(.system(.body, design: .monospaced))
                    .frame(minHeight: 72)
            }

            Section("Blocked domains") {
                Text("One domain or wildcard per line. The core understands *bank* and mychart*.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                TextEditor(text: $domainDraft)
                    .font(.system(.body, design: .monospaced))
                    .frame(minHeight: 72)
            }

            Section("Capture") {
                Toggle("Air-gapped local MLX", isOn: Binding(
                    get: { model.preferences.airGapped },
                    set: { model.preferences.setAirGapped($0); model.schedulePersist() }
                ))
                Text(model.preferences.airGapped
                    ? "Cloud enrichment is off. The graph stays on this Mac."
                    : "Hybrid mode can enrich with the provider key in the Keychain.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Toggle("Vision OCR", isOn: $model.preferences.visionOcrEnabled)
                Text("Off by default. When on, Cortex captures a single frame of the focused window for slides, video, and scanned PDFs. Frames stay in memory and are discarded immediately.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Toggle("Block private windows", isOn: $model.preferences.blockPrivateWindows)
            }

            Section("Cloud key") {
                Picker("Provider", selection: $model.preferences.preferredProvider) {
                    ForEach(CloudProvider.allCases) { provider in
                        Text(provider.displayName).tag(provider)
                    }
                }
                Text(keyStored ? "A key is stored for \(model.preferences.preferredProvider.displayName)." : "No key stored.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                SecureField("New API key", text: $apiKey)
                HStack {
                    Button("Save key") { saveKey() }
                        .disabled(apiKey.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    Button("Remove key") { removeKey() }
                        .disabled(!keyStored)
                }
                if let keyNote {
                    Text(keyNote)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
        .formStyle(.grouped)
        .frame(minWidth: 520, minHeight: 560)
        .onAppear(perform: seed)
        .onChange(of: bundleDraft) { _, newValue in
            guard didSeed else { return }
            model.preferences.customBlockedBundleIds = lines(newValue)
            model.schedulePersist()
        }
        .onChange(of: domainDraft) { _, newValue in
            guard didSeed else { return }
            model.preferences.customBlockedDomains = lines(newValue)
            model.schedulePersist()
        }
        .onChange(of: model.preferences.strictness) { _, _ in model.schedulePersist() }
        .onChange(of: model.preferences.dailyPromotionCap) { _, _ in model.schedulePersist() }
        .onChange(of: model.preferences.monthlyBudgetUsd) { _, _ in model.schedulePersist() }
        .onChange(of: model.preferences.visionOcrEnabled) { _, _ in model.schedulePersist() }
        .onChange(of: model.preferences.blockPrivateWindows) { _, _ in model.schedulePersist() }
        .onChange(of: model.preferences.preferredProvider) { _, _ in
            refreshKeyStatus()
            model.schedulePersist()
        }
    }

    private func seed() {
        guard !didSeed else { return }
        bundleDraft = model.preferences.customBlockedBundleIds.joined(separator: "\n")
        domainDraft = model.preferences.customBlockedDomains.joined(separator: "\n")
        didSeed = true
        refreshKeyStatus()
    }

    private func lines(_ text: String) -> [String] {
        text.split(whereSeparator: \.isNewline).map {
            $0.trimmingCharacters(in: .whitespacesAndNewlines)
        }.filter { !$0.isEmpty }
    }

    private func threshold(_ value: Double) -> String {
        String(format: "%.2f", value)
    }

    private func refreshKeyStatus() {
        keyStored = KeychainStore.hasAPIKey(provider: model.preferences.preferredProvider)
    }

    private func saveKey() {
        do {
            try KeychainStore.saveAPIKey(apiKey, provider: model.preferences.preferredProvider)
            apiKey = ""
            keyStored = true
            keyNote = "Stored in the Keychain."
        } catch {
            keyNote = error.localizedDescription
        }
    }

    private func removeKey() {
        do {
            try KeychainStore.deleteAPIKey(provider: model.preferences.preferredProvider)
            keyStored = false
            keyNote = "Removed from the Keychain."
        } catch {
            keyNote = error.localizedDescription
        }
    }
}
