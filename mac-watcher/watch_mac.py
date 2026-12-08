#!/usr/bin/env python3
"""
Optional manual macOS watcher. The Cortex app does not launch this script.

Live capture runs inside the Cortex process so the Accessibility permission
granted to Cortex.app applies. Run this file yourself only when debugging.

Local macOS background watcher for Cortex (Python 3 standard library only).

Uses native macOS Accessibility (AXUIElement via ctypes) to read:
  1. The focused application name and window title
  2. Visible content text (skipping toolbars, menus, tabs, and OS chrome)
  3. Any selected text in the focused UI element

Before reading visible text, it checks Cortex's privacy blocklist and skips
OS system chrome and Cortex's own window. Captured text is joined by newlines
so adjacent UI labels never glue together, then POSTed to /api/capture.
"""

import argparse
import ctypes
import hashlib
import json
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request

SERVER_URL = os.environ.get("CORTEX_SERVER_URL", "http://127.0.0.1:14780").rstrip("/")
POLL_SECONDS = float(os.environ.get("CORTEX_POLL_SECONDS", "4"))

SKIP_APPS = {
    "finder",
    "system settings",
    "system preferences",
    "spotlight",
    "control center",
    "notificationcenter",
    "loginwindow",
    "dock",
    "screensaverengine",
    "activity monitor",
    "passwords",
    "keychain access",
}

SKIP_URL_PREFIXES = (
    "http://127.0.0.1:14780",
    "http://localhost:14780",
    "chrome://",
    "brave://",
    "edge://",
    "arc://",
    "about:",
    "safari-resource://",
    "chrome-extension://",
)

SKIP_ROLES = {
    "AXToolbar",
    "AXTabGroup",
    "AXMenuBar",
    "AXMenu",
    "AXMenuItem",
    "AXScrollBar",
    "AXSplitter",
    "AXPopUpButton",
    "AXButton",
    "AXCheckBox",
    "AXRadioButton",
    "AXStatusBar",
}

TEXT_ROLES = {"AXHeading", "AXStaticText", "AXTextArea"}


