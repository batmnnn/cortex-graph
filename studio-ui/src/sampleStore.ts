import type {
  CaptureRequest,
  CaptureResponse,
  Concept,
  ConceptDetail,
  ConceptLink,
  EnrichResponse,
  ExtractedTerm,
  GraphSnapshot,
  PrivacyState,
  ReadingLink,
  Sighting,
  VaultNote,
} from "./types";

const STOPWORDS = new Set([
  "a", "about", "above", "across", "after", "again", "against", "all", "almost", "alone",
  "along", "already", "also", "although", "always", "am", "among", "an", "and", "another",
  "any", "anyone", "anything", "are", "around", "as", "at", "back", "be", "became", "because",
  "become", "becomes", "been", "before", "being", "below", "between", "both", "but", "by",
  "can", "cannot", "could", "did", "do", "does", "doing", "done", "down", "during", "each",
  "either", "else", "enough", "even", "ever", "every", "few", "first", "for", "from", "further",
  "get", "gets", "getting", "give", "given", "go", "goes", "going", "good", "got", "great",
  "had", "has", "have", "having", "he", "her", "here", "hers", "herself", "him", "himself",
  "his", "how", "however", "i", "if", "in", "into", "is", "it", "its", "itself", "just", "keep",
  "know", "last", "least", "less", "let", "like", "likely", "long", "look", "made", "make",
  "makes", "many", "may", "me", "might", "more", "most", "mostly", "much", "must", "my",
  "need", "never", "new", "next", "no", "none", "nor", "not", "nothing", "now", "of",
  "off", "often", "oh", "ok", "on", "once", "one", "only", "onto", "or", "other", "others",
  "our", "out", "over", "own", "part", "per", "perhaps", "put", "quite", "rather",
  "really", "right", "said", "same", "say", "see", "seem", "seems", "seen", "several", "shall",
  "she", "should", "show", "since", "so", "some", "someone", "something", "still", "such",
  "take", "taken", "than", "that", "the", "their", "them", "then", "there", "these", "they",
  "thing", "things", "think", "this", "those", "though", "through", "thus", "time", "to",
  "today", "together", "too", "toward", "try", "two", "under", "until", "up", "upon", "us",
  "use", "used", "using", "usually", "very", "want", "was", "way", "we", "well", "were",
  "what", "when", "where", "whether", "which", "while", "who", "whom", "whose", "why", "will",
  "with", "within", "without", "work", "working", "would", "year", "years", "yes", "yet", "you",
  "your", "click", "page", "file", "edit", "view", "help", "window", "open", "close", "save",
  "read", "write", "text", "note", "notes", "code", "data", "system", "model", "example",
  "section", "paper", "article", "chapter", "figure", "table", "results", "method", "approach",
  "problem", "solution", "based", "simple", "different", "important", "large", "small", "high",
  "low", "fast", "slow", "better", "best", "first", "second", "third", "http", "https", "www",
  "uses", "avoid", "avoids", "reduce", "reduces", "improve", "improves", "check", "checks",
  "preserve", "preserves", "track", "tracks", "split", "splits", "divide", "divides", "writes",
  "writing", "reading", "create", "creates", "keeps", "store", "stores", "runs", "running",
  "call", "calls", "send", "sends", "shows", "build", "builds", "helps", "allow", "allows",
  "enable", "enables", "provide", "provides", "require", "requires", "contain", "contains",
  "include", "includes", "support", "supports", "mean", "means", "instead", "full", "faster",
  "each", "before", "after", "during", "through", "without", "within", "multiple",
]);

