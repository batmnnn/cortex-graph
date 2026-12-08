import type {
  CaptureAppsState,
  CaptureRequest,
  CaptureResponse,
  Concept,
  ConceptDetail,
  ConceptLink,
  EnrichResponse,
  ExtractedTerm,
  GraphSnapshot,
  InstalledApp,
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
  "your", "click", "page", "pages", "file", "files", "edit", "view", "help", "window", "windows",
  "open", "close", "save", "copy", "paste", "search", "menu", "settings", "preferences", "tab",
  "tabs", "home", "button", "link", "links", "read", "reads", "write", "text", "note", "notes",
  "code", "data", "system", "model", "models", "example", "examples", "section", "paper",
  "article", "chapter", "figure", "table", "results", "method", "methods", "approach", "problem",
  "solution", "based", "simple", "different", "important", "large", "small", "high", "low",
  "fast", "slow", "better", "best", "second", "third", "http", "https", "www", "com", "org",
  "html", "json", "true", "false", "null", "localhost", "account", "accounts", "accessibility",
  "privacy", "security", "password", "passwords", "wallet", "apple", "siri", "intelligence",
  "control", "center", "desktop", "dock", "notification", "notifications", "general",
  "appearance", "display", "sound", "battery", "wifi", "bluetooth", "sharing", "user", "users",
  "group", "groups", "profile", "login", "logout", "signin", "signup", "email", "phone",
  "message", "messages", "channel", "channels", "thread", "threads", "reply", "inbox", "unread",
  "draft", "sent", "delete", "remove", "cancel", "confirm", "submit", "continue", "previous",
  "loading", "update", "updates", "upgrade", "download", "downloads", "upload", "install",
  "installed", "version", "terms", "policy", "cookie", "cookies", "subscribe", "follow", "share",
  "comment", "comments", "post", "posts", "feed", "explore", "trending", "bookmark", "bookmarks",
  "history", "extension", "extensions", "screen", "finder", "sidebar", "toolbar", "status",
  "error", "warning", "info", "debug", "default", "custom", "auto", "manual", "enabled",
  "disabled", "active", "inactive", "online", "offline", "public", "private", "local", "remote",
  "personal", "workspace", "project", "projects", "folder", "folders", "document", "documents",
  "untitled", "touch", "id", "app", "apps", "name", "title", "value", "type", "item", "items",
  "list", "mode", "state", "level", "size", "count", "total", "number", "numbers", "change",
  "changes", "start", "stop", "pause", "resume", "reset", "clear", "refresh", "reload", "filter",
  "sort", "select", "selected", "focus", "focused", "press", "enter", "escape", "return",
  "shift", "command", "option", "leader", "follower", "team", "meeting", "standup", "slides",
  "review", "design", "discussions", "question", "answer", "chat", "summary", "reading",
  "materials", "connected", "concepts", "sightings", "recent", "outgoing", "mentions", "linked",
  "vault", "graph", "cortex", "obsidian", "brave", "chrome", "safari", "cursor", "slack",
  "whatsapp", "zoom", "notion", "github", "google", "youtube", "twitter", "reddit", "arxiv",
  "wikipedia", "linkedin", "instagram", "facebook", "tiktok", "discord", "telegram", "spotify",
  "netflix", "gmail", "outlook", "figma", "linear", "jira", "vercel", "dropbox", "iphone",
  "ipad", "macbook", "icloud", "macos", "imessage", "facetime", "usage", "percent", "bytes",
  "megabytes", "gigabytes", "startup", "startups", "founder", "founders", "company", "companies",
  "hiring", "career", "careers", "job", "jobs", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday",
  "january", "february", "march", "april", "june", "july", "august", "september", "october",
  "november", "december", "yesterday", "tomorrow", "morning", "evening", "minute", "minutes",
  "hour", "hours", "seconds", "day", "days", "week", "weeks", "month", "months", "uses", "avoid",
  "avoids", "reduce", "reduces", "reducing", "improve", "improves", "improving", "check",
  "checks", "checking", "preserve", "preserves", "preserving", "track", "tracks", "tracking",
  "split", "splits", "splitting", "divide", "divides", "dividing", "writes", "writing", "create",
  "creates", "creating", "keeps", "keeping", "store", "stores", "storing", "runs", "running",
  "call", "calls", "calling", "send", "sends", "sending", "shows", "showing", "build", "builds",
  "building", "helps", "helping", "allow", "allows", "allowing", "enable", "enables", "enabling",
  "provide", "provides", "providing", "require", "requires", "requiring", "contain", "contains",
  "containing", "include", "includes", "including", "support", "supports", "supporting", "mean",
  "means", "instead", "full", "faster", "multiple", "replicate", "replicates", "replicating",
  "commit", "commits", "committing", "verify", "verifies", "verifying", "compute", "computes",
  "computing", "process", "processes", "processing", "handle", "handles", "handling", "manage",
  "manages", "managing", "updating", "fetch", "fetches", "render", "renders", "connect",
  "connects", "appear", "appears", "appeared", "capture", "captures", "captured", "capturing",
  "watch", "watches", "watching", "monitor", "monitors", "monitoring", "describe", "describes",
  "explain", "explains", "compare", "compares", "ensure", "ensures", "prevent", "prevents",
  "detect", "detects", "perform", "performs", "achieve", "achieves", "obtain", "obtains",
  "apply", "applies", "define", "defines", "represent", "represents", "generate", "generates",
  "produce", "produces", "returns", "pass", "passes", "passed", "receive", "receives", "accept",
  "accepts", "wait", "waits", "block", "blocks", "blocked", "drop", "drops", "dropped", "match",
  "matches", "matched", "found", "missing", "available", "possible", "necessary", "common",
  "standard", "current", "existing", "original", "entire", "single", "various", "certain",
  "specific", "particular", "similar", "separate", "actual", "final", "initial", "direct",
  "directly", "automatically", "manually", "quickly", "easily", "simply", "completely",
  "actually", "probably", "especially", "typically", "generally", "normally", "properly",
  "cleanly", "correctly", "moving", "finishing", "quick", "modified", "tiling", "score", "term",
  "training", "quadratic",
]);