class MacAX:
    """Minimal safe ctypes wrapper over CoreFoundation + ApplicationServices AXUIElement."""

    def __init__(self):
        self.cf = ctypes.cdll.LoadLibrary(
            "/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation"
        )
        self.ax = ctypes.cdll.LoadLibrary(
            "/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices"
        )
        self.kCFStringEncodingUTF8 = 0x08000100

        cf = self.cf
        cf.CFStringCreateWithCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint32]
        cf.CFStringCreateWithCString.restype = ctypes.c_void_p
        cf.CFStringGetCString.argtypes = [
            ctypes.c_void_p,
            ctypes.c_char_p,
            ctypes.c_long,
            ctypes.c_uint32,
        ]
        cf.CFStringGetCString.restype = ctypes.c_bool
        cf.CFStringGetLength.argtypes = [ctypes.c_void_p]
        cf.CFStringGetLength.restype = ctypes.c_long
        cf.CFGetTypeID.argtypes = [ctypes.c_void_p]
        cf.CFGetTypeID.restype = ctypes.c_ulong
        cf.CFStringGetTypeID.restype = ctypes.c_ulong
        cf.CFArrayGetTypeID.restype = ctypes.c_ulong
        cf.CFURLGetTypeID.restype = ctypes.c_ulong
        cf.CFURLGetString.argtypes = [ctypes.c_void_p]
        cf.CFURLGetString.restype = ctypes.c_void_p
        cf.CFArrayGetCount.argtypes = [ctypes.c_void_p]
        cf.CFArrayGetCount.restype = ctypes.c_long
        cf.CFArrayGetValueAtIndex.argtypes = [ctypes.c_void_p, ctypes.c_long]
        cf.CFArrayGetValueAtIndex.restype = ctypes.c_void_p
        cf.CFRetain.argtypes = [ctypes.c_void_p]
        cf.CFRetain.restype = ctypes.c_void_p
        cf.CFRelease.argtypes = [ctypes.c_void_p]
        cf.CFRelease.restype = None

        ax = self.ax
        ax.AXIsProcessTrusted.restype = ctypes.c_bool
        ax.AXUIElementCreateApplication.argtypes = [ctypes.c_int32]
        ax.AXUIElementCreateApplication.restype = ctypes.c_void_p
        ax.AXUIElementCopyAttributeValue.argtypes = [
            ctypes.c_void_p,
            ctypes.c_void_p,
            ctypes.POINTER(ctypes.c_void_p),
        ]
        ax.AXUIElementCopyAttributeValue.restype = ctypes.c_int32

        self.attrs = {
            name: self._cfstr(name)
            for name in (
                "AXFocusedWindow",
                "AXFocusedUIElement",
                "AXTitle",
                "AXRole",
                "AXValue",
                "AXSelectedText",
                "AXChildren",
                "AXURL",
            )
        }

    def _cfstr(self, s: str):
        return self.cf.CFStringCreateWithCString(
            None, s.encode("utf-8"), self.kCFStringEncodingUTF8
        )

    def is_trusted(self) -> bool:
        return bool(self.ax.AXIsProcessTrusted())

    def _to_py_str(self, ref, max_len: int = 16000):
        if not ref:
            return None
        tid = self.cf.CFGetTypeID(ref)
        if tid == self.cf.CFURLGetTypeID():
            ref = self.cf.CFURLGetString(ref)
            if not ref:
                return None
            tid = self.cf.CFGetTypeID(ref)
        if tid != self.cf.CFStringGetTypeID():
            return None
        length = self.cf.CFStringGetLength(ref)
        if length <= 0 or length > max_len:
            return None
        buf = ctypes.create_string_buffer(length * 4 + 1)
        if self.cf.CFStringGetCString(ref, buf, len(buf), self.kCFStringEncodingUTF8):
            return buf.value.decode("utf-8", errors="ignore")
        return None

    def get_attr(self, elem, key: str):
        out = ctypes.c_void_p()
        err = self.ax.AXUIElementCopyAttributeValue(elem, self.attrs[key], ctypes.byref(out))
        if err != 0 or not out.value:
            return None
        return out.value

    def get_str(self, elem, key: str):
        ref = self.get_attr(elem, key)
        if not ref:
            return None
        try:
            return self._to_py_str(ref)
        finally:
            self.cf.CFRelease(ref)

    def read_window_content(
        self, pid: int, max_nodes: int = 450, budget_sec: float = 0.35
    ):
        """Returns (window_title, url, blocks) for the app's focused window."""
        t0 = time.monotonic()
        app = self.ax.AXUIElementCreateApplication(pid)
        if not app:
            return "", "", []

        win = None
        focused_el = None
        blocks = []
        seen = set()
        url = ""
        title = ""

        def add_block(raw_text: str, min_len: int = 16):
            if not raw_text:
                return
            for line in raw_text.splitlines():
                cleaned = " ".join(line.split()).strip()
                if len(cleaned) >= min_len and cleaned not in seen:
                    seen.add(cleaned)
                    blocks.append(cleaned)

        try:
            win = self.get_attr(app, "AXFocusedWindow")
            if not win:
                return "", "", []
            title = (self.get_str(win, "AXTitle") or "").strip()

            # 1. Prioritize any highlighted/selected text or focused editor content
            focused_el = self.get_attr(app, "AXFocusedUIElement")
            if focused_el:
                sel = self.get_str(focused_el, "AXSelectedText")
                if sel:
                    add_block(sel, min_len=4)
                role = self.get_str(focused_el, "AXRole") or ""
                if role in ("AXTextArea", "AXWebArea"):
                    val = self.get_str(focused_el, "AXValue")
                    if val:
                        add_block(val[:2500], min_len=16)

            # 2. Walk AXFocusedWindow, skipping UI chrome; if AXWebArea exists, focus on it
            web_area = None
            queue = [(win, 0)]
            visited = 0
            while queue and visited < max_nodes and (time.monotonic() - t0) < budget_sec:
                node, depth = queue.pop(0)
                visited += 1
                role = self.get_str(node, "AXRole") or ""

                if role == "AXWebArea":
                    web_area = node
                    url = (self.get_str(node, "AXURL") or "").strip()
                    # Release remaining non-web-area nodes and switch walk to AXWebArea only
                    for pending, _ in queue:
                        if pending != win:
                            self.cf.CFRelease(pending)
                    queue.clear()
                    break

                if role in TEXT_ROLES:
                    min_len = 6 if role == "AXHeading" else 16
                    val = self.get_str(node, "AXValue") or self.get_str(node, "AXTitle")
                    add_block(val, min_len=min_len)

                if depth < 16 and role not in SKIP_ROLES:
                    ch_ref = self.get_attr(node, "AXChildren")
                    if ch_ref:
                        if self.cf.CFGetTypeID(ch_ref) == self.cf.CFArrayGetTypeID():
                            cnt = min(self.cf.CFArrayGetCount(ch_ref), 60)
                            for i in range(cnt):
                                child = self.cf.CFArrayGetValueAtIndex(ch_ref, i)
                                if child:
                                    self.cf.CFRetain(child)
                                    queue.append((child, depth + 1))
                        self.cf.CFRelease(ch_ref)

                if node != win:
                    self.cf.CFRelease(node)

            for pending, _ in queue:
                if pending != win:
                    self.cf.CFRelease(pending)

            # 3. If a browser/Electron AXWebArea was found, extract text cleanly inside it
            if web_area:
                blocks.clear()
                seen.clear()
                if focused_el:
                    sel = self.get_str(focused_el, "AXSelectedText")
                    if sel:
                        add_block(sel, min_len=4)
                if not any(url.lower().startswith(p) for p in SKIP_URL_PREFIXES):
                    wqueue = [(web_area, 0)]
                    wvisited = 0
                    while (
                        wqueue
                        and wvisited < max_nodes
                        and (time.monotonic() - t0) < budget_sec + 0.25
                        and sum(len(b) for b in blocks) < 3200
                    ):
                        node, depth = wqueue.pop(0)
                        wvisited += 1
                        role = self.get_str(node, "AXRole") or ""
                        if role in TEXT_ROLES:
                            min_len = 6 if role == "AXHeading" else 16
                            val = self.get_str(node, "AXValue") or self.get_str(node, "AXTitle")
                            add_block(val, min_len=min_len)
                        if depth < 20 and role not in SKIP_ROLES:
                            ch_ref = self.get_attr(node, "AXChildren")
                            if ch_ref:
                                if self.cf.CFGetTypeID(ch_ref) == self.cf.CFArrayGetTypeID():
                                    cnt = min(self.cf.CFArrayGetCount(ch_ref), 80)
                                    for i in range(cnt):
                                        child = self.cf.CFArrayGetValueAtIndex(ch_ref, i)
                                        if child:
                                            self.cf.CFRetain(child)
                                            wqueue.append((child, depth + 1))
                                self.cf.CFRelease(ch_ref)
                        if node != web_area:
                            self.cf.CFRelease(node)
                    for pending, _ in wqueue:
                        if pending != web_area:
                            self.cf.CFRelease(pending)
                if web_area != win:
                    self.cf.CFRelease(web_area)

            return title, url, blocks
        finally:
            if focused_el:
                self.cf.CFRelease(focused_el)
            if win:
                self.cf.CFRelease(win)
            self.cf.CFRelease(app)


