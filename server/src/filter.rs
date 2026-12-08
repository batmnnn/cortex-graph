use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Common English stopwords, OS/UI chrome words, consumer brands, and generic verbs.
const STOPWORDS: &[&str] = &[
    // Core English function words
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
    "myself", "need", "never", "new", "next", "no", "none", "nor", "not", "nothing", "now", "of",
    "off", "often", "oh", "ok", "on", "once", "one", "only", "onto", "or", "other", "others",
    "our", "ours", "out", "over", "own", "part", "per", "perhaps", "put", "quite", "rather",
    "really", "right", "said", "same", "say", "see", "seem", "seems", "seen", "several", "shall",
    "she", "should", "show", "since", "so", "some", "someone", "something", "still", "such",
    "take", "taken", "than", "that", "the", "their", "theirs", "them", "themselves", "then",
    "there", "these", "they", "thing", "things", "think", "this", "those", "though", "through",
    "thus", "time", "to", "today", "together", "too", "toward", "towards", "try", "two", "under",
    "until", "up", "upon", "us", "use", "used", "using", "usually", "very", "want", "was", "way",
    "we", "well", "were", "what", "when", "where", "whether", "which", "while", "who", "whom",
    "whose", "why", "will", "with", "within", "without", "work", "working", "would", "year",
    "years", "yes", "yet", "you", "your", "yours", "yourself",
    // Everyday UI, OS, browser, marketing, and web boilerplate
    "click", "page", "pages", "file", "files", "edit", "view", "help", "window", "windows",
    "open", "close", "save", "copy", "paste", "search", "menu", "settings", "preferences",
    "tab", "tabs", "home", "button", "link", "links", "read", "reads", "write", "text", "note",
    "notes", "code", "data", "system", "model", "models", "example", "examples", "section",
    "paper", "article", "chapter", "figure", "table", "results", "method", "methods", "approach",
    "problem", "problems", "solution", "solutions", "based", "simple", "different", "important",
    "large", "small", "high", "low", "fast", "slow", "better", "best", "second", "third", "http",
    "https", "www", "com", "org", "html", "json", "true", "false", "null", "localhost",
    "account", "accounts", "accessibility", "privacy", "security", "password", "passwords",
    "wallet", "apple", "siri", "intelligence", "control", "center", "desktop", "dock",
    "notification", "notifications", "general", "appearance", "display", "sound", "battery",
    "wifi", "bluetooth", "sharing", "user", "users", "group", "groups", "profile", "login",
    "logout", "signin", "signup", "email", "phone", "message", "messages", "channel", "channels",
    "thread", "threads", "reply", "inbox", "unread", "draft", "sent", "delete", "remove",
    "cancel", "confirm", "submit", "continue", "previous", "loading", "update", "updates",
    "upgrade", "download", "downloads", "upload", "install", "installed", "version", "terms",
    "policy", "cookie", "cookies", "subscribe", "follow", "share", "comment", "comments",
    "post", "posts", "feed", "explore", "trending", "bookmark", "bookmarks", "history",
    "extension", "extensions", "screen", "finder", "sidebar", "toolbar", "status", "error",
    "warning", "info", "debug", "default", "custom", "auto", "manual", "enabled", "disabled",
    "active", "inactive", "online", "offline", "public", "private", "local", "remote",
    "personal", "workspace", "project", "projects", "folder", "folders", "document", "documents",
    "untitled", "touch", "id", "app", "apps", "name", "title", "value", "type", "item", "items",
    "list", "mode", "state", "level", "size", "count", "total", "number", "numbers", "change",
    "changes", "start", "stop", "pause", "resume", "reset", "clear", "refresh", "reload",
    "filter", "sort", "select", "selected", "focus", "focused", "press", "enter", "escape",
    "return", "shift", "command", "option", "leader", "follower", "team", "meeting", "standup",
    "slides", "review", "design", "discussions", "question", "answer", "chat", "summary",
    "reading", "materials", "connected", "concepts", "sightings", "recent", "outgoing",
    "mentions", "linked", "vault", "graph", "cortex", "obsidian", "brave", "chrome", "safari",
    "cursor", "slack", "whatsapp", "zoom", "notion", "github", "google", "youtube", "twitter",
    "reddit", "arxiv", "wikipedia", "linkedin", "instagram", "facebook", "tiktok", "discord",
    "telegram", "spotify", "netflix", "gmail", "outlook", "figma", "linear", "jira", "vercel",
    "dropbox", "iphone", "ipad", "macbook", "icloud", "macos", "imessage", "facetime", "usage",
    "percent", "bytes", "megabytes", "gigabytes", "startup", "startups", "founder", "founders",
    "company", "companies", "hiring", "career", "careers", "job", "jobs", "kaggle", "openreview",
    "global", "efforts", "unsolved", "telegraph", "hackathon", "competition", "challenge",
    "tracks", "track", "prizes", "prize", "awards", "award", "featured", "prediction", "host",
    "mission", "missions", "commercial", "season", "registration", "leaderboard", "contact",
    "key", "keys", "date", "dates", "labs", "lab", "dedicated", "organization", "organizations",
    "sustainability", "decarbonization", "technology", "technologies", "energy", "fuel",
    "building", "buildings", "smart", "world", "people", "future", "impact", "growth", "trends",
    "overview", "premium", "corporation", "viewers", "similar", "affiliated", "builders",
    "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday",
    "january", "february", "march", "april", "june", "july", "august", "september",
    "october", "november", "december", "yesterday", "tomorrow", "morning", "evening",
    "minute", "minutes", "hour", "hours", "seconds", "day", "days", "week", "weeks", "month",
    "months",
    // Common verbs and modifiers that shouldn't glue onto real concepts
    "uses", "avoid", "avoids", "reduce", "reduces", "reducing", "improve", "improves",
    "improving", "check", "checks", "checking", "preserve", "preserves", "preserving",
    "tracks", "tracking", "split", "splits", "splitting", "divide", "divides",
    "dividing", "writes", "writing", "create", "creates", "creating", "keeps", "keeping",
    "store", "stores", "storing", "runs", "running", "call", "calls", "calling", "send",
    "sends", "sending", "shows", "showing", "build", "builds", "building", "helps", "helping",
    "allow", "allows", "allowing", "enable", "enables", "enabling", "provide", "provides",
    "providing", "require", "requires", "requiring", "contain", "contains", "containing",
    "include", "includes", "including", "support", "supports", "supporting", "mean", "means",
    "instead", "full", "faster", "multiple", "replicate", "replicates", "replicating",
    "commit", "commits", "committing", "verify", "verifies", "verifying", "compute", "computes",
    "computing", "process", "processes", "processing", "handle", "handles", "handling",
    "manage", "manages", "managing", "updating", "fetch", "fetches", "render", "renders",
    "connect", "connects", "appear", "appears", "appeared", "capture", "captures", "captured",
    "capturing", "watch", "watches", "watching", "monitor", "monitors", "monitoring",
    "describe", "describes", "explain", "explains", "compare", "compares", "ensure", "ensures",
    "prevent", "prevents", "detect", "detects", "perform", "performs", "achieve", "achieves",
    "obtain", "obtains", "apply", "applies", "define", "defines", "represent", "represents",
    "generate", "generates", "produce", "produces", "returns", "pass", "passes", "passed",
    "receive", "receives", "accept", "accepts", "wait", "waits", "block", "blocks", "blocked",
    "drop", "drops", "dropped", "match", "matches", "matched", "found", "missing", "available",
    "possible", "necessary", "common", "standard", "current", "existing", "original", "entire",
    "single", "various", "certain", "specific", "particular", "similar", "separate", "actual",
    "final", "initial", "direct", "directly", "automatically", "manually", "quickly", "easily",
    "simply", "completely", "actually", "probably", "especially", "typically", "generally",
    "normally", "properly", "cleanly", "correctly", "moving", "finishing", "quick", "modified",
    "tiling", "score", "term", "training", "quadratic", "verifiable", "rarely", "already",
];