const KNOWN_TECH_ACRONYMS = new Set([
  "CRDT", "SRAM", "HBM", "DRAM", "CUDA", "SIMD", "LLVM", "WASM", "GRPC", "MQTT", "ACID",
  "MVCC", "WAL", "RAFT", "BPE", "RLHF", "DPO", "GRPO", "LORA", "QLORA", "MOE", "GQA", "MQA",
  "ROPE", "FP8", "FP16", "BF16", "INT4", "INT8", "AVX2", "AVX512", "NVME", "RDMA", "EBPF",
  "LSM", "RAG", "LLM", "NLP", "CNN", "RNN", "GAN", "VAE", "SGD", "SVD", "FFT", "DFT", "BFS",
  "DFS", "DAG", "BST", "LRU", "LFU", "FIFO", "LIFO", "TCP", "UDP", "DNS", "TLS", "SSL", "SSH",
  "JWT", "HTTP3", "NUMA", "POSIX", "PCIE", "ZKP", "SNARK", "STARK", "BM25", "HNSW", "FAISS",
  "TPU", "FPGA", "ASIC", "ONNX", "VLLM", "MLX", "SSA", "AST", "JIT", "OTEL", "QPU", "QAOA",
  "VQE", "QEC", "MPC", "FHE", "TEE", "SGX", "BFT", "PBFT", "DHT", "BGP", "QUIC", "SCTP",
  "RPC", "IPC", "DMA", "MMU", "TLB", "ECC", "AES", "RSA", "HMAC", "ECDSA", "ED25519",
  "SCRYPT", "ARGON2", "SQL", "ROCM", "TRITON", "MHA", "MLA", "SSM", "MCTS",
]);

const PHRASE_TECH_PREFIXES = new Set([
  "KV", "KL", "L1", "L2", "L3", "IO", "OS", "DB", "GC", "QP", "LP", "EM", "Z3", "OT", "RL",
]);