def get_frontmost_app():
    script = (
        'tell application "System Events"\n'
        "  set p to first application process whose frontmost is true\n"
        '  return (name of p) & linefeed & (unix id of p)\n'
        "end tell"
    )
    proc = subprocess.run(
        ["osascript", "-e", script],
        capture_output=True,
        text=True,
        timeout=3,
    )
    if proc.returncode != 0:
        return None
    lines = [ln.strip() for ln in proc.stdout.strip().splitlines()]
    if len(lines) < 2:
        return None
    try:
        return lines[0], int(lines[1])
    except ValueError:
        return None


def fetch_blocked_rules():
    try:
        with urllib.request.urlopen(f"{SERVER_URL}/api/privacy", timeout=3) as res:
            data = json.loads(res.read().decode("utf-8"))
            return [r.strip().lower() for r in data.get("blocked_rules", []) if r.strip()]
    except Exception:
        return []


def fetch_capture_apps():
    try:
        with urllib.request.urlopen(f"{SERVER_URL}/api/apps", timeout=3) as res:
            data = json.loads(res.read().decode("utf-8"))
            mode = data.get("capture_mode", "all")
            allowed = [a.strip() for a in data.get("allowed_apps", []) if a.strip()]
            return mode, allowed
    except Exception:
        return "all", []


