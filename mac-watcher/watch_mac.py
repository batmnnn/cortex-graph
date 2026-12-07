#!/usr/bin/env python3
"""
Tiny macOS desktop watcher for Cortex.

Every few seconds it asks macOS (via AppleScript / Accessibility) for:
  1. The focused application name
  2. The front window title
  3. Visible text inside that window (or selected text when available)

Then it POSTs that JSON snapshot to the local Rust server at http://127.0.0.1:14780/api/capture.
Requires macOS Accessibility permission for your Terminal app.
"""

import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request

SERVER_URL = os.environ.get("CORTEX_SERVER_URL", "http://127.0.0.1:14780")
POLL_SECONDS = float(os.environ.get("CORTEX_POLL_SECONDS", "4"))

APPLESCRIPT = r'''
tell application "System Events"
    set frontApp to first application process whose frontmost is true
    set appName to name of frontApp
    set winTitle to ""
    set bodyText to ""
    try
        set winTitle to name of front window of frontApp
    end try
    try
        set uiElems to entire contents of front window of frontApp
        set chunks to {}
        set maxChunks to 40
        repeat with elem in uiElems
            if (count of chunks) ≥ maxChunks then exit repeat
            try
                set v to value of elem
                if class of v is text and (length of v) > 12 then
                    set end of chunks to v
                end if
            end try
        end repeat
        set AppleScript's text item delimiters to " "
        set bodyText to chunks as text
    end try
    return appName & linefeed & winTitle & linefeed & bodyText
end tell
'''


def read_active_window():
    proc = subprocess.run(
        ["osascript", "-e", APPLESCRIPT],
        capture_output=True,
        text=True,
        timeout=5,
    )
    if proc.returncode != 0:
        return None
    lines = proc.stdout.split("\n", 2)
    app_name = lines[0].strip() if len(lines) > 0 else ""
    window_title = lines[1].strip() if len(lines) > 1 else ""
    body_text = lines[2].strip() if len(lines) > 2 else ""
    text = f"{window_title}. {body_text}".strip()
    if not app_name or len(text) < 15:
        return None
    return {"app_name": app_name, "window_title": window_title, "text": text[:3000]}


def send_capture(payload):
    req = urllib.request.Request(
        f"{SERVER_URL}/api/capture",
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=5) as res:
        return json.loads(res.read().decode("utf-8"))


def main():
    if sys.platform != "darwin":
        print("mac-watcher runs on macOS (darwin). On Linux/Windows, use the Capture tab in the web UI.")
        sys.exit(1)

    print(f"Watching active macOS window every {POLL_SECONDS}s -> {SERVER_URL}/api/capture")
    last_signature = None

    while True:
        try:
            snap = read_active_window()
            if snap:
                sig = (snap["app_name"], snap["window_title"], snap["text"][:160])
                if sig != last_signature:
                    last_signature = sig
                    result = send_capture(snap)
                    if result.get("blocked"):
                        print(f"[BLOCKED] {snap['app_name']} ({result.get('blocked_rule')})")
                    else:
                        names = [t["name"] for t in result.get("extracted_terms", [])]
                        print(
                            f"[CAPTURED] {snap['app_name']} — {snap['window_title']} -> "
                            f"{len(names)} rare terms ({', '.join(names) or 'none'})"
                        )
        except urllib.error.URLError as err:
            print(f"[WAIT] cortex-server not reachable at {SERVER_URL}: {err.reason}")
        except Exception as err:
            print(f"[WARN] {err}")
        time.sleep(POLL_SECONDS)


if __name__ == "__main__":
    main()