/// Verified technical acronyms allowed as standalone uppercase concepts (no ALL-CAPS headings!).
const KNOWN_TECH_ACRONYMS: &[&str] = &[
    "CRDT", "SRAM", "HBM", "DRAM", "CUDA", "SIMD", "LLVM", "WASM", "GRPC", "MQTT", "ACID",
    "MVCC", "WAL", "RAFT", "BPE", "RLHF", "DPO", "GRPO", "LORA", "QLORA", "MOE", "GQA", "MQA",
    "ROPE", "FP8", "FP16", "BF16", "INT4", "INT8", "AVX2", "AVX512", "NVME", "RDMA", "EBPF",
    "LSM", "RAG", "LLM", "NLP", "CNN", "RNN", "GAN", "VAE", "SGD", "SVD", "FFT", "DFT", "BFS",
    "DFS", "DAG", "BST", "LRU", "LFU", "FIFO", "LIFO", "TCP", "UDP", "DNS", "TLS", "SSL", "SSH",
    "JWT", "HTTP3", "NUMA", "POSIX", "PCIE", "ZKP", "SNARK", "STARK", "BM25", "HNSW", "FAISS",
    "TPU", "FPGA", "ASIC", "ONNX", "VLLM", "MLX", "SSA", "AST", "JIT", "OTEL", "QPU", "QAOA",
    "VQE", "QEC", "MPC", "FHE", "TEE", "SGX", "BFT", "PBFT", "DHT", "BGP", "QUIC", "SCTP",
    "RPC", "IPC", "DMA", "MMU", "TLB", "ECC", "AES", "RSA", "HMAC", "ECDSA", "ED25519",
    "SCRYPT", "ARGON2", "SQL", "CUDA", "ROCM", "TRITON", "MHA", "MLA", "SSM", "MCTS",
];