const NON_TECH_HYPHENS = new Set([
  "sign-in", "sign-up", "log-in", "log-out", "up-to-date", "real-time", "built-in",
  "follow-up", "step-by-step", "end-to-end", "non-stop", "well-known", "high-level",
  "low-level", "long-term", "short-term", "open-source", "read-only", "drop-down",
  "pop-up", "check-in", "plug-in", "add-on", "set-up", "auto-save", "re-run",
  "co-occurred", "plain-english", "ai-related", "cortex-graph", "local-first",
  "full-time", "part-time", "self-hosted", "hands-on", "one-click", "two-word",
  "non-empty", "in-memory", "on-disk", "out-of-the-box", "day-to-day", "peer-to-peer",
  "real-world", "ml-driven", "ai-driven", "data-driven", "spin-offs", "trade-offs",
  "start-ups", "co-founder", "cross-functional", "state-of-the-art", "large-scale",
  "high-value", "low-frequency", "user-editable", "self-contained",
]);

const DOMAIN_WORDS = new Set([
  "attention", "transformer", "transformers", "speculative", "decoding", "sampling", "rejection",
  "quantization", "distillation", "backpropagation", "gradient", "gradients", "tensor", "tensors",
  "matrix", "matrices", "multiplication", "arithmetic", "intensity", "embedding", "embeddings",
  "tokenizer", "tokenization", "logits", "softmax", "layernorm", "rmsnorm", "rotary",
  "positional", "pruning", "lora", "qlora", "inference", "prefill", "allreduce",
  "microbatch", "autograd", "perplexity", "divergence", "entropy", "diffusion", "denoising",
  "latent", "autoencoder", "contrastive", "retrieval", "reranking", "hnsw", "faiss", "bm25",
  "bellman", "variational", "bayesian", "markov", "gibbs", "stochastic", "regularization",
  "convolution", "convolutional", "recurrent", "autoregressive", "kv", "flashattention",
  "pagedattention", "rope", "moe", "gqa", "mqa", "rlhf", "dpo", "grpo", "prompt", "injection",
  "jailbreak", "interpretability", "explainability", "alignment", "reinforcement", "finetuning",
  "subroutine", "subroutines", "combinatorial", "classical", "optimization", "quantum", "qubit",
  "qubits", "circuit", "circuits", "compilation", "compiler", "bytecode", "jit", "ssa", "ast",
  "parser", "lexer", "neurips", "icml", "iclr",
  "bandwidth", "bottleneck", "bottlenecks", "latency", "throughput", "memory", "virtual",
  "paging", "cache", "caching", "eviction", "consensus", "quorum", "raft", "paxos", "byzantine",
  "linearizability", "serializability", "vector", "clock", "clocks", "lamport", "merkle",
  "bloom", "hashing", "sharding", "partition", "partitions", "replication", "recovery", "crash",
  "durability", "compaction", "checkpoint", "checkpointing", "wal", "btree", "lsm", "indexing",
  "planner", "optimizer", "sqlite", "postgres", "postgresql", "mvcc", "acid", "isolation",
  "snapshot", "idempotency", "idempotent", "causal", "gossip", "crdt", "crdts", "backpressure",
  "deadlock", "livelock", "starvation", "mutex", "semaphore", "concurrency", "parallelism",
  "coroutine", "coroutines", "atomic", "atomics", "lockfree", "waitfree", "kernel", "syscall",
  "syscalls", "socket", "sockets", "scheduler", "allocator", "arena", "slab", "jemalloc",
  "ebpf", "mmap", "rdma", "nvme", "simd", "vectorization", "pipelining", "prefetching",
  "speculation", "microarchitecture", "warp", "cuda", "triton", "sram", "hbm", "dram", "tpu",
  "fpga", "asic", "webgpu", "wasm", "webassembly", "llvm", "runtime", "telemetry",
  "observability", "flamegraph", "profiler", "hypervisor", "unikernel", "microkernel",
  "kubernetes", "grpc", "protobuf", "graphql", "appendentries", "log",
  "cryptography", "cipher", "elliptic", "homomorphic", "zkp", "snark", "stark",
  "eigenvalue", "eigenvalues", "eigenvector", "manifold", "convex", "convexity", "jacobian",
  "hessian", "fourier", "laplacian", "spectral", "topology", "heuristic", "heuristics",
  "amortized", "asymptotic", "isomorphism", "homomorphism", "polymorphism", "automata",
  "polynomial", "sublinear", "bilinear", "dijkstra", "topological", "acyclic",
  "combinatorics", "probabilistic", "deterministic", "monte", "carlo", "simplex", "duality",
  "lagrangian", "differential", "integral", "sparse", "dense", "compression", "codec",
  "encoding", "serialization", "deserialization", "memoization", "pytorch", "tensorflow",
  "mapreduce", "tensorrt", "treesitter", "vllm",
]);

