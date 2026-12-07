import { useEffect, useState, type FormEvent } from "react";
import { api } from "../api";
import type { PrivacyState } from "../types";

interface Props {
  onToast: (msg: string) => void;
  onReset: () => Promise<void>;
}

export function PrivacyView({ onToast, onReset }: Props) {
  const [state, setState] = useState<PrivacyState | null>(null);
  const [newPattern, setNewPattern] = useState("");

  async function load() {
    const res = await api.privacy();
    setState(res);
  }

  useEffect(() => {
    void load();
  }, []);

  async function handleAdd(e: FormEvent) {
    e.preventDefault();
    const cleaned = newPattern.trim();
    if (!cleaned) return;
    const rules = await api.addPrivacyRule(cleaned);
    setState((prev) => (prev ? { ...prev, blocked_rules: rules } : null));
    setNewPattern("");
    onToast(`Blocked "${cleaned}"`);
  }

  async function handleRemove(pattern: string) {
    const rules = await api.removePrivacyRule(pattern);
    setState((prev) => (prev ? { ...prev, blocked_rules: rules } : null));
    onToast(`Removed rule "${pattern}"`);
  }

  return (
    <div className="doc-page grid gap-8 lg:grid-cols-2">
      <div className="space-y-4">
        <div>
          <h2 className="text-[22px] font-semibold text-paper">Privacy</h2>
          <p className="mt-1 text-[13px] text-mist">
            Any window whose app name or title contains one of these words is dropped immediately before text extraction.
          </p>
        </div>

        <form onSubmit={(e) => void handleAdd(e)} className="flex gap-2">
          <input
            className="field"
            value={newPattern}
            onChange={(e) => setNewPattern(e.target.value)}
            placeholder="e.g. bank, slack, keepass…"
          />
          <button
            type="submit"
            className="mod-cta shrink-0"
          >
            Add Rule
          </button>
        </form>

        <button type="button" className="text-[14px] text-[var(--text-accent)] hover:underline" onClick={() => void onReset()}>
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
                onClick={() => void handleRemove(rule)}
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
  );
}
