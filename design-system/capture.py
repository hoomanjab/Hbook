#!/usr/bin/env python3
"""Capture 390x844 preview screenshots with local Edge headless.

Usage:
  python design-system/capture.py --screens reader,contents --themes ivory,night --out design-system/preview/shots
Requires the preview served locally (e.g. python -m http.server 8765 --bind 127.0.0.1).
"""
from __future__ import annotations

import argparse
import concurrent.futures
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

EDGE = Path(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")
THEMES = ["ivory", "white", "night", "moss", "rose", "petrol"]
SCREENS = [
    "library-empty", "library-book", "loading",
    "reader", "reader-immersive", "reader-rtl",
    "contents", "appearance", "notes", "notes-empty",
    "selection", "note-dialog", "menu",
    "quote-preview", "quote-rtl", "error",
]
_local = threading.local()
_tls_lock = threading.Lock()
_profile_counter = 0


def profile_dir() -> Path:
    global _profile_counter
    if not hasattr(_local, "profile"):
        with _tls_lock:
            _profile_counter += 1
            idx = _profile_counter
        path = Path(tempfile.gettempdir()) / "hbook-edge-capture" / f"p{idx}"
        path.mkdir(parents=True, exist_ok=True)
        _local.profile = path
    return _local.profile


def capture_one(task: tuple[str, str, str, str]) -> tuple[str, str, bool, str]:
    screen, theme, out_dir, base = task
    out = Path(out_dir) / theme / f"{screen}.png"
    out.parent.mkdir(parents=True, exist_ok=True)
    url = f"{base}?screen={screen}&theme={theme}"
    cmd = [
        str(EDGE), "--headless=new", "--disable-gpu", "--hide-scrollbars",
        "--no-first-run", "--disable-extensions", "--force-device-scale-factor=1",
        "--window-size=390,844", "--virtual-time-budget=900",
        f"--user-data-dir={profile_dir()}", f"--screenshot={out}", url,
    ]
    for attempt in range(2):
        try:
            subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=25, check=False)
            if out.exists() and out.stat().st_size > 1000:
                return screen, theme, True, str(out)
        except subprocess.TimeoutExpired:
            pass
        time.sleep(0.4)
    return screen, theme, False, str(out)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--screens", default=",".join(SCREENS))
    ap.add_argument("--themes", default=",".join(THEMES))
    ap.add_argument("--out", default="design-system/preview/shots")
    ap.add_argument("--base", default="http://127.0.0.1:8765/design-system/preview/index.html")
    ap.add_argument("--workers", type=int, default=4)
    args = ap.parse_args()
    screens = [s for s in args.screens.split(",") if s]
    themes = [t for t in args.themes.split(",") if t]
    out_dir = Path(args.out).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    tasks = [(s, t, str(out_dir), args.base) for t in themes for s in screens]
    ok = 0
    failed = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.workers) as pool:
        for screen, theme, success, path in pool.map(capture_one, tasks):
            if success:
                ok += 1
            else:
                failed.append((theme, screen))
    print(f"captured {ok}/{len(tasks)} screenshots into {out_dir}")
    if failed:
        print("failed: " + ", ".join(f"{t}/{s}" for t, s in failed))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