def canonical_app_aliases(name: str):
    low = name.strip().lower()
    aliases = {low}
    if low in ("visual studio code", "vs code", "code"):
        aliases.update(("visual studio code", "vs code", "code"))
    elif low in ("iterm", "iterm2"):
        aliases.update(("iterm", "iterm2"))
    elif low in ("zen", "zen browser"):
        aliases.update(("zen", "zen browser"))
    return aliases


def is_app_allowed(app_name: str, capture_mode: str, allowed_apps) -> bool:
    if capture_mode != "allowlist":
        return True
    incoming = canonical_app_aliases(app_name)
    for allowed in allowed_apps:
        if incoming & canonical_app_aliases(allowed):
            return True
    return False


def matched_block_rule(app_name: str, window_title: str, url: str, rules):
    haystack = f"{app_name} {window_title} {url}".lower()
    for rule in rules:
        if rule in haystack:
            return rule
    return None


def is_ignored_window(app_name: str, window_title: str, url: str) -> str | None:
    app_low = app_name.strip().lower()
    title_low = window_title.strip().lower()
    url_low = url.strip().lower()
    if app_low in SKIP_APPS:
        return f"os-chrome:{app_name}"
    if any(url_low.startswith(p) for p in SKIP_URL_PREFIXES):
        return f"internal-url:{url[:40]}"
    if title_low == "cortex" or title_low.startswith("cortex —") or title_low.startswith("cortex -"):
        return "self:cortex"
    return None


BROWSER_SUFFIX_RE = re.compile(
    r"(?:\s*-\s*High memory usage\s*-\s*[^-]+)?\s*-\s*(?:Brave|Google Chrome|Safari|Arc|Mozilla Firefox|Microsoft Edge)(?:\s*-\s*.*)?$",
    re.IGNORECASE,
)


def clean_window_title(window_title: str) -> str:
    return BROWSER_SUFFIX_RE.sub("", window_title).strip()


def send_capture(payload):
    req = urllib.request.Request(
        f"{SERVER_URL}/api/capture",
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=5) as res:
        return json.loads(res.read().decode("utf-8"))


