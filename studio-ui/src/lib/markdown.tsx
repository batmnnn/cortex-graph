import type { ReactNode } from "react";

type Block =
  | { kind: "h"; level: number; text: string }
  | { kind: "p"; text: string }
  | { kind: "quote"; text: string }
  | { kind: "ul"; items: string[] }
  | { kind: "ol"; items: string[] }
  | { kind: "code"; text: string }
  | { kind: "table"; rows: string[][] }
  | { kind: "hr" };

export interface NoteZones {
  frontmatter: string | null;
  human: string;
  managed: string | null;
  hasFence: boolean;
}

export function splitNote(markdown: string): NoteZones {
  let body = markdown.replace(/^\uFEFF/, "");
  let frontmatter: string | null = null;
  const front = body.match(/^---\r?\n([\s\S]*?)\r?\n---\r?\n?/);
  if (front) {
    frontmatter = front[1] ?? "";
    body = body.slice(front[0].length);
  }
  const start = /<!--\s*cortex:managed(?::start)?[^>]*-->/i.exec(body);
  if (!start) {
    return { frontmatter, human: body.trim(), managed: null, hasFence: false };
  }
  const human = body.slice(0, start.index).trim();
  const after = body.slice(start.index + start[0].length);
  const end = /<!--\s*cortex:managed:end\s*-->/i.exec(after);
  const managed = (end ? after.slice(0, end.index) : after).trim();
  return { frontmatter, human, managed, hasFence: true };
}

function parseBlocks(source: string): Block[] {
  const lines = source.replace(/\r\n/g, "\n").split("\n");
  const blocks: Block[] = [];
  let index = 0;
  while (index < lines.length) {
    const line = lines[index] ?? "";
    if (!line.trim()) {
      index += 1;
      continue;
    }
    if (line.startsWith("```")) {
      const buf: string[] = [];
      index += 1;
      while (index < lines.length && !(lines[index] ?? "").startsWith("```")) {
        buf.push(lines[index] ?? "");
        index += 1;
      }
      if (index < lines.length) index += 1;
      blocks.push({ kind: "code", text: buf.join("\n") });
      continue;
    }
    if (line.trim().startsWith("|")) {
      const rows: string[][] = [];
      while (index < lines.length && (lines[index] ?? "").trim().startsWith("|")) {
        const raw = (lines[index] ?? "").trim().replace(/^\|/, "").replace(/\|$/, "");
        rows.push(raw.split("|").map((cell) => cell.trim()));
        index += 1;
      }
      const body = rows.filter((row) => !row.every((cell) => /^:?-+:?$/.test(cell)));
      if (body.length) blocks.push({ kind: "table", rows: body });
      continue;
    }
    if (line.startsWith(">")) {
      const buf: string[] = [];
      while (index < lines.length && (lines[index] ?? "").startsWith(">")) {
        buf.push((lines[index] ?? "").replace(/^>\s?/, ""));
        index += 1;
      }
      blocks.push({ kind: "quote", text: buf.join("\n") });
      continue;
    }
    if (/^[-*] /.test(line)) {
      const items: string[] = [];
      while (index < lines.length && /^[-*] /.test(lines[index] ?? "")) {
        items.push((lines[index] ?? "").replace(/^[-*] /, ""));
        index += 1;
      }
      blocks.push({ kind: "ul", items });
      continue;
    }
    if (/^\d+\. /.test(line)) {
      const items: string[] = [];
      while (index < lines.length && /^\d+\. /.test(lines[index] ?? "")) {
        items.push((lines[index] ?? "").replace(/^\d+\. /, ""));
        index += 1;
      }
      blocks.push({ kind: "ol", items });
      continue;
    }
    const heading = /^(#{1,3})\s+(.*)$/.exec(line);
    if (heading) {
      blocks.push({ kind: "h", level: heading[1].length, text: heading[2] });
      index += 1;
      continue;
    }
    if (/^---+$/.test(line.trim())) {
      blocks.push({ kind: "hr" });
      index += 1;
      continue;
    }
    const buf = [line];
    index += 1;
    while (
      index < lines.length &&
      (lines[index] ?? "").trim() &&
      !/^(#{1,3}\s|>|[-*] |\d+\. |\||```)/.test(lines[index] ?? "")
    ) {
      buf.push(lines[index] ?? "");
      index += 1;
    }
    blocks.push({ kind: "p", text: buf.join(" ") });
  }
  return blocks;
}

function safeHref(href: string): string | null {
  const trimmed = href.trim();
  if (/^https?:\/\//i.test(trimmed)) return trimmed;
  return null;
}

function renderInline(text: string, key: string, onWiki?: (name: string) => void): ReactNode {
  const pattern = /(`[^`]+`)|(\*\*[^*]+\*\*)|(\*[^*]+\*)|(\[\[[^\]]+\]\])|(\[[^\]]+\]\([^)\s]+\))/g;
  const nodes: ReactNode[] = [];
  let last = 0;
  let match: RegExpExecArray | null;
  let part = 0;
  while ((match = pattern.exec(text))) {
    if (match.index > last) nodes.push(text.slice(last, match.index));
    const token = match[0];
    const id = `${key}-${part}`;
    if (token.startsWith("`")) {
      nodes.push(
        <code key={id} className="bg-obsidian px-1 py-px font-mono text-[0.92em] text-brass">
          {token.slice(1, -1)}
        </code>,
      );
    } else if (token.startsWith("**")) {
      nodes.push(<strong key={id}>{token.slice(2, -2)}</strong>);
    } else if (token.startsWith("[[")) {
      const name = token.slice(2, -2);
      nodes.push(
        <button
          key={id}
          type="button"
          className="text-paper underline decoration-rule underline-offset-2 hover:decoration-brass"
          onClick={() => onWiki?.(name)}
        >
          {name}
        </button>,
      );
    } else if (token.startsWith("[")) {
      const link = /^\[([^\]]+)\]\(([^)]+)\)$/.exec(token);
      const href = link ? safeHref(link[2]) : null;
      if (link && href) {
        nodes.push(
          <a
            key={id}
            href={href}
            target="_blank"
            rel="noreferrer"
            className="text-brass underline decoration-brass/40 underline-offset-2 hover:decoration-brass"
          >
            {link[1]}
          </a>,
        );
      } else if (link) {
        nodes.push(<span key={id}>{link[1]}</span>);
      }
    } else if (token.startsWith("*")) {
      nodes.push(<em key={id}>{token.slice(1, -1)}</em>);
    }
    last = match.index + token.length;
    part += 1;
  }
  if (last < text.length) nodes.push(text.slice(last));
  return <>{nodes}</>;
}