const COMPOUND_MODIFIERS = new Set([
  "network", "distributed", "concurrent", "parallel", "asynchronous", "synchronous",
  "federated", "consistent", "hierarchical", "relational", "columnar", "inverted",
  "semantic", "syntactic", "symbolic", "numerical", "adversarial", "generative",
  "discriminative", "multimodal", "unsupervised", "supervised", "transfer", "dynamic",
  "static", "linear", "nonlinear", "binary", "logical", "physical", "eventual", "strong",
  "weak", "strict", "soft", "hard", "sparse", "dense", "local", "non-blocking",
  "zero-copy", "lock-free", "wait-free", "write-ahead", "warp-level", "kv-cache",
  "multi-head", "self-attention", "cross-attention", "log-structured", "copy-on-write",
  "memory-mapped", "cache-oblivious", "half-precision", "mixed-precision", "low-rank",
  "state-space", "zero-knowledge", "byzantine-fault", "foundation",
]);

const DOMAIN_SUFFIXES = [
  "izability", "morphism", "chastic", "nomial", "cyclic", "hedral", "bolic", "tropic",
];

const CAMEL_TECH_ROOTS = [
  "attention", "cache", "graph", "sql", "torch", "tensor", "gpu", "cpu", "norm", "grad",
  "vec", "tree", "hash", "lock", "sync", "alloc", "mem", "page", "log", "raft", "paxos",
  "codec", "parse", "lex", "jit", "wasm", "cuda", "triton", "kernel", "socket", "rpc",
  "proto", "byte", "bit", "quant", "embed", "token", "infer", "decode", "sample", "reduce",
  "map", "spark", "flink", "kafka", "redis", "mongo", "sqlite", "postgres", "entries",
  "prompt", "guard", "llm", "net", "former", "bert", "gpt", "llama", "mlx", "onnx",
];

const FILE_EXTENSIONS = [
  ".rs", ".ts", ".tsx", ".js", ".jsx", ".py", ".md", ".json", ".toml", ".yaml", ".yml",
  ".html", ".css", ".scss", ".sqlite", ".db", ".sql", ".sh", ".zsh", ".txt", ".log",
  ".png", ".jpg", ".jpeg", ".gif", ".svg", ".pdf", ".dmg", ".app", ".exe", ".zip", ".tar",
  ".gz", ".lock", ".env", ".com", ".org", ".net", ".io", ".ai", ".dev", ".bot", ".gov", ".edu",
];

