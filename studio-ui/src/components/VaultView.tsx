import { useEffect, useState } from "react";
import { api } from "../api";
import type { VaultNote } from "../types";

interface Props {
  onToast: (msg: string) => void;
}

export function VaultView({ onToast }: Props) {
  const [notes, setNotes] = useState<VaultNote[]>([]);
  const [activeId, setActiveId] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    setLoading(true);
    api
      .vault()
      .then((list) => {
        setNotes(list);
        setActiveId((prev) => (prev && list.some((n) => n.concept_id === prev) ? prev : list[0]?.concept_id ?? null));
      })
      .finally(() => setLoading(false));
  }, []);

  const current = notes.find((n) => n.concept_id === activeId) ?? null;

  async function copyMarkdown() {
    if (!current) return;
    try {
      await navigator.clipboard.writeText(current.markdown);
      onToast(`Copied ${current.file_name}`);
    } catch {
      onToast("Select and copy the note text directly.");
    }
  }

  return (
    <div className="flex h-full min-h-0 flex-col md:flex-row">
      <div className="w-full shrink-0 border-b border-rule bg-graphite md:w-72 md:border-b-0 md:border-r">
        <div className="border-b border-rule px-4 py-3">
          <h2 className="font-display text-lg text-paper">Obsidian Vault</h2>
          <p className="mt-0.5 text-[12px] text-mist">
            Every concept writes a plain Markdown file with <code className="font-mono text-brass">[[wikilinks]]</code>.
          </p>
        </div>
        <div className="max-h-56 overflow-y-auto md:max-h-none">
          {loading ? (
            <div className="p-4 text-[12px] text-mist">Syncing vault…</div>
          ) : notes.length === 0 ? (
            <div className="p-4 text-[12px] text-mist">No notes yet. Capture a window first.</div>
          ) : (
            notes.map((note) => (
              <button
                key={note.concept_id}
                type="button"
                onClick={() => setActiveId(note.concept_id)}
                className={`block w-full border-b border-rule/60 px-4 py-2.5 text-left text-[13px] ${
                  activeId === note.concept_id ? "bg-panel text-brass" : "text-paper hover:bg-panel/60"
                }`}
              >
                <div className="truncate font-medium">{note.concept_name}</div>
                <div className="truncate font-mono text-[10px] text-faint">{note.rel_path}</div>
              </button>
            ))
          )}
        </div>
      </div>

      <div className="flex min-h-0 flex-1 flex-col bg-obsidian">
        {current ? (
          <>
            <div className="flex items-center justify-between gap-3 border-b border-rule bg-graphite px-5 py-3">
              <span className="font-mono text-[12px] text-mist">{current.rel_path}</span>
              <button
                type="button"
                onClick={() => void copyMarkdown()}
                className="border border-rule bg-panel px-3 py-1 text-[12px] text-paper hover:border-brass"
              >
                Copy Markdown
              </button>
            </div>
            <pre className="min-h-0 flex-1 overflow-auto whitespace-pre-wrap p-5 font-mono text-[12px] leading-relaxed text-paper/90">
              {current.markdown}
            </pre>
          </>
        ) : (
          <div className="flex flex-1 items-center justify-center p-6 text-[13px] text-mist">
            Select a Markdown note to preview it.
          </div>
        )}
      </div>
    </div>
  );
}
