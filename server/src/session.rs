use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionConceptRef {
    pub id: i64,
    pub name: String,
    pub rarity_score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionEvent {
    pub id: u64,
    pub timestamp: String,
    pub kind: String, // "captured" | "blocked" | "skipped" | "started" | "stopped"
    pub app_name: String,
    pub window_title: String,
    pub source_url: Option<String>,
    pub concepts: Vec<SessionConceptRef>,
    pub links_created: usize,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub active: bool,
    pub watcher_managed: bool,
    pub watcher_pid: Option<u32>,
    pub watcher_available: bool,
    pub watcher_error: Option<String>,
    pub started_at: Option<String>,
    pub stopped_at: Option<String>,
    pub elapsed_seconds: u64,
    pub captures_count: usize,
    pub concepts_count: usize,
    pub links_count: usize,
    pub blocked_count: usize,
    pub last_app: Option<String>,
    pub last_window: Option<String>,
    pub session_concepts: Vec<SessionConceptRef>,
    pub events: Vec<SessionEvent>,
}

struct InnerSession {
    active: bool,
    started_at: Option<DateTime<Utc>>,
    stopped_at: Option<DateTime<Utc>>,
    captures_count: usize,
    links_count: usize,
    blocked_count: usize,
    last_app: Option<String>,
    last_window: Option<String>,
    session_concepts: Vec<SessionConceptRef>,
    events: VecDeque<SessionEvent>,
    next_event_id: u64,
    watcher_stop: Option<Arc<AtomicBool>>,
    watcher_thread: Option<JoinHandle<()>>,
    watcher_error: Option<String>,
}

pub struct CaptureSessionManager {
    inner: Mutex<InnerSession>,
    server_url: String,
}

impl CaptureSessionManager {
    pub fn new(server_url: String) -> Self {
        Self {
            inner: Mutex::new(InnerSession {
                active: false,
                started_at: None,
                stopped_at: None,
                captures_count: 0,
                links_count: 0,
                blocked_count: 0,
                last_app: None,
                last_window: None,
                session_concepts: Vec::new(),
                events: VecDeque::new(),
                next_event_id: 1,
                watcher_stop: None,
                watcher_thread: None,
                watcher_error: None,
            }),
            server_url,
        }
    }

    pub fn is_active(&self) -> bool {
        self.inner.lock().unwrap().active
    }

    fn push_event(inner: &mut InnerSession, mut event: SessionEvent) {
        event.id = inner.next_event_id;
        inner.next_event_id += 1;
        inner.events.push_front(event);
        while inner.events.len() > 60 {
            inner.events.pop_back();
        }
    }

    fn refresh_capture_thread(inner: &mut InnerSession) {
        let finished = inner
            .watcher_thread
            .as_ref()
            .is_some_and(|handle| handle.is_finished());
        if !finished {
            return;
        }
        if let Some(handle) = inner.watcher_thread.take() {
            let _ = handle.join();
        }
        inner.watcher_stop = None;
        if inner.active {
            inner.active = false;
            inner.stopped_at = Some(Utc::now());
            inner.watcher_error = Some("Background capture stopped unexpectedly.".to_string());
            let detail = inner.watcher_error.clone().unwrap_or_default();
            Self::push_event(
                inner,
                SessionEvent {
                    id: 0,
                    timestamp: Utc::now().to_rfc3339(),
                    kind: "stopped".to_string(),
                    app_name: "Cortex".to_string(),
                    window_title: "Capture stopped".to_string(),
                    source_url: None,
                    concepts: Vec::new(),
                    links_created: 0,
                    detail,
                },
            );
        }
    }

    pub fn start(&self) -> SessionSnapshot {
        let mut inner = self.inner.lock().unwrap();
        Self::refresh_capture_thread(&mut inner);

        if inner.active && inner.watcher_thread.is_some() {
            return self.build_snapshot(&inner);
        }

        if let Some(flag) = inner.watcher_stop.take() {
            flag.store(true, Ordering::Relaxed);
        }
        inner.watcher_thread.take();

        match start_capture_thread(&self.server_url) {
            Ok(running) => {
                let now = Utc::now();
                inner.active = true;
                inner.started_at = Some(now);
                inner.stopped_at = None;
                inner.captures_count = 0;
                inner.links_count = 0;
                inner.blocked_count = 0;
                inner.last_app = None;
                inner.last_window = None;
                inner.session_concepts.clear();
                inner.events.clear();
                inner.watcher_error = None;
                inner.watcher_stop = Some(running.stop);
                inner.watcher_thread = Some(running.thread);
                Self::push_event(
                    &mut inner,
                    SessionEvent {
                        id: 0,
                        timestamp: now.to_rfc3339(),
                        kind: "started".to_string(),
                        app_name: "Cortex".to_string(),
                        window_title: "Live capture session started".to_string(),
                        source_url: None,
                        concepts: Vec::new(),
                        links_created: 0,
                        detail: "Monitoring allowed macOS windows via Accessibility".to_string(),
                    },
                );
            }
            Err(message) => {
                inner.active = false;
                inner.watcher_error = Some(message.clone());
                Self::push_event(
                    &mut inner,
                    SessionEvent {
                        id: 0,
                        timestamp: Utc::now().to_rfc3339(),
                        kind: "stopped".to_string(),
                        app_name: "Cortex".to_string(),
                        window_title: "Accessibility permission needed".to_string(),
                        source_url: None,
                        concepts: Vec::new(),
                        links_created: 0,
                        detail: message,
                    },
                );
            }
        }

        self.build_snapshot(&inner)
    }

    pub fn stop(&self) -> SessionSnapshot {
        let mut inner = self.inner.lock().unwrap();
        let was_active = inner.active;
        inner.active = false;
        let now = Utc::now();
        if inner.started_at.is_some() && inner.stopped_at.is_none() {
            inner.stopped_at = Some(now);
        }

        if let Some(flag) = &inner.watcher_stop {
            flag.store(true, Ordering::Relaxed);
        }

        if was_active {
            let stop_detail = format!(
                "Captured {} concepts and {} links",
                inner.session_concepts.len(),
                inner.links_count
            );
            Self::push_event(
                &mut inner,
                SessionEvent {
                    id: 0,
                    timestamp: now.to_rfc3339(),
                    kind: "stopped".to_string(),
                    app_name: "Cortex".to_string(),
                    window_title: "Capture session stopped".to_string(),
                    source_url: None,
                    concepts: Vec::new(),
                    links_created: 0,
                    detail: stop_detail,
                },
            );
        }

        self.build_snapshot(&inner)
    }

    pub fn record_capture(
        &self,
        app_name: &str,
        window_title: &str,
        source_url: Option<String>,
        concepts: Vec<SessionConceptRef>,
        links_created: usize,
        total_tokens: usize,
    ) {
        let mut inner = self.inner.lock().unwrap();
        inner.last_app = Some(app_name.to_string());
        inner.last_window = Some(window_title.to_string());

        if concepts.is_empty() {
            Self::push_event(
                &mut inner,
                SessionEvent {
                    id: 0,
                    timestamp: Utc::now().to_rfc3339(),
                    kind: "skipped".to_string(),
                    app_name: app_name.to_string(),
                    window_title: window_title.to_string(),
                    source_url,
                    concepts: Vec::new(),
                    links_created: 0,
                    detail: format!("Scanned {} tokens — no rare technical terms", total_tokens),
                },
            );
            return;
        }

        inner.captures_count += 1;
        inner.links_count += links_created;
        for c in &concepts {
            if !inner.session_concepts.iter().any(|existing| existing.id == c.id) {
                inner.session_concepts.insert(0, c.clone());
            }
        }
        if inner.session_concepts.len() > 80 {
            inner.session_concepts.truncate(80);
        }

        let detail = if links_created > 0 {
            format!("Extracted {} concepts · +{} links", concepts.len(), links_created)
        } else {
            format!("Extracted {} concepts", concepts.len())
        };

        Self::push_event(
            &mut inner,
            SessionEvent {
                id: 0,
                timestamp: Utc::now().to_rfc3339(),
                kind: "captured".to_string(),
                app_name: app_name.to_string(),
                window_title: window_title.to_string(),
                source_url,
                concepts,
                links_created,
                detail,
            },
        );
    }

    pub fn record_blocked(&self, app_name: &str, window_title: &str, rule: &str) {
        let mut inner = self.inner.lock().unwrap();
        // Don't flood the feed with "capture paused" blocks
        if rule == "capture paused" {
            return;
        }
        inner.blocked_count += 1;
        Self::push_event(
            &mut inner,
            SessionEvent {
                id: 0,
                timestamp: Utc::now().to_rfc3339(),
                kind: "blocked".to_string(),
                app_name: app_name.to_string(),
                window_title: window_title.to_string(),
                source_url: None,
                concepts: Vec::new(),
                links_created: 0,
                detail: format!("Blocked by rule: {}", rule),
            },
        );
    }

    pub fn snapshot(&self) -> SessionSnapshot {
        let mut inner = self.inner.lock().unwrap();
        Self::refresh_capture_thread(&mut inner);
        self.build_snapshot(&inner)
    }

    fn build_snapshot(&self, inner: &InnerSession) -> SessionSnapshot {
        let elapsed_seconds = match inner.started_at {
            Some(start) => {
                let end = if inner.active {
                    Utc::now()
                } else {
                    inner.stopped_at.unwrap_or_else(Utc::now)
                };
                end.signed_duration_since(start).num_seconds().max(0) as u64
            }
            None => 0,
        };

        SessionSnapshot {
            active: inner.active,
            watcher_managed: inner.watcher_thread.is_some(),
            watcher_pid: inner
                .watcher_thread
                .as_ref()
                .map(|_| std::process::id()),
            watcher_available: cfg!(target_os = "macos"),
            watcher_error: inner.watcher_error.clone(),
            started_at: inner.started_at.map(|d| d.to_rfc3339()),
            stopped_at: inner.stopped_at.map(|d| d.to_rfc3339()),
            elapsed_seconds,
            captures_count: inner.captures_count,
            concepts_count: inner.session_concepts.len(),
            links_count: inner.links_count,
            blocked_count: inner.blocked_count,
            last_app: inner.last_app.clone(),
            last_window: inner.last_window.clone(),
            session_concepts: inner.session_concepts.clone(),
            events: inner.events.iter().cloned().collect(),
        }
    }
}

impl Drop for CaptureSessionManager {
    fn drop(&mut self) {
        if let Ok(mut inner) = self.inner.lock() {
            if let Some(flag) = &inner.watcher_stop {
                flag.store(true, Ordering::Relaxed);
            }
            inner.watcher_thread.take();
        }
    }
}

struct RunningWatch {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

fn start_capture_thread(server_url: &str) -> Result<RunningWatch, String> {
    #[cfg(target_os = "macos")]
    {
        if !crate::mac_ax::is_trusted() {
            crate::mac_ax::prompt_for_trust();
            return Err(
                "Accessibility permission is not granted to Cortex. Turn Cortex on in System Settings → Privacy & Security → Accessibility. If it is already listed, turn it off and on, quit Cortex, reopen it, then click Start capture."
                    .to_string(),
            );
        }
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let url = server_url.to_string();
        let thread = thread::Builder::new()
            .name("cortex-capture".into())
            .spawn(move || crate::mac_ax::run_loop(url, flag))
            .map_err(|err| format!("Could not start capture: {err}"))?;
        return Ok(RunningWatch { stop, thread });
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = server_url;
        Err("Live window capture is only available in the macOS app.".into())
    }
}

pub fn locate_watcher_script(explicit: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        if path.exists() {
            return Some(path);
        }
    }
    let candidates: Vec<PathBuf> = vec![
        PathBuf::from("mac-watcher/watch_mac.py"),
        PathBuf::from("../mac-watcher/watch_mac.py"),
    ];
    for c in candidates {
        if c.exists() {
            return Some(std::fs::canonicalize(&c).unwrap_or(c));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            for rel in [
                "watch_mac.py",
                "../Resources/watch_mac.py",
                "../../mac-watcher/watch_mac.py",
            ] {
                let p = Path::new(parent).join(rel);
                if p.exists() {
                    return Some(std::fs::canonicalize(&p).unwrap_or(p));
                }
            }
        }
    }
    None
}