function slugify(name: string): string {
  return name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

function isRandomId(raw: string, low: string): boolean {
  const hasDigit = /[0-9]/.test(raw);
  const hasUpper = /[A-Z]/.test(raw);
  const hasLower = /[a-z]/.test(raw);
  if (hasDigit && hasUpper && hasLower && !raw.includes("-")) return true;
  let transitions = 0;
  let prev: boolean | null = null;
  for (const ch of raw.replace(/[^a-zA-Z]/g, "")) {
    const up = ch >= "A" && ch <= "Z";
    if (prev !== null && prev !== up) transitions += 1;
    prev = up;
  }
  if (transitions >= 4) return true;
  if (hasUpper && hasLower && low.length >= 6 && !raw.includes("-") && !/[aeiouy]/.test(low)) return true;
  return false;
}

function isJunkToken(raw: string, low: string): boolean {
  if (!low) return true;
  if (low.startsWith("http") || low.startsWith("www.") || low.includes("://")) return true;
  if (FILE_EXTENSIONS.some((ext) => low.endsWith(ext))) return true;
  const alpha = (raw.match(/[a-zA-Z]/g) ?? []).length;
  const digits = (raw.match(/[0-9]/g) ?? []).length;
  if (alpha < 2 || digits > alpha) return true;
  if (raw.length >= 7 && digits >= 2 && /^[0-9a-fA-F-]+$/.test(raw)) return true;
  if (isRandomId(raw, low)) return true;
  if (raw.includes(".") || raw.includes("_")) return true;
  return false;
}

const TECH_HYPHEN_COMPOUNDS = new Set([
  "write-ahead", "lock-free", "wait-free", "zero-copy", "copy-on-write", "log-structured",
  "cache-oblivious", "memory-mapped", "self-attention", "cross-attention", "multi-head",
  "warp-level", "kv-cache", "fine-tuning", "ring-allreduce", "read-repair", "bit-packing",
  "half-precision", "mixed-precision", "low-rank", "cross-entropy", "state-space",
  "zero-knowledge", "byzantine-fault", "event-sourcing", "thread-safe", "numa-aware",
  "prompt-injection", "chain-of-thought", "zero-shot", "few-shot", "in-context",
]);

function isCamelCase(raw: string): boolean {
  return /[a-z]/.test(raw) && /[A-Z]/.test(raw.slice(1));
}

function isKnownAcronym(raw: string): boolean {
  return raw.length >= 3 && raw.length <= 7 && /^[A-Z0-9]+$/.test(raw) && KNOWN_TECH_ACRONYMS.has(raw);
}

function isTechnicalToken(raw: string): boolean {
  const low = raw.toLowerCase();
  const camel = isCamelCase(raw) && (DOMAIN_WORDS.has(low) || CAMEL_TECH_ROOTS.some((r) => low.includes(r)));
  const acronym = isKnownAcronym(raw);
  const hyphen =
    raw.includes("-") &&
    raw.length >= 6 &&
    !raw.startsWith("-") &&
    !raw.endsWith("-") &&
    !NON_TECH_HYPHENS.has(low) &&
    raw.split("-").every(Boolean) &&
    (TECH_HYPHEN_COMPOUNDS.has(low) || low.split("-").some((p) => DOMAIN_WORDS.has(p)));
  return camel || acronym || hyphen;
}

function isDomainWord(low: string): boolean {
  if (DOMAIN_WORDS.has(low)) return true;
  if (low.length >= 9 && DOMAIN_SUFFIXES.some((s) => low.endsWith(s))) return true;
  if (low.includes("-") && !NON_TECH_HYPHENS.has(low)) {
    return TECH_HYPHEN_COMPOUNDS.has(low) || low.split("-").some((p) => DOMAIN_WORDS.has(p));
  }
  return false;
}

function titleCase(phrase: string): string {
  return phrase
    .split(/\s+/)
    .map((w) => {
      if (PHRASE_TECH_PREFIXES.has(w) || isKnownAcronym(w) || (isCamelCase(w) && isTechnicalToken(w))) return w;
      return w
        .split("-")
        .map((p) => {
          if (PHRASE_TECH_PREFIXES.has(p) || isKnownAcronym(p)) return p;
          return p ? p.charAt(0).toUpperCase() + p.slice(1).toLowerCase() : "";
        })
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
  let total = 0;
  let stopwords = 0;
  const counts = new Map<string, { display: string; occ: number; tech: boolean; domainHits: number }>();
  const stream: Array<{ low: string; raw: string; tech: boolean; domain: boolean; modifier: boolean; prefixOnly: boolean } | null> = [];

  for (const segment of text.split(/[\n\r,;:\(\)\[\]\{\}"\/\\|!?&—–•·→]+/)) {
    if (stream.length && stream[stream.length - 1] !== null) stream.push(null);
    for (const piece of segment.split(/\s+/)) {
      const endsSentence = piece.endsWith(".");
      const raw = piece.replace(/^[^a-zA-Z0-9._-]+|[^a-zA-Z0-9._-]+$/g, "").replace(/\.+$/, "");
      if (!raw) {
        if (endsSentence) stream.push(null);
        continue;
      }
      total += 1;
      const low = raw.toLowerCase();
      const prefixTech = PHRASE_TECH_PREFIXES.has(raw);
      if (!prefixTech && isJunkToken(raw, low)) {
        stopwords += 1;
        stream.push(null);
        continue;
      }
      if (!prefixTech && STOPWORDS.has(low)) {
        stopwords += 1;
        stream.push(null);
        continue;
      }
      const tech = isTechnicalToken(raw);
      const domain = isDomainWord(low);
      const modifier = COMPOUND_MODIFIERS.has(low);
      if (!tech && !prefixTech && !domain && !modifier && (low.length < 3 || /^\d+$/.test(low))) {
        stopwords += 1;
        stream.push(null);
        continue;
      }
      stream.push({ low, raw, tech, domain, modifier, prefixOnly: prefixTech && !tech });
      if (!prefixTech && (tech || (domain && low.length >= 9))) {
        const prev = counts.get(low);
        counts.set(low, {
          display: prev?.display ?? titleCase(raw),
          occ: (prev?.occ ?? 0) + 1,
          tech: (prev?.tech ?? false) || tech,
          domainHits: Math.max(prev?.domainHits ?? 0, domain ? 1 : 0),
        });
      }
      if (endsSentence) stream.push(null);
    }
  }

  for (let i = 0; i < stream.length - 1; i += 1) {
    const a = stream[i];
    const b = stream[i + 1];
    if (!a || !b || a.low === b.low || b.prefixOnly) continue;
    const aValid = a.domain || a.tech || a.modifier || a.prefixOnly;
    const bValid = b.domain || b.tech;
    if (!aValid || !bValid) continue;
    const hasTech = a.tech || b.tech || a.prefixOnly;
    const domainHits = (a.domain ? 1 : 0) + (b.domain ? 1 : 0) + (!a.domain && a.modifier ? 1 : 0);
    if (!hasTech && domainHits < 2) continue;

    const key = `${a.low} ${b.low}`;
    const prev = counts.get(key);
    counts.set(key, {
      display: prev?.display ?? titleCase(`${a.raw} ${b.raw}`),
      occ: (prev?.occ ?? 0) + 1,
      tech: (prev?.tech ?? false) || hasTech,
      domainHits: Math.max(prev?.domainHits ?? 0, Math.min(2, domainHits)),
    });
  }

  const scored: ExtractedTerm[] = [];
  for (const [key, item] of counts.entries()) {
    if (!item.tech && item.domainHits === 0) continue;
    const isBigram = key.includes(" ");
    const lenScore = Math.max(0, Math.min(0.2, (key.length - 5) / 18));
    const domainBonus = item.domainHits === 0 ? 0 : item.domainHits === 1 ? 0.2 : 0.28;
    const rarity = Math.min(
      0.99,
      0.22 + lenScore + (isBigram ? 0.14 : 0) + (item.tech ? 0.26 : 0) + domainBonus + Math.min(0.14, Math.log1p(item.occ) * 0.1),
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
    const stem = low.endsWith("s") ? low.slice(0, -1) : low;
    const redundant = deduped.some((k) => {
      const klow = k.name.toLowerCase();
      const kstem = klow.endsWith("s") ? klow.slice(0, -1) : klow;
      return stem === kstem || (!low.includes(" ") && klow.includes(low));
    });
    if (!redundant) deduped.push(term);
    if (deduped.length >= maxTerms) break;
  }

  return { total, stopwords, terms: deduped };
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
  private captureMode: "allowlist" | "all" = "allowlist";
  private demoInstalledApps: Array<{ name: string; path: string }> = [
    { name: "Arc", path: "/Applications/Arc.app" },
    { name: "Brave Browser", path: "/Applications/Brave Browser.app" },
    { name: "Cursor", path: "/Applications/Cursor.app" },
    { name: "Google Chrome", path: "/Applications/Google Chrome.app" },
    { name: "Messages", path: "/System/Applications/Messages.app" },
    { name: "Notes", path: "/System/Applications/Notes.app" },
    { name: "Notion", path: "/Applications/Notion.app" },
    { name: "Obsidian", path: "/Applications/Obsidian.app" },
    { name: "Photos", path: "/System/Applications/Photos.app" },
    { name: "Preview", path: "/System/Applications/Preview.app" },
    { name: "Safari", path: "/System/Applications/Safari.app" },
    { name: "Slack", path: "/Applications/Slack.app" },
    { name: "Spotify", path: "/Applications/Spotify.app" },
    { name: "Terminal", path: "/System/Applications/Utilities/Terminal.app" },
    { name: "Visual Studio Code", path: "/Applications/Visual Studio Code.app" },
    { name: "WhatsApp", path: "/Applications/WhatsApp.app" },
  ];
  private allowedApps: string[] = [];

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
    this.captureMode = "allowlist";
    this.allowedApps = ["Arc", "Brave Browser", "Cursor", "Preview", "Safari", "Terminal", "Visual Studio Code"];
    this.blockedRules = [
      "1password",
      "activity monitor",
      "bitwarden",
      "control center",
      "cortex -",
      "cortex —",
      "incognito",
      "keychain",
      "localhost:14780",
      "127.0.0.1:14780",
      "messages",
      "passwords",
      "private browsing",
      "signal",
      "system preferences",
      "system settings",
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

  upsertLink(sourceId: number, targetId: number, relation = "related"): GraphSnapshot {
    if (sourceId !== targetId) {
      const [a, b] = sourceId < targetId ? [sourceId, targetId] : [targetId, sourceId];
      const rel = relation.trim() || "related";
      const existing = this.links.find((l) => l.source_id === a && l.target_id === b);
      if (existing) {
        existing.relation = rel;
      } else {
        this.links.push({ source_id: a, target_id: b, relation: rel, weight: 1 });
      }
    }
    return this.graph();
  }

  deleteLink(sourceId: number, targetId: number): GraphSnapshot {
    const [a, b] = sourceId < targetId ? [sourceId, targetId] : [targetId, sourceId];
    this.links = this.links.filter((l) => !(l.source_id === a && l.target_id === b));
    return this.graph();
  }

  private isAppAllowed(appName: string): boolean {
    if (this.captureMode !== "allowlist") return true;
    const aliases = (name: string): string[] => {
      const low = name.trim().toLowerCase();
      if (low === "visual studio code" || low === "vs code" || low === "code") {
        return ["visual studio code", "vs code", "code"];
      }
      if (low === "iterm" || low === "iterm2") return ["iterm", "iterm2"];
      if (low === "zen" || low === "zen browser") return ["zen", "zen browser"];
      return [low];
    };
    const incoming = aliases(appName);
    return this.allowedApps.some((a) => aliases(a).some((x) => incoming.includes(x)));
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
    if (!this.isAppAllowed(req.app_name)) {
      return {
        blocked: true,
        blocked_rule: `app not enabled: ${req.app_name}`,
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

  captureApps(): CaptureAppsState {
    const allowedSet = new Set(this.allowedApps.map((a) => a.toLowerCase()));
    const seen = new Set<string>();
    const installed_apps: InstalledApp[] = this.demoInstalledApps.map((a) => {
      seen.add(a.name.toLowerCase());
      return { name: a.name, path: a.path, enabled: allowedSet.has(a.name.toLowerCase()) };
    });
    for (const custom of this.allowedApps) {
      if (!seen.has(custom.toLowerCase())) {
        installed_apps.push({ name: custom, path: "Custom", enabled: true });
      }
    }
    installed_apps.sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
    return {
      capture_mode: this.captureMode,
      installed_apps,
      allowed_apps: [...this.allowedApps],
    };
  }

  updateCaptureApps(body: { capture_mode?: "allowlist" | "all"; allowed_apps?: string[] }): CaptureAppsState {
    if (body.capture_mode) {
      this.captureMode = body.capture_mode === "allowlist" ? "allowlist" : "all";
    }
    if (body.allowed_apps) {
      const seen = new Set<string>();
      this.allowedApps = body.allowed_apps
        .map((a) => a.trim())
        .filter((a) => {
          const low = a.toLowerCase();
          if (!a || seen.has(low)) return false;
          seen.add(low);
          return true;
        });
    }
    return this.captureApps();
  }

  private demoSessionActive = false;
  private demoSessionStartedAt: number | null = null;
  private demoSessionStoppedAt: number | null = null;

  session(): import("./types").SessionSnapshot {
    const now = Date.now();
    const elapsed = this.demoSessionStartedAt
      ? Math.max(
          0,
          Math.floor(((this.demoSessionActive ? now : this.demoSessionStoppedAt ?? now) - this.demoSessionStartedAt) / 1000),
        )
      : 0;
    return {
      active: this.demoSessionActive,
      watcher_managed: false,
      watcher_pid: null,
      watcher_available: false,
      watcher_error: null,
      started_at: this.demoSessionStartedAt ? new Date(this.demoSessionStartedAt).toISOString() : null,
      stopped_at: this.demoSessionStoppedAt ? new Date(this.demoSessionStoppedAt).toISOString() : null,
      elapsed_seconds: elapsed,
      captures_count: this.demoSessionActive ? 1 : 0,
      concepts_count: this.demoSessionActive ? Math.min(3, this.concepts.length) : 0,
      links_count: this.demoSessionActive ? 2 : 0,
      blocked_count: 0,
      last_app: this.demoSessionActive ? "Demo Mode" : null,
      last_window: this.demoSessionActive ? "Simulated capture session" : null,
      session_concepts: this.demoSessionActive
        ? this.concepts.slice(0, 3).map((c) => ({ id: c.id, name: c.name, rarity_score: c.rarity_score }))
        : [],
      events: this.demoSessionStartedAt
        ? [
            {
              id: 1,
              timestamp: new Date(this.demoSessionStartedAt).toISOString(),
              kind: this.demoSessionActive ? "started" : "stopped",
              app_name: "Cortex",
              window_title: this.demoSessionActive ? "Demo session started" : "Demo session stopped",
              source_url: null,
              concepts: [],
              links_created: 0,
              detail: "Run cortex-server locally for live macOS Accessibility capture",
            },
          ]
        : [],
    };
  }

  startSession(): import("./types").SessionSnapshot {
    this.demoSessionActive = true;
    this.demoSessionStartedAt = Date.now();
    this.demoSessionStoppedAt = null;
    return this.session();
  }

  stopSession(): import("./types").SessionSnapshot {
    this.demoSessionActive = false;
    this.demoSessionStoppedAt = Date.now();
    return this.session();
  }

  private demoAiEnabled = false;
  private demoAiProvider = "groq";
  private demoAiKeys: Record<string, string> = {};
  private demoAiModels: Record<string, string> = {
    groq: "openai/gpt-oss-120b",
    openrouter: "openai/gpt-4o-mini",
    openai: "gpt-4o-mini",
  };

  aiSettings(): import("./types").AiSettings {
    const defs = [
      { id: "groq", label: "Groq", default_model: "openai/gpt-oss-120b", suggested_models: ["openai/gpt-oss-120b", "openai/gpt-oss-20b", "qwen/qwen3.8-27b", "llama-3.3-70b-versatile"] },
      { id: "openrouter", label: "OpenRouter", default_model: "openai/gpt-4o-mini", suggested_models: ["openai/gpt-4o-mini", "anthropic/claude-3.5-haiku", "google/gemini-2.0-flash-001"] },
      { id: "openai", label: "OpenAI", default_model: "gpt-4o-mini", suggested_models: ["gpt-4o-mini", "gpt-4.1-mini", "gpt-4o"] },
    ];
    const providers = defs.map((d) => {
      const k = this.demoAiKeys[d.id] || "";
      return {
        ...d,
        has_key: k.length > 0,
        key_preview: k.length > 8 ? `${k.slice(0, 4)}••••${k.slice(-4)}` : k ? "••••••••" : null,
        from_env: false,
        model: this.demoAiModels[d.id] || d.default_model,
      };
    });
    const activeHasKey = Boolean(this.demoAiKeys[this.demoAiProvider]);
    return {
      enabled: this.demoAiEnabled,
      provider: this.demoAiProvider,
      active_ready: this.demoAiEnabled && activeHasKey,
      providers,
    };
  }

  updateAiSettings(body: import("./types").UpdateAiSettingsRequest): import("./types").AiSettings {
    if (body.provider) this.demoAiProvider = body.provider;
    if (typeof body.enabled === "boolean") this.demoAiEnabled = body.enabled;
    if (body.model?.trim()) this.demoAiModels[this.demoAiProvider] = body.model.trim();
    if (body.clear_key) {
      delete this.demoAiKeys[this.demoAiProvider];
    } else if (body.api_key?.trim()) {
      this.demoAiKeys[this.demoAiProvider] = body.api_key.trim();
    }
    return this.aiSettings();
  }

  testAiSettings(): import("./types").AiTestResponse {
    const hasKey = Boolean(this.demoAiKeys[this.demoAiProvider]);
    return {
      ok: hasKey,
      provider: this.demoAiProvider,
      model: this.demoAiModels[this.demoAiProvider] || "gpt-4o-mini",
      latency_ms: 42,
      message: hasKey ? "Demo mode: key saved locally (connect cortex-server for live calls)." : `No API key saved for ${this.demoAiProvider}.`,
    };
  }

  aiModels(): string[] {
    const p = this.aiSettings().providers.find((x) => x.id === this.demoAiProvider);
    return p?.suggested_models ?? [];
  }
}

export const sampleStore = new SampleStore();
