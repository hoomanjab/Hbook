#!/usr/bin/env python3
"""Generate third-party license notices for the Hbook Android release.

Reads the resolved Rust dependency graph for the Android JNI library
(`cargo metadata --filter-platform aarch64-linux-android`), collects the
license files shipped by each crate in the local cargo registry, and writes:

  - THIRD-PARTY-NOTICES.md
  - app/src/main/assets/third_party_notices.txt (shown in the in-app licenses sheet)
  - CREDITS.md (Rust crate table kept in sync between marker comments)

Run from the repository root (cargo must be on PATH):

  python scripts/generate_third_party_notices.py
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RUST_DIR = ROOT / "rust"
MD_OUT = ROOT / "THIRD-PARTY-NOTICES.md"
ASSET_OUT = ROOT / "app" / "src" / "main" / "assets" / "third_party_notices.txt"
CREDITS_OUT = ROOT / "CREDITS.md"
CREDITS_BEGIN = "<!-- BEGIN RUST CRATE TABLE -->"
CREDITS_END = "<!-- END RUST CRATE TABLE -->"
ANDROID_TARGET = "aarch64-linux-android"

ANDROID_COMPONENTS = [
    (
        "Kotlin standard library",
        "Apache-2.0",
        "https://kotlinlang.org",
    ),
    (
        "AndroidX libraries (core-ktx, appcompat, activity, lifecycle, annotation, collection and transitive AndroidX artifacts)",
        "Apache-2.0",
        "https://developer.android.com/jetpack/androidx",
    ),
    (
        "Material Components for Android",
        "Apache-2.0",
        "https://github.com/material-components/material-components-android",
    ),
]

LICENSE_PREFIXES = (
    "LICENSE",
    "LICENCE",
    "COPYING",
    "COPYRIGHT",
    "NOTICE",
    "UNLICENSE",
)


def run_cargo_metadata() -> dict:
    cmd = ["cargo", "metadata", "--format-version", "1"]
    proc = subprocess.run(
        cmd,
        cwd=RUST_DIR,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if proc.returncode != 0:
        sys.stderr.write(proc.stderr)
        raise SystemExit(f"cargo metadata failed with exit code {proc.returncode}")
    return json.loads(proc.stdout)


def android_crate_ids() -> set[tuple[str, str]]:
    """Use cargo tree's target-aware resolution for the exact Android dependency set."""
    cmd = [
        "cargo",
        "tree",
        "-p",
        "hbook-jni",
        "--target",
        ANDROID_TARGET,
        "-e",
        "normal",
        "--prefix",
        "none",
        "--format",
        "{p}",
    ]
    proc = subprocess.run(
        cmd,
        cwd=RUST_DIR,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if proc.returncode != 0:
        sys.stderr.write(proc.stderr)
        raise SystemExit(f"cargo tree failed with exit code {proc.returncode}")
    crates: set[tuple[str, str]] = set()
    for line in proc.stdout.splitlines():
        match = re.match(r"^([A-Za-z0-9_.-]+) v([0-9][^\s]*)", line.strip())
        if match:
            crates.add((match.group(1), match.group(2)))
    return crates


def android_crates(metadata: dict) -> list[dict]:
    tree_ids = android_crate_ids()
    result = []
    for pkg in metadata["packages"]:
        if pkg["name"].startswith("hbook-"):
            continue
        if (pkg["name"], pkg["version"]) in tree_ids:
            result.append(pkg)
    result.sort(key=lambda p: (p["name"].lower(), p["version"]))
    return result


def find_license_files(pkg: dict) -> list[Path]:
    manifest = Path(pkg["manifest_path"])
    crate_dir = manifest.parent
    files: list[Path] = []

    license_file = pkg.get("license_file")
    if license_file:
        candidate = Path(license_file)
        if not candidate.is_absolute():
            candidate = crate_dir / candidate
        if candidate.is_file():
            files.append(candidate)

    for entry in sorted(crate_dir.iterdir()):
        if not entry.is_file():
            continue
        upper = entry.name.upper()
        if upper.startswith(LICENSE_PREFIXES) and entry not in files:
            files.append(entry)
    return files


def normalize(text: str) -> str:
    return text.replace("\r\n", "\n").replace("\r", "\n").strip()


def update_credits(crate_entries: list[dict]) -> bool:
    if not CREDITS_OUT.is_file():
        return False
    text = CREDITS_OUT.read_text(encoding="utf-8").replace("\r\n", "\n")
    start = text.find(CREDITS_BEGIN)
    end = text.find(CREDITS_END)
    if start == -1 or end == -1 or end < start:
        sys.stderr.write("warning: CREDITS.md rust crate markers not found; skipped\n")
        return False
    block = [
        CREDITS_BEGIN,
        "## Rust crates bundled in `libhbook_jni.so` (Android)",
        "",
        f"The {len(crate_entries)} crates below are compiled into the Android JNI library. "
        "License texts are in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and "
        "`app/src/main/assets/third_party_notices.txt`.",
        "",
        "| Crate | Version | License | Repository |",
        "| --- | --- | --- | --- |",
    ]
    for entry in crate_entries:
        block.append(
            f"| {entry['name']} | {entry['version']} | {entry['license']} | {entry['repository']} |"
        )
    block.append(CREDITS_END)
    updated = text[:start] + "\n".join(block) + text[end + len(CREDITS_END):]
    if updated != text:
        CREDITS_OUT.write_text(updated, encoding="utf-8", newline="\n")
        return True
    return False


def main() -> None:
    metadata = run_cargo_metadata()
    crates = android_crates(metadata)

    crate_entries = []
    texts: dict[str, list[str]] = {}
    missing: list[str] = []

    for pkg in crates:
        name = pkg["name"]
        version = pkg["version"]
        license_expr = pkg.get("license") or "UNKNOWN"
        repository = pkg.get("repository") or f"https://crates.io/crates/{name}"
        license_files = find_license_files(pkg)

        labels = []
        if not license_files:
            missing.append(f"{name} {version} ({license_expr})")
        for file in license_files:
            try:
                raw = file.read_text(encoding="utf-8", errors="replace")
            except OSError as exc:
                sys.stderr.write(f"warning: cannot read {file}: {exc}\n")
                continue
            content = normalize(raw)
            if not content:
                continue
            label = f"{name} {version} ({file.name})"
            labels.append(label)
            texts.setdefault(content, []).append(label)

        crate_entries.append(
            {
                "name": name,
                "version": version,
                "license": license_expr,
                "repository": repository,
                "files": [f.name for f in license_files],
            }
        )

    def find_apache_text() -> str | None:
        for content in texts:
            if "Apache License" in content and "Version 2.0, January 2004" in content:
                return content
        return None

    apache_text = find_apache_text()
    if apache_text is None:
        raise SystemExit("No Apache-2.0 license text found among Rust crates")

    # Build the license text appendix once; both outputs share it.
    unique_texts = []
    for content, labels in texts.items():
        unique_texts.append((sorted(set(labels)), content))
    unique_texts.sort(key=lambda item: item[0][0].lower())

    md_lines: list[str] = []
    txt_lines: list[str] = []

    md_lines.append("# Third-Party Notices")
    md_lines.append("")
    md_lines.append(
        "Hbook's own source code is licensed under the MIT License (see [LICENSE](LICENSE)). "
        "This file lists the third-party open-source components bundled in the Hbook Android "
        "application and the license texts that apply to them. Hbook does not modify these components."
    )
    md_lines.append("")
    md_lines.append(
        "The Android system WebView and OS runtime are part of the device platform and are not "
        "redistributed in the APK. Build tools and developer-only tooling are not part of the APK."
    )
    md_lines.append("")
    md_lines.append("Generated by `scripts/generate_third_party_notices.py`; do not edit by hand.")
    md_lines.append("")
    md_lines.append("## Rust crates bundled in `libhbook_jni.so` (Android)")
    md_lines.append("")
    md_lines.append("| Crate | Version | License | Repository |")
    md_lines.append("| --- | --- | --- | --- |")
    for entry in crate_entries:
        md_lines.append(
            f"| {entry['name']} | {entry['version']} | {entry['license']} | {entry['repository']} |"
        )
    md_lines.append("")
    if missing:
        md_lines.append(
            "Where a published crate does not include a standalone license file, its license "
            "expression in the table applies and the corresponding standard license text is "
            "included in the appendix below."
        )
        md_lines.append("")
    md_lines.append("## Android and Kotlin components")
    md_lines.append("")
    md_lines.append("| Component | License | Homepage |")
    md_lines.append("| --- | --- | --- |")
    for name, lic, url in ANDROID_COMPONENTS:
        md_lines.append(f"| {name} | {lic} | {url} |")
    md_lines.append("")
    md_lines.append("## License texts")
    md_lines.append("")
    for index, (labels, content) in enumerate(unique_texts, start=1):
        md_lines.append(f"### {index}. Applies to: {', '.join(labels)}")
        md_lines.append("")
        md_lines.append("```text")
        md_lines.append(content)
        md_lines.append("```")
        md_lines.append("")
    md_lines.append("---")
    md_lines.append("")
    md_lines.append(
        "Android/Kotlin components listed above are licensed under the Apache License, Version 2.0 "
        "(included in the license texts above)."
    )
    md_lines.append("")

    txt_lines.append("HBOOK - THIRD-PARTY NOTICES")
    txt_lines.append("")
    txt_lines.append(
        "Hbook is released under the MIT License (see LICENSE in the source repository). "
        "This file lists the third-party open-source components bundled with the Android app "
        "and the license texts that apply to them."
    )
    txt_lines.append("")
    txt_lines.append("RUST CRATES BUNDLED IN libhbook_jni.so")
    txt_lines.append("=======================================")
    for entry in crate_entries:
        txt_lines.append(
            f"{entry['name']} {entry['version']} - {entry['license']} - {entry['repository']}"
        )
    if missing:
        txt_lines.append("")
        txt_lines.append(
            "Where a published crate does not include a standalone license file, its license expression applies and the corresponding standard license text is included below."
        )
    txt_lines.append("")
    txt_lines.append("ANDROID / KOTLIN COMPONENTS (Apache-2.0)")
    txt_lines.append("========================================")
    for name, lic, url in ANDROID_COMPONENTS:
        txt_lines.append(f"{name} - {lic} - {url}")
    txt_lines.append("")
    txt_lines.append("LICENSE TEXTS")
    txt_lines.append("=============")
    txt_lines.append("")
    for index, (labels, content) in enumerate(unique_texts, start=1):
        txt_lines.append("------------------------------------------------------------")
        txt_lines.append(f"[{index}] Applies to: {', '.join(labels)}")
        txt_lines.append("------------------------------------------------------------")
        txt_lines.append(content)
        txt_lines.append("")
    txt_lines.append("Android/Kotlin components listed above are licensed under the Apache License, Version 2.0 (included in the license texts above).")
    txt_lines.append("")

    MD_OUT.write_text("\n".join(md_lines), encoding="utf-8", newline="\n")
    ASSET_OUT.parent.mkdir(parents=True, exist_ok=True)
    ASSET_OUT.write_text("\n".join(txt_lines), encoding="utf-8", newline="\n")
    credits_changed = update_credits(crate_entries)

    print(f"Rust crates: {len(crate_entries)}")
    print(f"Unique license texts: {len(unique_texts)}")
    print(f"Wrote {MD_OUT.relative_to(ROOT)} ({MD_OUT.stat().st_size} bytes)")
    print(f"Wrote {ASSET_OUT.relative_to(ROOT)} ({ASSET_OUT.stat().st_size} bytes)")
    if credits_changed:
        print(f"Updated {CREDITS_OUT.relative_to(ROOT)}")
    if missing:
        print(f"WARNING: {len(missing)} crates have no license file on disk:")
        for item in missing:
            print(f"  - {item}")


if __name__ == "__main__":
    main()