function BlockView({ block, index, onWiki }: { block: Block; index: number; onWiki?: (name: string) => void }) {
  const key = `b${index}`;
  if (block.kind === "h") {
    const Tag = block.level === 1 ? "h2" : block.level === 2 ? "h3" : "h4";
    const size = block.level === 1 ? "text-[1.35rem]" : block.level === 2 ? "text-[1.12rem]" : "text-[1rem]";
    return (
      <Tag className={`font-display ${size} leading-snug text-paper`}>
        {renderInline(block.text, key, onWiki)}
      </Tag>
    );
  }
  if (block.kind === "p") {
    return <p className="text-[14px] leading-relaxed text-paper/95">{renderInline(block.text, key, onWiki)}</p>;
  }
  if (block.kind === "ul" || block.kind === "ol") {
    const Tag = block.kind === "ul" ? "ul" : "ol";
    return (
      <Tag className={`space-y-1 pl-4 text-[14px] leading-relaxed text-paper/95 ${block.kind === "ul" ? "list-disc" : "list-decimal"}`}>
        {block.items.map((item, itemIndex) => (
          <li key={`${key}-${itemIndex}`}>{renderInline(item, `${key}-${itemIndex}`, onWiki)}</li>
        ))}
      </Tag>
    );
  }
  if (block.kind === "code") {
    return (
      <pre className="overflow-auto border border-rule bg-obsidian p-3 font-mono text-[12px] leading-relaxed text-mist">
        {block.text}
      </pre>
    );
  }
  if (block.kind === "hr") return <hr className="border-rule" />;
  if (block.kind === "table") {
    const [head, ...rest] = block.rows;
    return (
      <div className="overflow-auto border border-rule">
        <table className="w-full border-collapse text-left text-[12px]">
          {head && (
            <thead className="bg-obsidian text-mist">
              <tr>
                {head.map((cell, cellIndex) => (
                  <th key={cellIndex} className="border-b border-rule px-2 py-1.5 font-medium">
                    {renderInline(cell, `${key}-h-${cellIndex}`, onWiki)}
                  </th>
                ))}
              </tr>
            </thead>
          )}
          <tbody>
            {rest.map((row, rowIndex) => (
              <tr key={rowIndex} className="border-t border-rule">
                {row.map((cell, cellIndex) => (
                  <td key={cellIndex} className="px-2 py-1.5 align-top text-paper">
                    {renderInline(cell, `${key}-${rowIndex}-${cellIndex}`, onWiki)}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  }
  const lines = block.text.split("\n");
  const first = lines[0] ?? "";
  const callout = /^\[!([^\]]+)\]\s*(.*)$/.exec(first);
  if (callout) {
    const rest = lines.slice(1).filter((line) => line.trim());
    return (
      <blockquote className="border-l-2 border-brass bg-panel px-3 py-2">
        <div className="text-[11px] text-brass">{callout[1]}</div>
        {callout[2] && (
          <div className="mt-0.5 font-display text-[16px] text-paper">{renderInline(callout[2], `${key}-t`, onWiki)}</div>
        )}
        {rest.map((line, lineIndex) => (
          <p key={lineIndex} className="mt-1 text-[14px] leading-relaxed text-paper/95">
            {renderInline(line, `${key}-q-${lineIndex}`, onWiki)}
          </p>
        ))}
      </blockquote>
    );
  }
  return (
    <blockquote className="border-l-2 border-rule pl-3 text-[14px] leading-relaxed text-mist">
      {lines.map((line, lineIndex) => (
        <p key={lineIndex}>{renderInline(line, `${key}-q-${lineIndex}`, onWiki)}</p>
      ))}
    </blockquote>
  );
}

export function MarkdownView({ source, onWiki }: { source: string; onWiki?: (name: string) => void }) {
  const blocks = parseBlocks(source);
  if (!blocks.length) {
    return <p className="text-[13px] text-faint">This zone is empty.</p>;
  }
  return (
    <div className="space-y-2.5">
      {blocks.map((block, index) => (
        <BlockView key={index} block={block} index={index} onWiki={onWiki} />
      ))}
    </div>
  );
}