/// Two-letter uppercase prefixes that are genuine technical signals when paired in a phrase
/// (e.g., "KV Cache", "KL Divergence", "L1 Cache", "L2 Norm").
const PHRASE_TECH_PREFIXES: &[&str] = &[
    "KV", "KL", "L1", "L2", "L3", "IO", "OS", "DB", "GC", "QP", "LP", "EM", "Z3", "OT", "RL",
];

/// Common non-technical hyphenated compounds to exclude from technical hyphen detection.
const NON_TECH_HYPHENS: &[&str] = &[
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
];

/// Known high-signal technical hyphenated compounds whose parts alone may be common words.
const TECH_HYPHEN_COMPOUNDS: &[&str] = &[
    "write-ahead", "lock-free", "wait-free", "zero-copy", "copy-on-write", "log-structured",
    "cache-oblivious", "memory-mapped", "self-attention", "cross-attention", "multi-head",
    "warp-level", "kv-cache", "fine-tuning", "ring-allreduce", "read-repair", "bit-packing",
    "half-precision", "mixed-precision", "low-rank", "cross-entropy", "state-space",
    "zero-knowledge", "byzantine-fault", "event-sourcing", "thread-safe", "numa-aware",
    "prompt-injection", "chain-of-thought", "zero-shot", "few-shot", "in-context",
];

/// High-value CS, ML, systems, quantum, math, and engineering domain vocabulary.
const DOMAIN_WORDS: &[&str] = &[
    // ML / AI / Deep Learning / AI Safety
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
    // Systems / Distributed / Databases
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
    // Cryptography / Security / Math / Algorithms
    "cryptography", "cipher", "elliptic", "homomorphic", "zkp", "snark", "stark",
    "eigenvalue", "eigenvalues", "eigenvector", "manifold", "convex", "convexity", "jacobian",
    "hessian", "fourier", "laplacian", "spectral", "topology", "heuristic", "heuristics",
    "amortized", "asymptotic", "isomorphism", "homomorphism", "polymorphism", "automata",
    "polynomial", "sublinear", "bilinear", "dijkstra", "topological", "acyclic",
    "combinatorics", "probabilistic", "deterministic", "monte", "carlo", "simplex", "duality",
    "lagrangian", "differential", "integral", "sparse", "dense", "compression", "codec",
    "encoding", "serialization", "deserialization", "memoization", "pytorch", "tensorflow",
    "mapreduce", "tensorrt", "treesitter", "vllm",
];

/// Modifiers that can legitimately form the first half of a technical bigram when paired with a
/// domain word (e.g., "Network Partitions", "Distributed Consensus", "Draft Tokens").
const COMPOUND_MODIFIERS: &[&str] = &[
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
];

/// Strictly scientific/technical suffixes (no broad everyday -ology/-ability/-ization!).
const DOMAIN_SUFFIXES: &[&str] = &[
    "izability", "morphism", "chastic", "nomial", "cyclic", "hedral", "bolic", "tropic",
];