def run_once(ax: MacAX, rules, capture_mode: str = "all", allowed_apps=None, last_sig=None):
    front = get_frontmost_app()
    if not front:
        return last_sig
    app_name, pid = front

    # Fast check before reading window tree
    if app_name.strip().lower() in SKIP_APPS:
        return last_sig
    if not is_app_allowed(app_name, capture_mode, allowed_apps or []):
        sig = ("not-allowed", app_name)
        if sig != last_sig:
            print(f"[IGNORED-APP] {app_name} (not enabled in Settings -> Capture Apps)", flush=True)
        return sig
    early_rule = matched_block_rule(app_name, "", "", rules)
    if early_rule:
        sig = ("blocked", app_name, early_rule)
        if sig != last_sig:
            print(f"[BLOCKED] {app_name} (rule: {early_rule})", flush=True)
        return sig

    window_title, url, blocks = ax.read_window_content(pid)
    ignore_reason = is_ignored_window(app_name, window_title, url)
    if ignore_reason:
        return last_sig

    rule = matched_block_rule(app_name, window_title, url, rules)
    if rule:
        sig = ("blocked", app_name, window_title, rule)
        if sig != last_sig:
            print(f"[BLOCKED] {app_name} — {window_title} (rule: {rule})", flush=True)
        return sig

    clean_title = clean_window_title(window_title) or window_title

    # Join separate UI blocks with newlines so unrelated labels never glue into fake phrases
    parts = []
    if clean_title:
        parts.append(clean_title)
    parts.extend(blocks)
    text = "\n".join(parts).strip()
    if len(text) < 25:
        return last_sig

    digest = hashlib.sha1(text[:2000].encode("utf-8", errors="ignore")).hexdigest()[:12]
    sig = (app_name, clean_title, digest)
    if sig == last_sig:
        return last_sig

    result = send_capture(
        {
            "app_name": app_name,
            "window_title": clean_title,
            "text": text[:3500],
            "source_url": url if url.startswith(("http://", "https://")) else None,
            "source": "watcher",
        }
    )
    if result.get("blocked"):
        print(
            f"[BLOCKED] {app_name} — {clean_title} ({result.get('blocked_rule')})",
            flush=True,
        )
    else:
        names = [t["name"] for t in result.get("extracted_terms", [])]
        if names:
            print(
                f"[CAPTURED] {app_name} — {clean_title} -> {len(names)} high-value terms ({', '.join(names)})",
                flush=True,
            )
        else:
            print(
                f"[SKIPPED-LOW-VALUE] {app_name} — {clean_title} "
                f"({result.get('total_tokens', 0)} tokens, 0 high-value concepts)",
                flush=True,
            )
    return sig


def main():
    if sys.platform != "darwin":
        print(
            "mac-watcher runs on macOS (darwin). On Linux/Windows, use the Capture tab in the web UI.",
            flush=True,
        )
        sys.exit(1)

    parser = argparse.ArgumentParser(description="Cortex macOS background window watcher")
    parser.add_argument("--once", action="store_true", help="Inspect the active window once and exit")
    parser.add_argument("--poll", type=float, default=POLL_SECONDS, help="Polling interval in seconds")
    args = parser.parse_args()

    ax = MacAX()
    if not ax.is_trusted():
        print(
            "[ERROR] macOS Accessibility permission is not granted for this process.\n"
            "Enable it in System Settings -> Privacy & Security -> Accessibility, then retry.",
            flush=True,
        )
        sys.exit(1)

    rules = fetch_blocked_rules()
    capture_mode, allowed_apps = fetch_capture_apps()
    if args.once:
        run_once(ax, rules, capture_mode, allowed_apps)
        return

    mode_desc = (
        f"only {len(allowed_apps)} enabled apps"
        if capture_mode == "allowlist"
        else "all apps"
    )
    print(
        f"Watching active macOS windows every {args.poll:.0f}s -> {SERVER_URL}/api/capture "
        f"({mode_desc}, {len(rules)} privacy rules loaded)",
        flush=True,
    )
    last_sig = None
    last_config_refresh = time.monotonic()

    while True:
        try:
            if time.monotonic() - last_config_refresh >= 15:
                refreshed_rules = fetch_blocked_rules()
                if refreshed_rules:
                    rules = refreshed_rules
                capture_mode, allowed_apps = fetch_capture_apps()
                last_config_refresh = time.monotonic()
            last_sig = run_once(ax, rules, capture_mode, allowed_apps, last_sig)
        except urllib.error.URLError as err:
            print(f"[WAIT] cortex-server not reachable at {SERVER_URL}: {err.reason}", flush=True)
        except KeyboardInterrupt:
            print("\nStopped Cortex watcher.", flush=True)
            break
        except Exception as err:
            print(f"[WARN] {err}", flush=True)
        time.sleep(args.poll)


if __name__ == "__main__":
    main()
