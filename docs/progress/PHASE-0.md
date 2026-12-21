# Phase 0 Report — v1.1.x landing and baseline audit

Date: 2026-12-21
Branch: `fix/reader-pages` (PR #9 open into `main`; not merged, no tag/release)
Final CI run: `50800217668` on `d1d68fa` — **SUCCESS**

## Scope completed
1. Committed the prepared Hbook v1.1.2 work in small concern-scoped commits:
   - `feat(rust): harden EPUB/quote parsing and JNI handles`
   - `feat(design): add 40 paper themes and contrast validation`
   - `feat(android): harden book loading, storage and providers`
   - `feat(reader): add reading modes, anchors, selection toolbar and fonts`
   - `chore(release): prepare v1.1.2 version, CI and docs`
2. Pushed `fix/reader-pages` and opened PR #9 to `main` (awaiting maintainer; **not merged**).
3. Fixed CI failures at root cause:
   - `MainActivity.kt`: removed invalid/duplicate WebView settings assignments (compile errors).
   - `themes.xml` / `values-v27/themes.xml`: moved API 27 `windowLightNavigationBar` into `values-v27` to satisfy `lintDebug` NewApi.
   - `QuoteCardRenderer.kt`: used `LineBreaker.BREAK_STRATEGY_HIGH_QUALITY`.
4. Phase 0 audit fixes:
   - `PdfReaderView.kt`: PDF page count cap (`PDF_MAX_PAGES = 10_000`), `closed` guards on UI callbacks, `volatile` `lastPageWidth`, close on `onDetachedFromWindow`, bitmap cleanup path on close no longer drops posted runnables (closed check recycles bitmaps).
   - `BookLoader.kt`: fail fast on declared oversized files via `OpenableColumns.SIZE`, delete partial cache copy on failure.
   - `MainActivity.kt`: error sheet now distinguishes DRM/password-protected books and oversized/too-many-pages files with specific titles and guidance, in addition to details.
   - `.github/workflows/ci.yml`: pushes on `develop/**` plus `main`, `rust-migration`, `release/**`; PRs on all branches; host job runs check, clippy, tests, `cargo test --doc`, `cargo doc`.
5. Regenerated notices/licenses with `scripts/generate_third_party_notices.py`; outputs unchanged and verified in sync.

## Files changed in Phase 0 commit `d1d68fa`
- `app/src/main/java/com/hooman/hbook/BookLoader.kt`
- `app/src/main/java/com/hooman/hbook/MainActivity.kt`
- `app/src/main/java/com/hooman/hbook/PdfReaderView.kt`
- plus earlier commits on the branch (Rust hardening, design tokens, Android reader/hardening, workflows/docs).

## Real command output summary
### Local (host)
- `cargo check --workspace --all-targets`: exit 0.
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0.
- `cargo test --workspace --all-targets`: **156 passed, 0 failed** — epub 54, formats 51, jni 17, quote 13, store 21.
- `cargo test --workspace --doc`: **6 passed, 0 failed** (epub 3, formats 1, quote 1, store 1) with expected `cdylib` warning.
- `cargo doc --workspace --no-deps`: exit 0.
- `python design-system/build_tokens.py --check`: exit 0 — 40 themes, all contrast checks pass.
- `python scripts/generate_third_party_notices.py`: exit 0 — 55 crates, 56 unique license texts; outputs byte-identical to tracked files. Warning: `jni-sys-macros 0.4.1` has no license file on disk (metadata says `MIT OR Apache-2.0`).
- License scan over Android target tree (`cargo tree -p hbook-jni --target aarch64-linux-android`): no GPL/AGPL/LGPL crates. Host `cargo metadata` flagged `r-efi 7.2.0` (`MIT OR Apache-2.0 OR LGPL-2.1-or-later`), not present in the Android dependency tree.

### CI (run 50800217668, commit `d1d68fa`)
- `Rust Host Checks`: success (cargo check, clippy `-D warnings`, tests, doctests, cargo doc).
- `Android APK Build`: success — cargo-ndk for arm64-v8a/armeabi-v7a/x86/x86_64, `gradle assembleDebug`, `gradle lintDebug`, `gradle assembleRelease`, debug/release artifacts uploaded.
- `CI Summary`: success.
- No `#[allow]` in `rust/`; domain crates keep `#![forbid(unsafe_code)]`; `unsafe` only in `hbook-jni` boundary; existing JNI signatures and persistence keys unchanged.

## APK size delta
| Artifact | Bytes | Delta |
| --- | --- | --- |
| v1.0.0 release APK (GitHub release) | 8,562,595 | baseline |
| v1.1.0 release APK (GitHub release) | 9,166,255 | +603,660 vs v1.0.0 |
| v1.1.2 release APK unsigned (CI artifact) | 9,226,247 | +59,992 vs v1.1.0; +663,652 vs v1.0.0 (+7.75%) |
| v1.1.2 debug APK (CI artifact) | 10,645,809 | — |

Per-ABI uncompressed native lib totals (including `libhbook_jni.so`), v1.0.0 -> v1.1.2:
| ABI | v1.0.0 lib/ bytes | v1.1.2 lib/ bytes | Delta | libhbook_jni.so v1.1.2 |
| --- | --- | --- | --- | --- |
| arm64-v8a | 1,903,480 | 2,187,128 | +283,648 | 1,251,096 |
| armeabi-v7a | 750,984 | 943,184 | +192,200 | 935,192 |
| x86 | 2,068,328 | 2,408,480 | +340,152 | 1,397,796 |
| x86_64 | 2,064,040 | 2,399,056 | +335,016 | 1,382,792 |

Driver of increase: new EPUB/MOBI/FB2/TXT/CBZ format parsing and quote layout in shared Rust JNI plus reader UI/theme code. No new third-party runtime dependency was added for v1.1.2; notices unchanged.

## VERIFIED vs UNVERIFIED
### VERIFIED
- Rust host builds, clippy, unit tests, doctests, rustdoc.
- Android debug/release build, APK packaging, and Android lint via GitHub Actions CI.
- Design token sync and WCAG contrast checks for 40 themes.
- License notices generation and Android-target license scan (no GPL/AGPL/LGPL).
- APK sizes and per-ABI library sizes from CI artifacts.
- PDF page-count cap, oversized fail-fast, DRM/oversized error copy implemented (code review + build/lint; runtime behavior on device NOT verified).

### UNVERIFIED (requires real device/emulator)
- Installing and navigating the app; opening real EPUB/MOBI/AZW3/FB2/FBZ/TXT/MD/CBZ/PDF files.
- Touch gestures, paged/scroll/RTL page turns, selection toolbar, highlights/notes/quote card sharing.
- Custom font import UI (v1.1.2 current 2 MB limit pending Phase 1 spec), theme switching, font scale, RTL/Persian rendering.
- PDF rendering quality, paged PDF gestures, progress restore across process death.
- Error sheet display for actual DRM MOBI and >1 GB file, TalkBack/accessibility, safe areas/cutouts.
- APK signed release install/upgrade behavior (CI builds unsigned release).

## Open risks
- Real-device regressions cannot be caught locally; CI covers build/lint only.
- `PdfReaderView` page-count cap of 10,000 still allocates views/ratios for large PDFs; acceptable bound but device memory behavior unverified.
- `jni-sys-macros 0.4.1` package on disk lacks license file; workspace license metadata is MIT OR Apache-2.0. Manual license review may be needed before release.
- Pre-existing Rust formatting drift (`cargo fmt --check`) is not enforced in CI.

## Manual device checklist (Phase 0 baseline)
1. Install CI debug APK on API 26 and API 35 device.
2. Open one file of each format; verify title/author and content.
3. Verify DRM MOBI shows "This book is protected" sheet; oversized file shows "This file is too large".
4. Open a PDF (multi-page), scroll, paged mode left/right/center taps, RTL toggle, rotate, leave/return, kill process and reopen progress.
5. Open EPUB, switch all reading modes, change themes, font size/line height, justification; verify Persian RTL.
6. Select text -> Copy/Highlight/Note/Quote; verify marks persist after restart.
7. Import a custom font (current 2 MB cap) and verify fallback when invalid.
8. Verify back navigation, insets, font scale 200%, TalkBack labels, no network needed in airplane mode.
