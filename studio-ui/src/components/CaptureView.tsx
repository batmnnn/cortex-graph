import { useState, type FormEvent } from "react";
import { api } from "../api";
import type { CaptureResponse } from "../types";

interface Props {
  onCaptured: (conceptId?: number) => Promise<void>;
  onJumpToNode: (id: number) => void;
}

const PRESETS = [
  {
    label: "Safari — arXiv Paper",
    app_name: "Safari",
    window_title: "FlashAttention-2: Faster Attention with Better Parallelism — arXiv",
    text: "FlashAttention reduces memory reads by tiling the attention matrix in SRAM instead of writing the full quadratic score matrix to HBM. This avoids memory bandwidth bottlenecks during Transformer training and improves arithmetic intensity across warp-level matrix multiplication.",
  },
  {
    label: "VS Code — Distributed Systems",
    app_name: "VS Code",
    window_title: "raft_log.rs — consensus-kv",
    text: "In Raft Consensus, the leader replicates AppendEntries logs to a quorum before committing. Each follower checks term numbers and uses a write-ahead log so crash recovery preserves linearizability across network partitions.",
  },
  {
    label: "1Password — Privacy Test (Blocked)",
    app_name: "1Password",
    window_title: "1Password — Personal Vault",
    text: "Vault item focused. Login credentials and recovery codes should never enter the filter or knowledge graph.",
  },
];

export function CaptureView({ onCaptured, onJumpToNode }: Props) {
  const [appName, setAppName] = useState(PRESETS[0].app_name);
  const [windowTitle, setWindowTitle] = useState(PRESETS[0].window_title);
  const [text, setText] = useState(PRESETS[0].text);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<CaptureResponse | null>(null);

  async function runCapture(e?: FormEvent) {
    e?.preventDefault();
    setBusy(true);
    try {
      const res = await api.capture({ app_name: appName, window_title: windowTitle, text });
      setResult(res);
      if (!res.blocked) {
        await onCaptured(res.saved_concepts[0]?.id);
      }
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="mx-auto grid max-w-5xl gap-6 p-5 lg:grid-cols-2">
      <form onSubmit={(e) => void runCapture(e)} className="space-y-4 border border-rule bg-graphite p-5">
        <div>
          <h2 className="font-display text-2xl text-paper">Desktop Window Capture</h2>
          <p className="mt-1 text-[13px] text-mist">
            On macOS, <code className="font-mono text-brass">mac-watcher/watch_mac.py</code> sends your active window
            here automatically. Use this panel to test or demo the exact same pipeline live.
          </p>
        </div>

        <div className="flex flex-wrap gap-2">
          {PRESETS.map((p) => (
            <button
              key={p.label}
              type="button"
              onClick={() => {
                setAppName(p.app_name);
                setWindowTitle(p.window_title);
                setText(p.text);
                setResult(null);
              }}
              className="border border-rule bg-panel px-2.5 py-1 text-[12px] text-paper hover:border-brass"
            >
              {p.label}
            </button>
          ))}
        </div>

        <div className="grid gap-3 sm:grid-cols-2">
          <label className="block space-y-1 text-[12px] text-mist">
            <span>Active App</span>
            <input className="field" value={appName} onChange={(e) => setAppName(e.target.value)} required />
          </label>
          <label className="block space-y-1 text-[12px] text-mist">
            <span>Window Title</span>
            <input className="field" value={windowTitle} onChange={(e) => setWindowTitle(e.target.value)} required />
          </label>
        </div>

        <label className="block space-y-1 text-[12px] text-mist">
          <span>Visible Window Text</span>
          <textarea
            rows={6}
            className="field font-sans"
            value={text}
            onChange={(e) => setText(e.target.value)}
            required
          />
        </label>

        <button
          type="submit"
          disabled={busy}
          className="border border-brass bg-brass px-4 py-2 text-[13px] font-semibold text-ink hover:bg-[#d4b57e] disabled:opacity-50"
        >
          {busy ? "Running pipeline…" : "Run Capture Pipeline"}
        </button>
      </form>

      <div className="space-y-4 border border-rule bg-graphite p-5">
        <h3 className="font-display text-xl text-paper">Pipeline Result</h3>

        {!result ? (
          <p className="text-[13px] leading-relaxed text-mist">
            Run a capture on the left to watch all 3 steps execute:
            <br />
            1. <strong>Privacy Check</strong> — drops blocked apps immediately
            <br />
            2. <strong>Rare-Term Filter</strong> — removes stopwords like <em>is / am / are / the</em> and scores rare
            technical terms
            <br />
            3. <strong>Knowledge Graph + Obsidian</strong> — links co-occurring concepts and writes Markdown notes
          </p>
        ) : result.blocked ? (
          <div className="border border-clay bg-panel p-4">
            <div className="font-mono text-[11px] uppercase tracking-wider text-clay">Blocked by Privacy Rule</div>
            <p className="mt-1.5 text-[14px] text-paper">
              Matched rule <code className="font-mono text-clay">{result.blocked_rule}</code>.
            </p>
            <p className="mt-1 text-[12px] text-mist">
              Zero tokens were processed and nothing was saved to SQLite or Obsidian.
            </p>
          </div>
        ) : (
          <div className="space-y-4">
            <div className="grid grid-cols-3 gap-2">
              <div className="border border-rule bg-panel p-3">
                <div className="font-mono text-[10px] uppercase text-faint">Raw Words</div>
                <div className="mt-1 font-mono text-xl text-paper">{result.total_tokens}</div>
              </div>
              <div className="border border-rule bg-panel p-3">
                <div className="font-mono text-[10px] uppercase text-faint">Stopwords Dropped</div>
                <div className="mt-1 font-mono text-xl text-clay">{result.stopwords_removed}</div>
              </div>
              <div className="border border-rule bg-panel p-3">
                <div className="font-mono text-[10px] uppercase text-faint">Rare Terms Saved</div>
                <div className="mt-1 font-mono text-xl text-sage">{result.saved_concepts.length}</div>
              </div>
            </div>

            <div>
              <div className="mb-2 font-mono text-[11px] uppercase tracking-wider text-faint">
                Extracted Concepts ({result.links_created} graph links updated)
              </div>
              {result.saved_concepts.length === 0 ? (
                <p className="text-[13px] text-mist">
                  No rare technical terms crossed the threshold in that snippet.
                </p>
              ) : (
                <ul className="space-y-2">
                  {result.saved_concepts.map((c) => (
                    <li
                      key={c.id}
                      className="flex items-center justify-between gap-3 border border-rule bg-panel px-3 py-2"
                    >
                      <div>
                        <div className="text-[14px] font-medium text-paper">{c.name}</div>
                        <div className="font-mono text-[11px] text-mist">
                          Rarity {Math.round(c.rarity_score * 100)}% · {c.sighting_count}{" "}
                          {c.sighting_count === 1 ? "sighting" : "sightings"}
                        </div>
                      </div>
                      <button
                        type="button"
                        onClick={() => onJumpToNode(c.id)}
                        className="border border-rule px-2.5 py-1 text-[12px] text-brass hover:border-brass"
                      >
                        Inspect on Graph
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