/// Roots inside CamelCase tokens that confirm technical meaning (e.g. PagedAttention, GraphQL).
const CAMEL_TECH_ROOTS: &[&str] = &[
    "attention", "cache", "graph", "sql", "torch", "tensor", "gpu", "cpu", "norm", "grad",
    "vec", "tree", "hash", "lock", "sync", "alloc", "mem", "page", "log", "raft", "paxos",
    "codec", "parse", "lex", "jit", "wasm", "cuda", "triton", "kernel", "socket", "rpc",
    "proto", "byte", "bit", "quant", "embed", "token", "infer", "decode", "sample", "reduce",
    "map", "spark", "flink", "kafka", "redis", "mongo", "sqlite", "postgres", "entries",
    "prompt", "guard", "llm", "net", "former", "bert", "gpt", "llama", "mlx", "onnx",
];

const FILE_EXTENSIONS: &[&str] = &[
    ".rs", ".ts", ".tsx", ".js", ".jsx", ".py", ".md", ".json", ".toml", ".yaml", ".yml",
    ".html", ".css", ".scss", ".sqlite", ".db", ".sql", ".sh", ".zsh", ".txt", ".log",
    ".png", ".jpg", ".jpeg", ".gif", ".svg", ".pdf", ".dmg", ".app", ".exe", ".zip", ".tar",
    ".gz", ".lock", ".env", ".com", ".org", ".net", ".io", ".ai", ".dev", ".bot", ".gov", ".edu",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedTerm {
    pub name: String,
    pub slug: String,
    pub rarity_score: f64,
    pub occurrences: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterReport {
    pub total_tokens: usize,
    pub stopwords_removed: usize,
    pub terms: Vec<ExtractedTerm>,
}

pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

fn is_random_id(raw: &str, lower: &str) -> bool {
    let has_digit = raw.chars().any(|c| c.is_ascii_digit());
    let has_upper = raw.chars().any(|c| c.is_ascii_uppercase());
    let has_lower = raw.chars().any(|c| c.is_ascii_lowercase());

    // Mixed upper + lower + digit without a hyphen (e.g. eHBWQQ2G, gQZp9QDt) -> random ID/slug
    if has_digit && has_upper && has_lower && !raw.contains('-') {
        return true;
    }

    // Count case transitions (e.g. eHBWQQ2G, aBcDeF)
    let mut transitions = 0usize;
    let mut prev_upper: Option<bool> = None;
    for ch in raw.chars().filter(|c| c.is_ascii_alphabetic()) {
        let up = ch.is_ascii_uppercase();
        if let Some(p) = prev_upper {
            if p != up {
                transitions += 1;
            }
        }
        prev_upper = Some(up);
    }
    if transitions >= 4 {
        return true;
    }

    // Long mixed-case string with almost no vowels (e.g. gQZpQDt) unless known acronym
    if has_upper && has_lower && lower.len() >= 6 && !raw.contains('-') {
        let vowels = lower
            .chars()
            .filter(|c| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y'))
            .count();
        if vowels == 0 {
            return true;
        }
    }

    false
}

fn is_junk_token(raw: &str, lower: &str) -> bool {
    if lower.is_empty() {
        return true;
    }
    if lower.starts_with("http") || lower.starts_with("www.") || lower.contains("://") {
        return true;
    }
    if FILE_EXTENSIONS.iter().any(|ext| lower.ends_with(ext)) {
        return true;
    }
    let alpha_count = raw.chars().filter(|c| c.is_ascii_alphabetic()).count();
    let digit_count = raw.chars().filter(|c| c.is_ascii_digit()).count();
    if alpha_count < 2 || digit_count > alpha_count {
        return true;
    }
    // Hex hashes / git SHAs / UUID segments
    if raw.len() >= 7
        && digit_count >= 2
        && raw.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
    {
        return true;
    }
    if is_random_id(raw, lower) {
        return true;
    }
    if raw.contains('.') || raw.contains('_') {
        return true;
    }
    false
}

fn is_stopword(word: &str, stops: &HashSet<&str>) -> bool {
    stops.contains(word) || word.len() < 3 || word.chars().all(|c| c.is_ascii_digit())
}

fn is_phrase_tech_prefix(raw: &str) -> bool {
    PHRASE_TECH_PREFIXES.contains(&raw)
}

fn is_camel_case(raw: &str) -> bool {
    raw.chars().skip(1).any(|c| c.is_ascii_uppercase())
        && raw.chars().any(|c| c.is_ascii_lowercase())
}

fn has_camel_tech_root(lower: &str) -> bool {
    CAMEL_TECH_ROOTS.iter().any(|root| lower.contains(root))
}

fn is_known_acronym(raw: &str) -> bool {
    raw.len() >= 3
        && raw.len() <= 7
        && raw.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && KNOWN_TECH_ACRONYMS.contains(&raw)
}

fn is_technical_hyphen(raw: &str, domain_set: &HashSet<&str>) -> bool {
    let lower = raw.to_lowercase();
    raw.contains('-')
        && raw.len() >= 6
        && !raw.starts_with('-')
        && !raw.ends_with('-')
        && !NON_TECH_HYPHENS.contains(&lower.as_str())
        && raw.split('-').all(|p| !p.is_empty())
        && (TECH_HYPHEN_COMPOUNDS.contains(&lower.as_str())
            || lower.split('-').any(|p| domain_set.contains(p)))
}

fn is_technical_token(raw: &str, domain_set: &HashSet<&str>, segment_is_all_caps: bool) -> bool {
    let lower = raw.to_lowercase();
    let camel = is_camel_case(raw) && (domain_set.contains(lower.as_str()) || has_camel_tech_root(&lower));
    let acronym = if segment_is_all_caps {
        KNOWN_TECH_ACRONYMS.contains(&raw)
    } else {
        is_known_acronym(raw)
    };
    let tech_hyphen = is_technical_hyphen(raw, domain_set);
    camel || acronym || tech_hyphen
}

fn is_domain_word(lower: &str, domain_set: &HashSet<&str>) -> bool {
    if domain_set.contains(lower) {
        return true;
    }
    if lower.len() >= 9 && DOMAIN_SUFFIXES.iter().any(|suf| lower.ends_with(suf)) {
        return true;
    }
    if lower.contains('-') && !NON_TECH_HYPHENS.contains(&lower) {
        return TECH_HYPHEN_COMPOUNDS.contains(&lower)
            || lower.split('-').any(|part| domain_set.contains(part));
    }
    false
}

fn clean_token(raw: &str) -> String {
    raw.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '.' && c != '_')
        .trim_end_matches('.')
        .to_string()
}

fn title_case(phrase: &str, domain_set: &HashSet<&str>) -> String {
    phrase
        .split_whitespace()
        .map(|w| {
            if is_phrase_tech_prefix(w)
                || is_known_acronym(w)
                || (is_camel_case(w) && (domain_set.contains(w.to_lowercase().as_str()) || has_camel_tech_root(&w.to_lowercase())))
            {
                return w.to_string();
            }
            w.split('-')
                .map(|part| {
                    if is_phrase_tech_prefix(part) || is_known_acronym(part) {
                        return part.to_string();
                    }
                    let mut chars = part.chars();
                    match chars.next() {
                        None => String::new(),
                        Some(first) => {
                            first.to_uppercase().collect::<String>()
                                + &chars.as_str().to_lowercase()
                        }
                    }
                })
                .collect::<Vec<_>>()
                .join("-")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone)]
struct StreamToken {
    lower: String,
    raw: String,
    tech: bool,
    domain: bool,
    modifier: bool,
    prefix_only: bool,
}

/// Extracts high-value, low-frequency technical terms and 2-word domain phrases from window text.
pub fn extract_rare_terms(text: &str, max_terms: usize) -> FilterReport {
    let stops: HashSet<&str> = STOPWORDS.iter().copied().collect();
    let domain_set: HashSet<&str> = DOMAIN_WORDS.iter().copied().collect();
    let modifier_set: HashSet<&str> = COMPOUND_MODIFIERS.iter().copied().collect();

    let mut total_tokens = 0usize;
    let mut stopwords_removed = 0usize;

    // key -> (display, occurrences, has_tech_morphology, domain_word_count)
    let mut counts: HashMap<String, (String, usize, bool, usize)> = HashMap::new();
    let mut filtered_stream: Vec<Option<StreamToken>> = Vec::new();

    for segment in text.split(|c: char| {
        matches!(
            c,
            '\n' | '\r'
                | ','
                | ';'
                | ':'
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | '"'
                | '/'
                | '\\'
                | '|'
                | '!'
                | '?'
                | '&'
                | '—'
                | '–'
                | '•'
                | '·'
                | '→'
        )
    }) {
        if !filtered_stream.is_empty() && filtered_stream.last().unwrap().is_some() {
            filtered_stream.push(None);
        }

        let seg_alpha: Vec<char> = segment.chars().filter(|c| c.is_ascii_alphabetic()).collect();
        let seg_words = segment.split_whitespace().count();
        let segment_is_all_caps =
            seg_words >= 2 && seg_alpha.len() >= 4 && seg_alpha.iter().all(|c| c.is_ascii_uppercase());

        for piece in segment.split_whitespace() {
            let ends_sentence = piece.ends_with('.');
            let cleaned = clean_token(piece);
            if cleaned.is_empty() {
                if ends_sentence {
                    filtered_stream.push(None);
                }
                continue;
            }
            total_tokens += 1;

            let lower = cleaned.to_lowercase();
            let prefix_tech = is_phrase_tech_prefix(&cleaned);

            if !prefix_tech && is_junk_token(&cleaned, &lower) {
                stopwords_removed += 1;
                filtered_stream.push(None);
                continue;
            }
            if !prefix_tech && stops.contains(lower.as_str()) {
                stopwords_removed += 1;
                filtered_stream.push(None);
                continue;
            }

            let tech = is_technical_token(&cleaned, &domain_set, segment_is_all_caps);
            let domain = is_domain_word(&lower, &domain_set);
            let modifier = modifier_set.contains(lower.as_str());

            if !tech && !prefix_tech && !domain && !modifier && is_stopword(&lower, &stops) {
                stopwords_removed += 1;
                filtered_stream.push(None);
                continue;
            }

            filtered_stream.push(Some(StreamToken {
                lower: lower.clone(),
                raw: cleaned.clone(),
                tech,
                domain,
                modifier,
                prefix_only: prefix_tech && !tech,
            }));

            // Unigram candidates must have verified technical morphology or long domain specificity
            if !prefix_tech && (tech || (domain && lower.len() >= 9)) {
                let entry = counts.entry(lower).or_insert_with(|| {
                    (title_case(&cleaned, &domain_set), 0, tech, if domain { 1 } else { 0 })
                });
                entry.1 += 1;
                entry.2 = entry.2 || tech;
                if domain {
                    entry.3 = entry.3.max(1);
                }
            }

            if ends_sentence {
                filtered_stream.push(None);
            }
        }
    }

    // Build 2-word domain phrases within the same clause.
    // Both halves must carry technical/domain/modifier signal so marketing/UI adjectives never glue onto a domain word.
    for pair in filtered_stream.windows(2) {
        let (Some(a), Some(b)) = (&pair[0], &pair[1]) else {
            continue;
        };
        if a.lower == b.lower || b.prefix_only {
            continue;
        }
        let a_valid = a.domain || a.tech || a.modifier || a.prefix_only;
        let b_valid = b.domain || b.tech;
        if !a_valid || !b_valid {
            continue;
        }
        let has_tech = a.tech || b.tech || a.prefix_only;
        let domain_hits = usize::from(a.domain) + usize::from(b.domain)
            + usize::from(!a.domain && a.modifier);
        if !has_tech && domain_hits < 2 {
            continue;
        }

        let key = format!("{} {}", a.lower, b.lower);
        let display = title_case(&format!("{} {}", a.raw, b.raw), &domain_set);
        let entry = counts
            .entry(key)
            .or_insert_with(|| (display, 0, has_tech, domain_hits.min(2)));
        entry.1 += 1;
        entry.2 = entry.2 || has_tech;
        entry.3 = entry.3.max(domain_hits.min(2));
    }

    // Score each candidate transparently in [0.0, 1.0]
    let mut scored: Vec<ExtractedTerm> = counts
        .into_iter()
        .filter_map(|(key, (display, occ, tech, domain_hits))| {
            if !tech && domain_hits == 0 {
                return None;
            }
            let is_bigram = key.contains(' ');
            let len_score = ((key.len() as f64 - 5.0) / 18.0).clamp(0.0, 0.20);
            let phrase_bonus = if is_bigram { 0.14 } else { 0.0 };
            let tech_bonus = if tech { 0.26 } else { 0.0 };
            let domain_bonus = match domain_hits {
                0 => 0.0,
                1 => 0.20,
                _ => 0.28,
            };
            let freq_bonus = ((occ as f64).ln_1p() * 0.10).clamp(0.0, 0.14);
            let base = 0.22;
            let rarity =
                (base + len_score + phrase_bonus + tech_bonus + domain_bonus + freq_bonus)
                    .min(0.99);

            if rarity < 0.62 {
                return None;
            }
            let slug = slugify(&display);
            if slug.is_empty() {
                return None;
            }
            Some(ExtractedTerm {
                name: display,
                slug,
                rarity_score: (rarity * 100.0).round() / 100.0,
                occurrences: occ,
            })
        })
        .collect();

    scored.sort_by(|a, b| {
        b.rarity_score
            .partial_cmp(&a.rarity_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.occurrences.cmp(&a.occurrences))
            .then_with(|| a.name.cmp(&b.name))
    });

    // Drop single words already contained in a higher-ranked phrase, and drop simple plural duplicates
    let mut deduped: Vec<ExtractedTerm> = Vec::new();
    for term in scored {
        let lower = term.name.to_lowercase();
        let stem = lower.strip_suffix('s').unwrap_or(&lower);
        let redundant = deduped.iter().any(|kept| {
            let klow = kept.name.to_lowercase();
            let kstem = klow.strip_suffix('s').unwrap_or(&klow);
            stem == kstem || (!lower.contains(' ') && klow.contains(&lower))
        });
        if !redundant {
            deduped.push(term);
        }
        if deduped.len() >= max_terms {
            break;
        }
    }

    FilterReport {
        total_tokens,
        stopwords_removed,
        terms: deduped,
    }
}

/// Extracts a clean context excerpt around the first mention of `concept_name` in `text`,
/// skipping top-of-page navigation/header clutter whenever possible.
pub fn extract_context_snippet(text: &str, concept_name: &str) -> String {
    let needle = concept_name.to_lowercase();
    let mut best_line: Option<&str> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.len() < 12 {
            continue;
        }
        if trimmed.to_lowercase().contains(&needle) {
            if best_line.map(|b| trimmed.len() > b.len()).unwrap_or(true) {
                best_line = Some(trimmed);
            }
        }
    }

    let source = best_line.unwrap_or_else(|| text.trim());
    let collapsed: String = source.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= 240 {
        return collapsed;
    }

    let low = collapsed.to_lowercase();
    if let Some(byte_idx) = low.find(&needle) {
        let char_idx = low[..byte_idx].chars().count();
        let start = char_idx.saturating_sub(70);
        let excerpt: String = collapsed.chars().skip(start).take(230).collect();
        let prefix = if start > 0 { "…" } else { "" };
        format!("{}{}…", prefix, excerpt.trim())
    } else {
        let excerpt: String = collapsed.chars().take(235).collect();
        format!("{}…", excerpt.trim())
    }
}

/// Returns meaningful domain root words inside a concept name so related concepts link across captures.
pub fn shared_domain_keys(concept_name: &str) -> Vec<String> {
    let domain_set: HashSet<&str> = DOMAIN_WORDS.iter().copied().collect();
    let lower = concept_name.to_lowercase();
    let mut keys = Vec::new();
    for part in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        if part.len() >= 5 && domain_set.contains(part) {
            keys.push(part.to_string());
        }
    }
    // Also detect domain roots inside CamelCase concepts (e.g. PagedAttention -> attention)
    if keys.is_empty() {
        for root in ["attention", "cache", "memory", "quantum", "circuit", "optimization", "consensus", "sampling", "decoding"] {
            if lower.contains(root) {
                keys.push(root.to_string());
            }
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_stopwords_and_keeps_rare_technical_terms() {
        let sample = "This is a quick note. I am reading about PagedAttention and Speculative Decoding. \
                      The KV-cache uses Modified Rejection Sampling to verify draft tokens.";
        let report = extract_rare_terms(sample, 8);
        assert!(report.stopwords_removed >= 8);
        let names: Vec<String> = report.terms.iter().map(|t| t.name.to_lowercase()).collect();
        assert!(names.iter().any(|n| n.contains("pagedattention")), "got: {:?}", names);
        assert!(names.iter().any(|n| n.contains("speculative decoding")), "got: {:?}", names);
        assert!(names.iter().any(|n| n.contains("rejection sampling")), "got: {:?}", names);
        assert!(!names.iter().any(|n| n == "is" || n == "am" || n == "the"));
    }

    #[test]
    fn rejects_os_settings_chat_brands_allcaps_and_random_ids() {
        let settings_text = "Privacy & Security\nShubham Yadav, Apple Account\nAccessibility\n\
                             Apple Intelligence & Siri\nControl Center\nDesktop & Dock\n\
                             Notifications\nPrivacy & Security\nTouch ID & Password\nAccounts & Wallet";
        assert!(extract_rare_terms(settings_text, 6).terms.is_empty());

        let noisy_web = "KEY DATES\nVYUVIK LABS\nGirlScript ThinkRoot SilverX BatteryFlow OpenReview\n\
                         Global Sustainability Efforts and Global Decarbonization for ML-driven smart buildings\n\
                         Tracks | Telegraph Hackathon Season II — Telegraph Protocol\n\
                         eHBWQQ2G gQZp9QDt Organization Dedicated Technology Fusion Energy Fusion Fuel";
        let report = extract_rare_terms(noisy_web, 6);
        assert!(
            report.terms.is_empty(),
            "expected zero terms from noisy web/brands/all-caps/IDs, got: {:?}",
            report.terms
        );
    }

    #[test]
    fn rejects_ips_urls_and_filenames() {
        let noise = "Open http://127.0.0.1:14780/api/graph or edit raft_log.rs and cortex.sqlite (commit d3ec9c0).";
        let report = extract_rare_terms(noise, 6);
        assert!(report.terms.is_empty(), "got: {:?}", report.terms);
    }

    #[test]
    fn extracts_clean_concepts_from_real_technical_pages() {
        let quantum = "Google Quantum AI - Verifiable Quantum Circuit Compilation\n\
                       Quantum circuits can accelerate combinatorial optimization and classical optimization \
                       by targeting bottleneck subroutines with better circuit compilation.";
        let q_report = extract_rare_terms(quantum, 6);
        let q_names: Vec<String> = q_report.terms.iter().map(|t| t.name.to_lowercase()).collect();
        assert!(q_names.iter().any(|n| n.contains("combinatorial optimization")), "got: {:?}", q_names);
        assert!(q_names.iter().any(|n| n.contains("circuit compilation") || n.contains("quantum circuit")), "got: {:?}", q_names);

        let prompt_sec = "Prompt-injection monitors for LLM agents detect indirect prompt injection attacks.";
        let p_report = extract_rare_terms(prompt_sec, 6);
        let p_names: Vec<String> = p_report.terms.iter().map(|t| t.name.to_lowercase()).collect();
        assert!(p_names.iter().any(|n| n.contains("prompt-injection") || n.contains("prompt injection")), "got: {:?}", p_names);

        let flash = "FlashAttention reduces memory reads by tiling the attention matrix in SRAM \
                     instead of writing the full quadratic score matrix to HBM. This avoids memory \
                     bandwidth bottlenecks during Transformer training and improves arithmetic intensity \
                     across warp-level matrix multiplication.";
        let flash_report = extract_rare_terms(flash, 6);
        let flash_names: Vec<String> = flash_report.terms.iter().map(|t| t.name.to_lowercase()).collect();
        assert!(flash_names.iter().any(|n| n.contains("flashattention")), "got: {:?}", flash_names);
        assert!(flash_names.iter().any(|n| n.contains("attention matrix")), "got: {:?}", flash_names);
        assert!(flash_names.iter().any(|n| n.contains("arithmetic intensity")), "got: {:?}", flash_names);

        let raft = "In Raft Consensus, the leader replicates AppendEntries logs to a quorum before committing. \
                    Each follower checks term numbers and uses a write-ahead log so crash recovery preserves \
                    linearizability across network partitions.";
        let raft_report = extract_rare_terms(raft, 6);
        let raft_names: Vec<String> = raft_report.terms.iter().map(|t| t.name.to_lowercase()).collect();
        assert!(raft_names.iter().any(|n| n.contains("raft consensus")), "got: {:?}", raft_names);
        assert!(raft_names.iter().any(|n| n.contains("appendentries")), "got: {:?}", raft_names);
        assert!(raft_names.iter().any(|n| n.contains("write-ahead")), "got: {:?}", raft_names);
        assert!(!raft_names.iter().any(|n| n.contains("leader") || n.contains("replicates")), "got: {:?}", raft_names);
    }
}