function slugify(name: string): string {
  return name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

function isTechnicalToken(raw: string): boolean {
  const internalUpper = /[a-z]/.test(raw) && /[A-Z]/.test(raw.slice(1));
  const acronym = raw.length >= 2 && raw.length <= 6 && /^[A-Z0-9]+$/.test(raw) && /[A-Z]/.test(raw);
  const hyphen = raw.includes("-") && raw.length >= 5;
  return internalUpper || acronym || hyphen;
}

function titleCase(phrase: string): string {
  return phrase
    .split(/\s+/)
    .map((w) => {
      if (/[A-Z]/.test(w) && isTechnicalToken(w)) return w;
      return w
        .split("-")
        .map((p) => (p ? p.charAt(0).toUpperCase() + p.slice(1).toLowerCase() : ""))
        .join("-");
    })
    .join(" ");
}

function truncateWords(text: string, maxChars: number): string {
  const trimmed = text.trim();
  if (trimmed.length <= maxChars) return trimmed;
  const cut = trimmed.slice(0, maxChars);
  const idx = cut.lastIndexOf(" ");
  return `${idx > maxChars / 2 ? cut.slice(0, idx) : cut}…`;
}

function extractRareTerms(text: string, maxTerms = 6): { total: number; stopwords: number; terms: ExtractedTerm[] } {
  const rawTokens = text
    .split(/[\s,;:\(\)\[\]\{\}"\/\\|]+/)
    .map((t) => t.replace(/^[^a-zA-Z0-9-]+|[^a-zA-Z0-9-]+$/g, "").replace(/\.+$/, ""))
    .filter(Boolean);

  let stopwords = 0;
  const counts = new Map<string, { display: string; occ: number; tech: boolean }>();
  const stream: Array<{ low: string; raw: string; tech: boolean }> = [];

  for (const raw of rawTokens) {
    const low = raw.toLowerCase();
    const tech = isTechnicalToken(raw);
    if (!tech && (STOPWORDS.has(low) || low.length < 3 || /^\d+$/.test(low))) {
      stopwords += 1;
      stream.push({ low: "", raw: "", tech: false });
      continue;
    }
    stream.push({ low, raw, tech });
    if (tech || low.length >= 7) {
      const prev = counts.get(low);
      counts.set(low, { display: prev?.display ?? titleCase(raw), occ: (prev?.occ ?? 0) + 1, tech });
    }
  }

  for (let i = 0; i < stream.length - 1; i += 1) {
    const a = stream[i];
    const b = stream[i + 1];
    if (!a.low || !b.low || a.low === b.low) continue;
    const key = `${a.low} ${b.low}`;
    const prev = counts.get(key);
    counts.set(key, {
      display: prev?.display ?? titleCase(`${a.raw} ${b.raw}`),
      occ: (prev?.occ ?? 0) + 1,
      tech: a.tech || b.tech,
    });
  }

  const scored: ExtractedTerm[] = [];
  for (const [key, item] of counts.entries()) {
    const isBigram = key.includes(" ");
    const lenScore = Math.max(0, Math.min(0.3, (key.length - 4) / 14));
    const rarity = Math.min(
      0.99,
      0.3 + lenScore + (isBigram ? 0.24 : 0) + (item.tech ? 0.22 : 0) + Math.min(0.2, Math.log1p(item.occ) * 0.14),
    );
    if (rarity < 0.62) continue;
    const slug = slugify(item.display);
    if (!slug) continue;
    scored.push({
      name: item.display,
      slug,
      rarity_score: Math.round(rarity * 100) / 100,
      occurrences: item.occ,
    });
  }

  scored.sort((a, b) => b.rarity_score - a.rarity_score || b.occurrences - a.occurrences || a.name.localeCompare(b.name));

  const deduped: ExtractedTerm[] = [];
  for (const term of scored) {
    const low = term.name.toLowerCase();
    const redundant = !low.includes(" ") && deduped.some((k) => k.name.toLowerCase().includes(low));
    if (!redundant) deduped.push(term);
    if (deduped.length >= maxTerms) break;
  }

  return { total: rawTokens.length, stopwords, terms: deduped };
}

function renderMarkdown(
  concept: Concept,
  neighbors: Concept[],
  readingLinks: ReadingLink[],
  sightings: Sighting[],
): string {
  const lines = [
    "---",
    `title: "${concept.name.replace(/"/g, "'")}"`,
    `rarity_score: ${concept.rarity_score.toFixed(2)}`,
    `sightings: ${concept.sighting_count}`,
    `ai_enriched: ${concept.ai_enriched}`,
    "tags: [cortex, concept]",
    "---",
    "",
    `# ${concept.name}`,
    "",
    concept.summary.trim() ||
      "_Captured from your desktop. Click **Enrich with AI** to attach a plain-English summary and reading links._",
    "",
    "## Connected Concepts",
    ...(neighbors.length ? neighbors.map((n) => `- [[${n.name}]]`) : ["- _No linked concepts yet._"]),
    "",
    "## Reading Materials",
    ...(readingLinks.length
      ? readingLinks.map((l) => `- [${l.title}](${l.url}) — ${l.note}`)
      : ["- _No reading materials attached yet._"]),
    "",
    "## Recent Window Sightings",
    ...(sightings.length
      ? sightings.slice(0, 5).map((s) => `- **${s.app_name}** — _${s.window_title}_: "${s.snippet.replace(/\n/g, " ")}"`)
      : ["- _No sightings logged._"]),
    "",
  ];
  return lines.join("\n");
}

class SampleStore {
  private nextConceptId = 1;
  private nextSightingId = 1;
  private nextLinkId = 1;
  private concepts: Concept[] = [];
  private links: ConceptLink[] = [];
  private sightings: Sighting[] = [];
  private readingLinks: ReadingLink[] = [];
  private blockedRules: string[] = [];

  constructor() {
    this.reset();
  }

  reset(): GraphSnapshot {
    this.nextConceptId = 1;
    this.nextSightingId = 1;
    this.nextLinkId = 1;
    this.concepts = [];
    this.links = [];
    this.sightings = [];
    this.readingLinks = [];
    this.blockedRules = [
      "1password",
      "bitwarden",
      "keychain",
      "messages",
      "private browsing",
      "incognito",
      "signal",
      "whatsapp",
      ".env",
    ].sort();

    const now = new Date().toISOString();
    const seeds: Array<{
      name: string;
      rarity: number;
      summary: string;
      app: string;
      window: string;
      snippet: string;
      links: Array<[string, string, string]>;
    }> = [
      {
        name: "PagedAttention",
        rarity: 0.94,
        summary:
          "An attention memory layout inspired by OS virtual memory paging that splits a transformer's KV cache into non-contiguous fixed-size blocks so memory is not wasted on fragmentation.",
        app: "Safari",
        window: "Efficient Memory Management for Large Language Model Serving — arXiv",
        snippet: "PagedAttention divides each sequence's KV cache into blocks that can live anywhere in GPU memory.",
        links: [
          ["vLLM: PagedAttention Paper", "https://arxiv.org/abs/2309.06180", "Original paper introducing paged KV blocks."],
          ["vLLM Architecture Docs", "https://docs.vllm.ai/en/latest/", "How block tables map logical tokens to physical GPU memory."],
        ],
      },
      {
        name: "KV Cache",
        rarity: 0.88,
        summary:
          "Cached key and value tensors from earlier transformer tokens so autoregressive decoding does not recompute attention over the full prompt at every step.",
        app: "VS Code",
        window: "kv_cache.rs — inference-engine",
        snippet: "Each generated token appends one key-value pair per layer into the KV cache.",
        links: [
          ["Transformer Inference Arithmetic", "https://kipp.ly/transformer-inference-arithmetic/", "Clear memory-bandwidth math for KV caching."],
        ],
      },
      {
        name: "Speculative Decoding",
        rarity: 0.91,
        summary:
          "An inference speedup where a small draft model guesses several tokens ahead and the large target model verifies them in one parallel forward pass without changing output quality.",
        app: "Arc",
        window: "Accelerating LLM Decoding with Speculative Sampling — arXiv",
        snippet: "Speculative decoding drafts multiple tokens cheaply and verifies them in parallel.",
        links: [
          ["Fast Inference via Speculative Decoding", "https://arxiv.org/abs/2211.17192", "Foundational paper with acceptance rule proof."],
          ["Hugging Face Assisted Generation", "https://huggingface.co/blog/assisted-generation", "Visual walkthrough of draft-and-verify decoding."],
        ],
      },
      {
        name: "Rejection Sampling",
        rarity: 0.87,
        summary:
          "A Monte Carlo method for sampling from a hard target distribution using proposals from an easier distribution; speculative decoding adapts it so accepted tokens match the target model exactly.",
        app: "Arc",
        window: "Accelerating LLM Decoding with Speculative Sampling — arXiv",
        snippet: "Modified rejection sampling accepts a draft token with probability min(1, p(x)/q(x)).",
        links: [
          ["Rejection Sampling — Wikipedia", "https://en.wikipedia.org/wiki/Rejection_sampling", "Short geometric intuition and algorithm."],
        ],
      },
      {
        name: "Virtual Memory",
        rarity: 0.82,
        summary:
          "An operating system abstraction that maps contiguous virtual addresses onto non-contiguous physical pages via a page table.",
        app: "Preview",
        window: "Operating Systems: Three Easy Pieces — Chapter 18 Paging",
        snippet: "Paging splits virtual memory into fixed-size pages mapped by a per-process page table.",
        links: [
          ["OSTEP: Paging Introduction", "https://pages.cs.wisc.edu/~remzi/OSTEP/vm-paging.pdf", "Classic textbook chapter explaining page tables."],
        ],
      },
      {
        name: "Vector Clock",
        rarity: 0.89,
        summary:
          "A logical timestamp array maintained by each node in a distributed system to detect causality and concurrent conflicts without relying on synchronized wall clocks.",
        app: "Safari",
        window: "Designing Data-Intensive Applications — Chapter 5 Replication",
        snippet: "Vector clocks track causal history across replicas so concurrent writes are never silently dropped.",
        links: [
          ["Vector Clock — Wikipedia", "https://en.wikipedia.org/wiki/Vector_clock", "Algorithm and partial-order rules."],
        ],
      },
      {
        name: "CRDT",
        rarity: 0.86,
        summary:
          "Conflict-Free Replicated Data Types are data structures that can be edited independently on multiple devices and merged automatically without coordination.",
        app: "VS Code",
        window: "sync_notes.rs — local-first-sync",
        snippet: "CRDTs guarantee strong eventual consistency when offline edits merge.",
        links: [["crdt.tech", "https://crdt.tech/", "Curated papers, talks, and implementations for CRDTs."]],
      },
      {
        name: "SQLite WAL",
        rarity: 0.84,
        summary:
          "Write-Ahead Logging in SQLite appends changes to a separate log file so readers never block writers and local apps stay fast and crash-safe.",
        app: "Terminal",
        window: "sqlite3 cortex.sqlite",
        snippet: "Enabling PRAGMA journal_mode = WAL lets the web UI read while the desktop watcher writes.",
        links: [
          ["SQLite Write-Ahead Logging Docs", "https://www.sqlite.org/wal.html", "Official guide to WAL mode and checkpointing."],
        ],
      },
    ];

    const byName = new Map<string, number>();
    for (const s of seeds) {
      const id = this.nextConceptId++;
      this.concepts.push({
        id,
        name: s.name,
        slug: slugify(s.name),
        summary: s.summary,
        rarity_score: s.rarity,
        sighting_count: 1,
        ai_enriched: true,
        first_seen_at: now,
        last_seen_at: now,
      });
      this.sightings.push({
        id: this.nextSightingId++,
        concept_id: id,
        app_name: s.app,
        window_title: s.window,
        snippet: s.snippet,
        seen_at: now,
      });
      for (const [title, url, note] of s.links) {
        this.readingLinks.push({ id: this.nextLinkId++, concept_id: id, title, url, note });
      }
      byName.set(s.name, id);
    }

    const edges: Array<[string, string, string]> = [
      ["PagedAttention", "KV Cache", "optimizes"],
      ["PagedAttention", "Virtual Memory", "inspired-by"],
      ["Speculative Decoding", "Rejection Sampling", "uses"],
      ["Speculative Decoding", "KV Cache", "co-occurred"],
      ["Vector Clock", "CRDT", "co-occurred"],
      ["CRDT", "SQLite WAL", "local-first"],
    ];
    for (const [a, b, rel] of edges) {
      const idA = byName.get(a);
      const idB = byName.get(b);
      if (idA && idB) this.addOrBumpLink(idA, idB, rel);
    }

    return this.graph();
  }

  private addOrBumpLink(a: number, b: number, relation: string) {
    if (a === b) return;
    const [source_id, target_id] = a < b ? [a, b] : [b, a];
    const existing = this.links.find((l) => l.source_id === source_id && l.target_id === target_id);
    if (existing) {
      existing.weight += 1;
      existing.relation = relation;
    } else {
      this.links.push({ source_id, target_id, relation, weight: 1 });
    }
  }

  graph(): GraphSnapshot {
    return {
      stats: {
        total_concepts: this.concepts.length,
        total_links: this.links.length,
        total_sightings: this.sightings.length,
        enriched_concepts: this.concepts.filter((c) => c.ai_enriched).length,
      },
      concepts: this.concepts.map((c) => ({ ...c })),
      links: this.links.map((l) => ({ ...l })),
    };
  }

  conceptDetail(id: number): ConceptDetail {
    const concept = this.concepts.find((c) => c.id === id);
    if (!concept) throw new Error(`Concept ${id} not found`);
    const neighborIds = new Set<number>();
    for (const l of this.links) {
      if (l.source_id === id) neighborIds.add(l.target_id);
      if (l.target_id === id) neighborIds.add(l.source_id);
    }
    const neighbors = this.concepts.filter((c) => neighborIds.has(c.id)).map((c) => ({ ...c }));
    const sightings = this.sightings.filter((s) => s.concept_id === id).reverse();
    const reading_links = this.readingLinks.filter((r) => r.concept_id === id);
    const markdown = renderMarkdown(concept, neighbors, reading_links, sightings);
    return { concept: { ...concept }, neighbors, sightings, reading_links, markdown };
  }

  deleteConcept(id: number): { ok: boolean } {
    this.concepts = this.concepts.filter((c) => c.id !== id);
    this.links = this.links.filter((l) => l.source_id !== id && l.target_id !== id);
    this.sightings = this.sightings.filter((s) => s.concept_id !== id);
    this.readingLinks = this.readingLinks.filter((r) => r.concept_id !== id);
    return { ok: true };
  }

  capture(req: CaptureRequest): CaptureResponse {
    const combined = `${req.app_name} ${req.window_title}`.toLowerCase();
    const matched = this.blockedRules.find((r) => r.trim() && combined.includes(r.toLowerCase()));
    if (matched) {
      return {
        blocked: true,
        blocked_rule: matched,
        total_tokens: 0,
        stopwords_removed: 0,
        extracted_terms: [],
        saved_concepts: [],
        links_created: 0,
      };
    }

    const report = extractRareTerms(req.text, 6);
    const now = new Date().toISOString();
    const snippet = req.text.trim().slice(0, 220);
    const saved: Concept[] = [];

    for (const term of report.terms) {
      let concept = this.concepts.find((c) => c.slug === term.slug);
      if (concept) {
        concept.sighting_count += 1;
        concept.rarity_score = Math.max(concept.rarity_score, term.rarity_score);
        concept.last_seen_at = now;
      } else {
        concept = {
          id: this.nextConceptId++,
          name: term.name,
          slug: term.slug,
          summary: "",
          rarity_score: term.rarity_score,
          sighting_count: 1,
          ai_enriched: false,
          first_seen_at: now,
          last_seen_at: now,
        };
        this.concepts.push(concept);
      }
      this.sightings.push({
        id: this.nextSightingId++,
        concept_id: concept.id,
        app_name: req.app_name,
        window_title: req.window_title,
        snippet,
        seen_at: now,
      });
      saved.push({ ...concept });
    }

    let linksCreated = 0;
    for (let i = 0; i < saved.length; i += 1) {
      for (let j = i + 1; j < saved.length; j += 1) {
        this.addOrBumpLink(saved[i].id, saved[j].id, "co-occurred");
        linksCreated += 1;
      }
    }

    return {
      blocked: false,
      blocked_rule: null,
      total_tokens: report.total,
      stopwords_removed: report.stopwords,
      extracted_terms: report.terms,
      saved_concepts: saved,
      links_created: linksCreated,
    };
  }

  enrich(id: number): EnrichResponse {
    const concept = this.concepts.find((c) => c.id === id);
    if (!concept) throw new Error(`Concept ${id} not found`);
    const latest = this.sightings.filter((s) => s.concept_id === id).at(-1);
    const encoded = encodeURIComponent(concept.name);
    concept.summary = latest?.snippet
      ? `${concept.name} appeared in ${latest.app_name} ("${latest.window_title}"): "${truncateWords(latest.snippet, 160)}". Connect OPENAI_API_KEY on the local Rust server for live AI summaries.`
      : `${concept.name} is a domain concept tracked in your knowledge graph. Connect OPENAI_API_KEY on the local Rust server for custom AI summaries.`;
    concept.ai_enriched = true;

    this.readingLinks = this.readingLinks.filter((r) => r.concept_id !== id);
    const defaults: Array<[string, string, string]> = [
      [`${concept.name} — Wikipedia Overview`, `https://en.wikipedia.org/w/index.php?search=${encoded}`, "Quick conceptual definition and background."],
      [`${concept.name} — arXiv Papers`, `https://arxiv.org/search/?query=${encoded}&searchtype=all`, "Primary research papers and derivations."],
      [`${concept.name} — GitHub Implementations`, `https://github.com/search?q=${encoded}&type=repositories`, "Open-source code examples to inspect hands-on."],
    ];
    for (const [title, url, note] of defaults) {
      this.readingLinks.push({ id: this.nextLinkId++, concept_id: id, title, url, note });
    }

    return { detail: this.conceptDetail(id), source: "demo-fallback" };
  }

  vault(): VaultNote[] {
    return this.concepts.map((c) => {
      const detail = this.conceptDetail(c.id);
      const file_name = `${c.name.replace(/[\/\\:*?"<>|]/g, "-")}.md`;
      return {
        concept_id: c.id,
        concept_name: c.name,
        file_name,
        rel_path: `Concepts/${file_name}`,
        markdown: detail.markdown,
      };
    });
  }

  privacy(): PrivacyState {
    return {
      blocked_rules: [...this.blockedRules],
      recent_sightings: [...this.sightings].reverse().slice(0, 25),
    };
  }

  addPrivacyRule(pattern: string): string[] {
    const clean = pattern.trim().toLowerCase();
    if (clean && !this.blockedRules.includes(clean)) {
      this.blockedRules.push(clean);
      this.blockedRules.sort();
    }
    return [...this.blockedRules];
  }

  removePrivacyRule(pattern: string): string[] {
    const clean = pattern.trim().toLowerCase();
    this.blockedRules = this.blockedRules.filter((r) => r !== clean);
    return [...this.blockedRules];
  }
}

export const sampleStore = new SampleStore();
