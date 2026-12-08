import { useEffect, useMemo, useState, type FormEvent } from "react";
import { api } from "../api";
import type { AiProviderId, AiSettings, AiTestResponse, CaptureAppsState, PrivacyState } from "../types";

interface Props {
  onToast: (msg: string) => void;
  onReset: () => Promise<void>;
}

export function PrivacyView({ onToast, onReset }: Props) {
  const [state, setState] = useState<PrivacyState | null>(null);
  const [appsState, setAppsState] = useState<CaptureAppsState | null>(null);
  const [aiSettings, setAiSettings] = useState<AiSettings | null>(null);
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [showKey, setShowKey] = useState(false);
  const [modelInput, setModelInput] = useState("");
  const [savingAi, setSavingAi] = useState(false);
  const [testingAi, setTestingAi] = useState(false);
  const [loadingModels, setLoadingModels] = useState(false);
  const [liveModels, setLiveModels] = useState<string[]>([]);
  const [aiTestResult, setAiTestResult] = useState<AiTestResponse | null>(null);
  const [appQuery, setAppQuery] = useState("");
  const [showOnlyEnabled, setShowOnlyEnabled] = useState(false);
  const [customApp, setCustomApp] = useState("");
  const [newPattern, setNewPattern] = useState("");
  const [savingApps, setSavingApps] = useState(false);

  async function load() {
    const [privacyRes, appsRes, aiRes] = await Promise.all([
      api.privacy(),
      api.captureApps(),
      api.aiSettings(),
    ]);
    setState(privacyRes);
    setAppsState(appsRes);
    setAiSettings(aiRes);
    const activeProv = aiRes.providers.find((p) => p.id === aiRes.provider);
    if (activeProv) setModelInput(activeProv.model);
  }

  useEffect(() => {
    void load();
  }, []);

  const activeProvider = useMemo(
    () => aiSettings?.providers.find((p) => p.id === aiSettings.provider) ?? null,
    [aiSettings],
  );

  async function handleToggleAiEnabled() {
    if (!aiSettings) return;
    setSavingAi(true);
    setAiTestResult(null);
    try {
      const next = await api.updateAiSettings({ enabled: !aiSettings.enabled });
      setAiSettings(next);
      onToast(next.enabled ? "AI enrichment turned ON" : "AI enrichment turned OFF (local only)");
    } finally {
      setSavingAi(false);
    }
  }

  async function handleSelectProvider(providerId: AiProviderId) {
    if (!aiSettings || aiSettings.provider === providerId) return;
    setSavingAi(true);
    setAiTestResult(null);
    setLiveModels([]);
    setApiKeyInput("");
    try {
      const next = await api.updateAiSettings({ provider: providerId });
      setAiSettings(next);
      const nextProv = next.providers.find((p) => p.id === providerId);
      if (nextProv) setModelInput(nextProv.model);
    } finally {
      setSavingAi(false);
    }
  }

  async function handleSaveAiConfig(e: FormEvent) {
    e.preventDefault();
    if (!aiSettings) return;
    setSavingAi(true);
    setAiTestResult(null);
    try {
      const next = await api.updateAiSettings({
        provider: aiSettings.provider,
        model: modelInput.trim() || undefined,
        api_key: apiKeyInput.trim() || undefined,
      });
      setAiSettings(next);
      setApiKeyInput("");
      onToast(
        apiKeyInput.trim()
          ? `Saved ${activeProvider?.label ?? aiSettings.provider} API key locally`
          : `Updated ${activeProvider?.label ?? aiSettings.provider} model`,
      );
    } finally {
      setSavingAi(false);
    }
  }

  async function handleClearKey() {
    if (!aiSettings) return;
    setSavingAi(true);
    setAiTestResult(null);
    try {
      const next = await api.updateAiSettings({
        provider: aiSettings.provider,
        clear_key: true,
      });
      setAiSettings(next);
      setApiKeyInput("");
      onToast(`Removed ${activeProvider?.label ?? aiSettings.provider} API key`);
    } finally {
      setSavingAi(false);
    }
  }

  async function handleTestAi() {
    setTestingAi(true);
    setAiTestResult(null);
    try {
      const res = await api.testAiSettings();
      setAiTestResult(res);
      onToast(res.ok ? res.message : "AI key test failed");
    } finally {
      setTestingAi(false);
    }
  }

  async function handleFetchModels() {
    setLoadingModels(true);
    try {
      const list = await api.aiModels();
      setLiveModels(list);
      onToast(`Loaded ${list.length} live models from ${activeProvider?.label ?? "provider"}`);
    } catch (err) {
      onToast(err instanceof Error ? err.message : "Could not fetch live models");
    } finally {
      setLoadingModels(false);
    }
  }

  async function refreshApps() {
    const appsRes = await api.captureApps();
    setAppsState(appsRes);
    onToast(`Found ${appsRes.installed_apps.length} apps on this Mac`);
  }

  async function handleModeChange(mode: "allowlist" | "all") {
    if (!appsState || appsState.capture_mode === mode) return;
    setSavingApps(true);
    try {
      const updated = await api.updateCaptureApps({ capture_mode: mode });
      setAppsState(updated);
      onToast(mode === "allowlist" ? "Capturing only selected apps" : "Capturing all non-blocked apps");
    } finally {
      setSavingApps(false);
    }
  }

  async function handleToggleApp(appName: string, currentlyEnabled: boolean) {
    if (!appsState) return;
    const nextAllowed = currentlyEnabled
      ? appsState.allowed_apps.filter((a) => a.toLowerCase() !== appName.toLowerCase())
      : [...appsState.allowed_apps, appName];
    setSavingApps(true);
    try {
      const updated = await api.updateCaptureApps({ allowed_apps: nextAllowed });
      setAppsState(updated);
      onToast(currentlyEnabled ? `Disabled capture for ${appName}` : `Enabled capture for ${appName}`);
    } finally {
      setSavingApps(false);
    }
  }

  async function handleAddCustomApp(e: FormEvent) {
    e.preventDefault();
    const cleaned = customApp.trim();
    if (!cleaned || !appsState) return;
    if (appsState.allowed_apps.some((a) => a.toLowerCase() === cleaned.toLowerCase())) {
      setCustomApp("");
      return;
    }
    setSavingApps(true);
    try {
      const updated = await api.updateCaptureApps({
        capture_mode: "allowlist",
        allowed_apps: [...appsState.allowed_apps, cleaned],
      });
      setAppsState(updated);
      setCustomApp("");
      onToast(`Enabled capture for ${cleaned}`);
    } finally {
      setSavingApps(false);
    }
  }

  async function handleAddRule(e: FormEvent) {
    e.preventDefault();
    const cleaned = newPattern.trim();
    if (!cleaned) return;
    const rules = await api.addPrivacyRule(cleaned);
    setState((prev) => (prev ? { ...prev, blocked_rules: rules } : null));
    setNewPattern("");
    onToast(`Blocked "${cleaned}"`);
  }

  async function handleRemoveRule(pattern: string) {
    const rules = await api.removePrivacyRule(pattern);
    setState((prev) => (prev ? { ...prev, blocked_rules: rules } : null));
    onToast(`Removed rule "${pattern}"`);
  }

  const visibleApps = useMemo(() => {
    const list = appsState?.installed_apps ?? [];
    const q = appQuery.trim().toLowerCase();
    return [...list]
      .filter((app) => {
        if (showOnlyEnabled && !app.enabled) return false;
        if (q && !app.name.toLowerCase().includes(q)) return false;
        return true;
      })
      .sort((a, b) => {
        if (a.enabled !== b.enabled) return a.enabled ? -1 : 1;
        return a.name.toLowerCase().localeCompare(b.name.toLowerCase());
      });
  }, [appsState, appQuery, showOnlyEnabled]);

  const enabledCount = appsState?.installed_apps.filter((a) => a.enabled).length ?? 0;
  const totalCount = appsState?.installed_apps.length ?? 0;
  const isAllowlist = (appsState?.capture_mode ?? "allowlist") === "allowlist";

  return (
    <div className="doc-page space-y-10">
      {/* AI Enrichment (BYOK: Groq, OpenRouter, OpenAI with master On/Off switch) */}
      <section className="space-y-4">
        <div className="flex flex-wrap items-start justify-between gap-4">
          <div>
            <h2 className="text-[22px] font-semibold text-paper">AI enrichment</h2>
            <p className="mt-1 text-[13px] text-mist">
              Summarize concepts, add key takeaways, and discover related notes using your own API key. Keys stay stored locally in SQLite and are only sent when you enrich a note.
            </p>
          </div>

          <button
            type="button"
            role="switch"
            aria-checked={aiSettings?.enabled ?? false}
            disabled={savingAi || !aiSettings}
            onClick={() => void handleToggleAiEnabled()}
            className={`inline-flex items-center gap-2.5 rounded-md border px-3 py-1.5 text-[12px] font-medium transition ${
              aiSettings?.enabled
                ? "border-[color-mix(in_oklch,var(--color-green)_45%,transparent)] bg-[var(--background-primary-alt)] text-[var(--color-green)]"
                : "border-[var(--background-modifier-border)] bg-[var(--background-primary-alt)] text-[var(--text-muted)]"
            }`}
          >
            <span className={`cx-dot ${aiSettings?.enabled ? "live" : ""}`} />
            <span>{aiSettings?.enabled ? "AI On" : "AI Off"}</span>
          </button>
        </div>

        <div className="rounded-md border border-[var(--background-modifier-border)] bg-[var(--background-primary-alt)] p-4 space-y-4">
          {/* Provider selector */}
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="inline-flex rounded border border-[var(--background-modifier-border)] bg-[var(--background-secondary)] p-0.5 text-[12px]">
              {(aiSettings?.providers ?? []).map((p) => {
                const selected = p.id === aiSettings?.provider;
                return (
                  <button
                    key={p.id}
                    type="button"
                    disabled={savingAi}
                    onClick={() => void handleSelectProvider(p.id as AiProviderId)}
                    className={`inline-flex items-center gap-1.5 rounded px-3 py-1 transition ${
                      selected
                        ? "bg-[var(--background-modifier-active)] text-[var(--text-normal)]"
                        : "text-[var(--text-faint)] hover:text-[var(--text-muted)]"
                    }`}
                  >
                    <span className={`cx-dot ${p.has_key ? "live" : ""}`} />
                    {p.label}
                  </button>
                );
              })}
            </div>

            {activeProvider && (
              <span className="cx-mono text-[11px] text-[var(--text-faint)]">
                {activeProvider.has_key
                  ? `Key saved: ${activeProvider.key_preview}${activeProvider.from_env ? " (env)" : ""}`
                  : `No ${activeProvider.label} key saved`}
              </span>
            )}
          </div>

          {/* API Key + Model form */}
          <form onSubmit={(e) => void handleSaveAiConfig(e)} className="space-y-3">
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <label className="block space-y-1">
                <span className="section-label">
                  {activeProvider?.label ?? "Provider"} API key
                </span>
                <div className="flex gap-1.5">
                  <input
                    type={showKey ? "text" : "password"}
                    className="field cx-mono text-[12px]"
                    value={apiKeyInput}
                    onChange={(e) => setApiKeyInput(e.target.value)}
                    placeholder={
                      activeProvider?.has_key
                        ? `Replace saved key (${activeProvider.key_preview})`
                        : aiSettings?.provider === "groq"
                          ? "gsk_..."
                          : aiSettings?.provider === "openrouter"
                            ? "sk-or-..."
                            : "sk-..."
                    }
                    autoComplete="off"
                    spellCheck={false}
                  />
                  <button
                    type="button"
                    onClick={() => setShowKey((v) => !v)}
                    className="shrink-0 rounded border border-[var(--background-modifier-border)] px-2.5 text-[11px] text-[var(--text-muted)] hover:text-[var(--text-normal)]"
                  >
                    {showKey ? "Hide" : "Show"}
                  </button>
                </div>
              </label>

              <label className="block space-y-1">
                <span className="section-label">Model</span>
                <input
                  type="text"
                  className="field cx-mono text-[12px]"
                  value={modelInput}
                  onChange={(e) => setModelInput(e.target.value)}
                  placeholder={activeProvider?.default_model ?? "llama-3.3-70b-versatile"}
                />
              </label>
            </div>

            {/* Suggested or fetched live model presets */}
            {(() => {
              const choices = liveModels.length > 0 ? liveModels : (activeProvider?.suggested_models ?? []);
              return (
                <div className="space-y-1.5">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="text-[11px] text-[var(--text-faint)]">
                      {liveModels.length > 0 ? `Live models (${liveModels.length}):` : "Presets:"}
                    </span>
                    <button
                      type="button"
                      disabled={loadingModels || !activeProvider?.has_key}
                      onClick={() => void handleFetchModels()}
                      className="text-control ml-auto disabled:opacity-40"
                    >
                      {loadingModels ? "Fetching…" : "Fetch live models ↻"}
                    </button>
                  </div>
                  <div className="flex max-h-28 flex-wrap gap-1.5 overflow-y-auto">
                    {choices.map((m) => (
                      <button
                        key={m}
                        type="button"
                        onClick={() => setModelInput(m)}
                        className={`cx-mono rounded border px-2 py-0.5 text-[10px] transition ${
                          modelInput === m
                            ? "border-[var(--interactive-accent)] text-[var(--token-text)]"
                            : "border-[var(--background-modifier-border)] text-[var(--text-faint)] hover:text-[var(--text-muted)]"
                        }`}
                      >
                        {m}
                      </button>
                    ))}
                  </div>
                </div>
              );
            })()}

            <div className="flex flex-wrap items-center gap-2 pt-1">
              <button type="submit" disabled={savingAi} className="mod-cta text-[12px]">
                {savingAi ? "Saving…" : apiKeyInput.trim() ? "Save key & model" : "Save model"}
              </button>
              <button
                type="button"
                disabled={testingAi || !activeProvider?.has_key}
                onClick={() => void handleTestAi()}
                className="rounded border border-[var(--background-modifier-border)] px-3 py-1.5 text-[12px] text-[var(--text-normal)] hover:bg-[var(--background-modifier-hover)] disabled:opacity-40"
              >
                {testingAi ? "Testing…" : "Test connection"}
              </button>
              {activeProvider?.has_key && !activeProvider.from_env && (
                <button
                  type="button"
                  disabled={savingAi}
                  onClick={() => void handleClearKey()}
                  className="ml-auto rounded px-2.5 py-1.5 text-[12px] text-[var(--color-red)] hover:bg-[var(--stop-fill)]"
                >
                  Remove key
                </button>
              )}
            </div>
          </form>

          {aiTestResult && (
            <div
              className="cx-mono rounded border px-3 py-2 text-[11px]"
              style={{
                borderColor: aiTestResult.ok
                  ? "color-mix(in oklch, var(--color-green) 45%, transparent)"
                  : "color-mix(in oklch, var(--color-red) 45%, transparent)",
                color: aiTestResult.ok ? "var(--color-green)" : "var(--stop-text)",
                background: aiTestResult.ok ? "rgba(62, 207, 116, 0.06)" : "var(--stop-fill)",
              }}
            >
              {aiTestResult.ok ? "✓ " : "✕ "}
              {aiTestResult.message}
            </div>
          )}
        </div>
      </section>

      {/* Capture Apps (dynamic list from installed apps on this Mac) */}
      <section className="space-y-4">
        <div className="flex flex-wrap items-start justify-between gap-4">
          <div>
            <h2 className="text-[22px] font-semibold text-paper">Capture apps</h2>
            <p className="mt-1 text-[13px] text-mist">
              Choose which installed apps on this Mac Cortex is allowed to monitor. Privacy rules below still apply inside allowed apps (such as Incognito tabs).
            </p>
          </div>
          <div className="inline-flex rounded border border-[var(--background-modifier-border)] bg-[var(--background-secondary)] p-0.5 text-[12px]">
            <button
              type="button"
              disabled={savingApps}
              onClick={() => void handleModeChange("allowlist")}
              className={`rounded px-3 py-1 transition ${
                isAllowlist
                  ? "bg-[var(--interactive-accent)] text-white"
                  : "text-[var(--text-muted)] hover:text-[var(--text-normal)]"
              }`}
            >
              Only selected apps
            </button>
            <button
              type="button"
              disabled={savingApps}
              onClick={() => void handleModeChange("all")}
              className={`rounded px-3 py-1 transition ${
                !isAllowlist
                  ? "bg-[var(--interactive-accent)] text-white"
                  : "text-[var(--text-muted)] hover:text-[var(--text-normal)]"
              }`}
            >
              All apps
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <input
            className="field max-w-xs"
            value={appQuery}
            onChange={(e) => setAppQuery(e.target.value)}
            placeholder="Filter installed apps…"
          />
          <button
            type="button"
            onClick={() => setShowOnlyEnabled((v) => !v)}
            className={`rounded border px-2.5 py-1.5 text-[12px] transition ${
              showOnlyEnabled
                ? "border-[var(--interactive-accent)] text-[var(--text-accent)]"
                : "border-[var(--background-modifier-border)] text-[var(--text-muted)] hover:text-[var(--text-normal)]"
            }`}
          >
            {showOnlyEnabled ? `Enabled (${enabledCount})` : `Enabled: ${enabledCount} / ${totalCount}`}
          </button>
          <button
            type="button"
            onClick={() => void refreshApps()}
            className="rounded border border-[var(--background-modifier-border)] px-2.5 py-1.5 text-[12px] text-[var(--text-muted)] hover:text-[var(--text-normal)]"
          >
            Rescan Mac apps
          </button>
        </div>

        <div
          className={`max-h-[300px] overflow-y-auto rounded border border-[var(--background-modifier-border)] bg-[var(--background-secondary)] divide-y divide-[var(--background-modifier-border)] ${
            !isAllowlist ? "opacity-60" : ""
          }`}
        >
          {visibleApps.length === 0 ? (
            <p className="p-4 text-[13px] text-mist">No matching apps found.</p>
          ) : (
            visibleApps.map((app) => (
              <label
                key={app.name}
                className="flex cursor-pointer items-center justify-between gap-3 px-3 py-2 text-[13px] hover:bg-[var(--background-modifier-hover)]"
              >
                <div className="flex min-w-0 items-center gap-2.5">
                  <input
                    type="checkbox"
                    checked={app.enabled}
                    disabled={savingApps || !isAllowlist}
                    onChange={() => void handleToggleApp(app.name, app.enabled)}
                    className="h-4 w-4 accent-[var(--interactive-accent)]"
                  />
                  <span className={app.enabled ? "font-medium text-paper" : "text-mist"}>
                    {app.name}
                  </span>
                </div>
                <span className="truncate font-mono text-[11px] text-faint">
                  {app.path.replace(/\/[^/]+\.app$/, "")}
                </span>
              </label>
            ))
          )}
        </div>

        <form onSubmit={(e) => void handleAddCustomApp(e)} className="flex max-w-md gap-2">
          <input
            className="field"
            value={customApp}
            onChange={(e) => setCustomApp(e.target.value)}
            placeholder="Add an app name manually (e.g. Ghostty, Zed)…"
          />
          <button type="submit" disabled={savingApps} className="mod-cta shrink-0">
            Allow App
          </button>
        </form>
      </section>

      <div className="grid gap-8 lg:grid-cols-2">
        <div className="space-y-4">
          <div>
            <h2 className="text-[22px] font-semibold text-paper">Privacy rules</h2>
            <p className="mt-1 text-[13px] text-mist">
              Any window whose app name or title contains one of these words is dropped immediately before text extraction.
            </p>
          </div>

          <form onSubmit={(e) => void handleAddRule(e)} className="flex gap-2">
            <input
              className="field"
              value={newPattern}
              onChange={(e) => setNewPattern(e.target.value)}
              placeholder="e.g. bank, incognito, .env…"
            />
            <button type="submit" className="mod-cta shrink-0">
              Add Rule
            </button>
          </form>

          <button
            type="button"
            className="text-[14px] text-[var(--text-accent)] hover:underline"
            onClick={() => void onReset()}
          >
            Reload the demo vault
          </button>

          <div className="flex flex-wrap gap-2">
            {(state?.blocked_rules ?? []).map((rule) => (
              <span
                key={rule}
                className="inline-flex items-center gap-2 border border-rule bg-panel px-2.5 py-1 font-mono text-[12px] text-paper"
              >
                {rule}
                <button
                  type="button"
                  aria-label={`Remove ${rule}`}
                  onClick={() => void handleRemoveRule(rule)}
                  className="text-faint hover:text-clay"
                >
                  ×
                </button>
              </span>
            ))}
          </div>
        </div>

        <div className="space-y-3">
          <div>
            <h2 className="text-[22px] font-semibold text-paper">Capture log</h2>
            <p className="mt-1 text-[13px] text-mist">
              Every saved desktop sighting stays local in your SQLite database.
            </p>
          </div>

          <div className="max-h-[420px] space-y-2 overflow-y-auto">
            {(state?.recent_sightings ?? []).length === 0 ? (
              <p className="text-[13px] text-mist">No sightings recorded yet.</p>
            ) : (
              (state?.recent_sightings ?? []).map((s) => (
                <div key={s.id} className="border border-rule bg-obsidian p-3 text-[12px]">
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-semibold text-paper">{s.app_name}</span>
                    <span className="truncate font-mono text-[10px] text-faint">{s.window_title}</span>
                  </div>
                  <p className="mt-1 line-clamp-2 text-mist">"{s.snippet}"</p>
                </div>
              ))
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
