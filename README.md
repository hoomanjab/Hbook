# Hbook

[English](README.md) | [فارسی](README.fa.md)

[![CI](https://github.com/hoomanjab/Hbook/actions/workflows/ci.yml/badge.svg)](https://github.com/hoomanjab/Hbook/actions/workflows/ci.yml)

Android ebook reader with a Safe Rust core, JNI bridge, and Kotlin UI. Reads local EPUB, PDF, MOBI/AZW/AZW3/PRC, FB2/FBZ, TXT/Markdown, and CBZ files.

| | |
| --- | --- |
| Package | `com.hooman.hbook` |
| Version | `1.1.2` (`versionCode` 5) |
| SDK | minSdk 26, targetSdk 35, compileSdk 35 |
| Release | [v1.1.2 — Hbook-v1.1.2.apk](https://github.com/hoomanjab/Hbook/releases/tag/v1.1.2) (signed) |
| License | [MIT](LICENSE) |

## Features

- Local import through the system document picker (SAF) with read permission for EPUB, PDF, MOBI/AZW/AZW3/PRC, FB2/FBZ, TXT/Markdown, and CBZ comic archives.
- **40 paper themes** (light, dark, muted, and vivid palettes) generated from `design-system/tokens.json`, with WCAG AA contrast checks for every theme. Theme selection, font size, line height, and text justification are persisted.
- **Three reading modes for reflowable books**: vertical scroll, horizontal paged LTR, and horizontal paged RTL, persisted as one global setting. Paged modes use CSS multi-column layout in the WebView (one column per viewport width, `translateX` page advance, no page overflow); pages are recomputed after fonts/images load and on resize/font changes.
- **Paged gestures**: horizontal swipes and left/right 25% edge taps turn pages (mirrored in RTL), the center tap toggles the reader chrome, and long-press starts native text selection without turning a page. Next on the last page opens the next chapter; previous on the first page opens the previous chapter at its end.
- **Mode-independent progress**: one chapter + character-offset anchor stored in the existing legacy `$bookKey.chapter`/`$bookKey.scroll` preferences (`.scroll` holds the character offset) so the frozen JNI/store schema stays unchanged. The same position is restored across reading mode, font-size, and screen-size changes; PDF keeps page index + offset progress (paged mode preserves the page index and resets the in-page offset to 0).
- **Native text selection with a compact floating `ActionMode.Callback2` toolbar** placed near the selection: **Highlight, Note, Quote, Copy**. Native selection handles remain usable; known conflicting system/WebView items (Copy/Cut/Paste/Select-all/Share and copy/share/select-all titles) are pruned; no sheet opens merely by selecting text—note and quote sheets open only after their action is tapped; an outside tap clears the selection and never turns a page in paged mode; works with RTL and mixed Persian/English text.
- **Text justification** (`Ragged` / `Justify`) with headings, captions, preformatted text, and table cells kept start-aligned.
- **Custom reading font import**: TTF, OTF, WOFF, and WOFF2 up to 2 MB, validated by magic bytes, copied into app-private `files/fonts`, embedded as a cached base64 `@font-face` rule, persisted, and resettable to the built-in serif; unreferenced font files are cleaned up.
- **Hardened EPUB 2/3 parsing in Rust**: XML declaration/DOCTYPE/HTML-entity sanitization, BOM and declared-encoding decoding, case-insensitive and percent-decoded path resolution, multi-rootfile support, breadth-first OPF scan fallback when `META-INF/container.xml` is missing or malformed, missing spine item skipping, path-traversal rejection, and bounded archive extraction (1 GB archive, 10,000 ZIP entries, 128 MB per entry, 512 MB total extracted, 8 MB XML, 32 MB per chapter, 128 MB total chapters, 10,000 chapters). The Kotlin fallback applies the same `BookLimits` caps.
- Multi-format Rust core (`hbook-formats`) for DRM-free MOBI/AZW/AZW3/PRC (PalmDOC decompression, EXTH metadata, embedded images), FB2/FBZ (metadata, sections, binary images), plain text/Markdown (encoding detection, heading-based chapters), and CBZ (natural page ordering).
- PDF reading with the platform `android.graphics.pdf.PdfRenderer` (no extra dependency): vertically scrolling pages and a full-page paged mode that follows the same global reading-mode setting, lazy background rendering, bitmap LRU cache, swipe/edge/center-tap gestures in paged mode, page-jump sheet, theme-aware page frames, and persisted page/offset progress.
- Reflowable books render edge-to-edge in a WebView with network loads blocked; chapters are extracted to the app cache and loaded from `file:///` base URLs.
- **Store and JNI hardening**: Rust book handles are stored in a validated registry keyed by numeric IDs (no raw pointers or use-after-free), quote configuration bounds and text length are validated before layout, mark types are validated on save, TSV fields collapse tabs/newlines, and selection/mark text is capped at 20,000 characters.
- Reading progress and marks persisted through the Rust store and JNI into the legacy `hbook_reader` SharedPreferences keys and TSV mark format, so the Kotlin fallback remains data-compatible. Selected-passage anchors are stored separately in `hbook_settings`.
- Kotlin fallbacks for both EPUB loading (`EpubBook`) and storage (`ReaderStore`); native path is primary and falls back on any failure. The Kotlin EPUB fallback mirrors the resilient container/OPF/spine resolution and encoding handling.
- Debounced progress writes (300 ms after changes settle, flushed on `onPause` and when leaving the reader).
- Security defaults: `allowBackup="false"`, FileProvider exposes only `cacheDir/quotes/`, WebView file/content/network settings are locked down, and adaptive launcher icon plus in-app open-source licenses sheet.

## Architecture

### Rust core (`rust/`)

All domain crates declare `#![forbid(unsafe_code)]`; `unsafe` is isolated to the JNI boundary.

- `hbook-epub`: bounded ZIP extraction (stored/deflate), XML size cap (8 MB), tolerant `container.xml`/OPF/manifest/spine parsing, OPF scan fallback with depth/entry caps, chapter extraction to a caller-provided directory, `file:///` base URLs, and retained extraction root. Public API: `EpubBook::open`, `EpubBook::open_in`, `EpubBook::from_chapters`.
- `hbook-formats`: format detection (magic bytes first, extension fallback), MOBI/AZW/AZW3/PRC (PalmDB/PalmDOC with EXTH metadata and image extraction), FB2/FBZ (XML sanitization, metadata, sections, binary images), plain text/Markdown (BOM/UTF-16/legacy encodings, heading detection, chapter chunking), and CBZ (Safe ZIP extraction, natural page sort). Returns a format-agnostic `ParsedBook` with per-chapter `base_dir`.
- `hbook-store`: progress/mark models (`Mark`, `MarkType`, `ReadingProgress`), `AndroidStore` backed by an optional `AndroidStoreBridge` with in-memory fallback, desktop `FileStore`, JSON serialization, and TSV parity parsing.
- `hbook-quote`: deterministic text wrapping, truncation, measurement, and quote-card layout with input validation (dimensions 64–8192, font size 8–512, line height ≤ 1024, text ≤ 20,000 chars). Android quote-card rendering uses the platform `StaticLayout`/Canvas path in Kotlin for RTL shaping, tracking, and auto-fit fidelity.
- `hbook-jni`: `cdylib` exposing 14 panic-safe JNI functions. Book handles live in a mutex-guarded registry (`register_book`/`remove_book`/`with_book`) and invalid handle IDs are rejected. `nativeOpenBookIn` dispatches by detected format: EPUB through `hbook-epub`; MOBI/AZW/AZW3/PRC, FB2/FBZ, TXT/MD, and CBZ through `hbook-formats` converted into the same handle type used by `nativeGetEpub*`/`nativeFreeEpub`; PDF is rejected here and rendered in Kotlin. `quote_config` validates bounds and text length; store save rejects unknown mark types. `KotlinStoreBridge` calls `HbookJni` static callbacks for SharedPreferences persistence. Android target uses `android_logger`; `env_logger`, `dirs`, and desktop-only features are excluded from the Android build.

### Kotlin app (`app/src/main/java/com/hooman/hbook/`)

- `MainActivity.kt`: library and reader screens for reflowable books and PDFs, SAF import, WebView rendering, reading-mode wiring, appearance sheet (40 themes, size, line height, mode, justification, custom font import), PDF mode, sheets (contents/pages, appearance, notes, quote cards, menu, licenses, errors with details), selection bridge + floating action-mode callbacks, and debounced mode-independent progress persistence.
- `ReaderMode.kt`: `ReaderMode` (`SCROLL`, `PAGED_LTR`, `PAGED_RTL`), `SelectionAnchor`, and `ReaderSettings` (`hbook_settings` prefs for `reader_mode`, `reader_justified`, custom font path/name, and per-book mark anchors).
- `ReaderPagerJs.kt`: embedded JavaScript pager/anchor engine. Builds a TreeWalker text index, resolves character offsets with binary-searched `Range` rects, measures CSS multi-column page counts, advances pages with `translateX`, tracks scroll anchors, restores the anchor after late fonts/images/resize, and reports selection text/offsets/rects to Kotlin.
- `ReaderWebView.kt`: `ReaderWebView` gesture handling (swipe claiming in paged modes, long-press suppression, outside-tap selection clearing) and the wrapping `ActionMode.Callback2` that prunes conflicting system items, adds Highlight/Note/Quote/Copy, and positions the floating toolbar from the JS selection rect (`onGetContentRect` + `invalidateContentRect`).
- `BookLoader.kt`: `BookLimits` constants, bounded stream copy/read helpers, ZIP kind sniffing with entry caps, display-name resolution, caching picked documents in `cacheDir/books/<hash>/`, and routing to `PdfSupport`, `RustEpub`, or the Kotlin `EpubBook` fallback.
- `RustCore.kt`: synchronized one-time `HbookJni.init` with `volatile` readiness flag.
- `RustEpub.kt`: calls `nativeOpenBookIn` for any reflowable archive and reads title/author/chapters from the returned handle.
- `PdfReaderView.kt`: `PdfBook`, `PdfSupport` (validates PDFs and records page aspect ratios), and `PdfReaderView` (lazy `PdfRenderer` rendering, LRU cache, scroll/paged modes, paged gestures, page jump, progress callbacks, resource cleanup).
- `RustStore.kt`: JNI store facade, converts Rust mark JSON to legacy TSV, sanitizes TSV fields, falls back to `ReaderStore` on exception/false/unavailable library.
- `HbookJni.kt`: native declarations (`nativeOpenBookIn` and the existing EPUB/store/quote functions) and `hbook_reader` SharedPreferences callbacks (`.chapter`, `.scroll`, `.marks`; TSV `Highlight`/`Note`/`Quote` with field sanitization).
- `EpubBook.kt`, `ReaderStore.kt`: legacy Kotlin implementations kept as runtime fallbacks; `EpubBook.open` mirrors the tolerant container/OPF/spine path resolution, encoding decoding, and size/count caps.
- `QuoteCardRenderer.kt`: platform quote-card renderer.
- `Ui.kt`, `ThemeTokens.kt`: shared view primitives and generated design tokens.
- Other resources: `res/drawable/*`, adaptive icon in `res/mipmap-anydpi-v26/`, license notices in `assets/third_party_notices.txt`.

### Design system (`design-system/`)

`tokens.json` is the single source of truth. `build_tokens.py` generates `ThemeTokens.kt` and preview tokens and checks WCAG AA contrast for all 40 themes.

### Scripts

`scripts/generate_third_party_notices.py` resolves the Android Rust dependency graph (`cargo tree --target aarch64-linux-android`), collects license files, and regenerates `THIRD-PARTY-NOTICES.md`, `app/src/main/assets/third_party_notices.txt`, and the Rust crate table in `CREDITS.md`.

## Build and verification

Per `AGENTS.md`, Android SDK/NDK/Gradle/Java toolchains are never installed or run locally. Android builds and signing run only in GitHub Actions.

Host-only Rust checks:

```sh
cd rust
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo test --workspace --doc
cargo doc --workspace --no-deps --document-private-items
```

Design tokens and notices:

```sh
python design-system/build_tokens.py
python design-system/build_tokens.py --check
python scripts/generate_third_party_notices.py
```

### CI workflows

- `.github/workflows/ci.yml` (push to `main`/`rust-migration`/`release/**`, pull requests): Rust host checks (check, clippy, tests, doc tests, docs), Android build (4-ABI JNI via `cargo-ndk`, debug APK, Android lint via `gradle lintDebug`, and unsigned release APK artifacts), and a CI summary that requires both jobs to pass.
- `.github/workflows/release.yml` (`v*` tag push or manual dispatch, default tag `v1.1.2`): builds the 4-ABI JNI library, signs the release APK using repository secrets `HBOOK_KEYSTORE_BASE64`, `HBOOK_KEYSTORE_PASSWORD`, `HBOOK_KEY_ALIAS`, and `HBOOK_KEY_PASSWORD`, verifies it with `apksigner`, and publishes `Hbook-<tag>.apk` plus `THIRD-PARTY-NOTICES.md` and `CREDITS.md` to GitHub Releases.

### Verification status (v1.1.2)

- Host Rust (local host run): 156 unit/integration tests pass (`hbook-epub` 54, `hbook-formats` 51, `hbook-jni` 17, `hbook-quote` 13, `hbook-store` 21); 6 doc tests pass (`hbook-epub` 3, `hbook-formats` 1, `hbook-quote` 1, `hbook-store` 1; `hbook-jni` emits the expected `cdylib` doc-test warning); `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo doc --workspace --no-deps --document-private-items` pass.
- Design tokens: `python design-system/build_tokens.py --check` passes ("Tokens are in sync and all contrast checks pass") for all 40 themes.
- Android build, `lintDebug`, and signed release APK verification run in GitHub Actions only; v1.1.2 Android checks are pending until the branch is pushed and the CI/release workflows run. On-device behavior must be checked with the manual checklist below.

### Manual verification checklist (v1.1.2)

- [ ] **EPUB LTR scroll**: open a chapter, scroll, leave and reopen the book; position persists. Center tap toggles chrome; appearance controls still work.
- [ ] **EPUB LTR paged**: switch to `LTR` in Appearance; one column per screen with no horizontal/vertical overflow. Swipe left = next, swipe right = previous; right 25% edge tap = next, left 25% = previous; center tap toggles chrome; long-press selects text and never turns the page.
- [ ] **Chapter boundaries**: on the last page, Next opens the next chapter at page 1; on the first page, Prev opens the previous chapter at its last page.
- [ ] **EPUB RTL/Persian**: switch to `RTL`; document direction is RTL, pages flow right-to-left, swipe and edge-tap directions are mirrored, Persian text shapes correctly, and duplicate the checks above on a Persian book.
- [ ] **Rotation**: rotate portrait/landscape in scroll, paged LTR, paged RTL, and PDF modes; same chapter/page/anchor is restored.
- [ ] **Font-size/layout change**: change text size, line spacing, justification, theme, and imported custom font; the same chapter/anchor is preserved, and each setting persists after relaunch.
- [ ] **Mode-independent progress**: note a spot, switch scroll ↔ paged LTR ↔ paged RTL, and relaunch; position restores near the same character offset in every mode.
- [ ] **PDF**: open a PDF; scroll mode renders pages lazily, page-jump and Prev/Next work; switch to a paged mode in Appearance; pages fit the viewport, swipes/edge taps turn pages, center tap toggles chrome, rotation preserves the page, and `PdfReaderView` is not broken by mode changes.
- [ ] **Selection toolbar**: long-press a word; native handles stay and a compact floating toolbar appears near the selection with Highlight, Note, Quote, Copy and no duplicate system Copy/Share/Select-all items. Selection alone never opens a sheet. Adjust handles, then tap outside the selection in paged mode: selection clears and the page does not turn; subsequent edge/center taps work. Highlight saves directly and appears in Notes; Note/Quote open their sheets only after tapping those actions; Copy copies and shows a notice. Verify in RTL and mixed Persian/English text.
- [ ] **Appearance/font import**: browse all 40 themes; toggle Ragged/Justify; import a valid TTF/OTF/WOFF/WOFF2 (≤ 2 MB) and verify rejection of malformed or > 2 MB files; Reset returns to the built-in serif; an imported-but-cancelled font is cleaned up.
- [ ] **Hardening/regression**: malformed or oversized EPUB fails with the error sheet instead of crashing; existing v1.1.0 progress and marks remain readable; Notes & highlights sheet lists saved entries; quote-card sharing exposes only the cache quote PNG through FileProvider.

## Known limitations

- EPUB navigation follows OPF spine order; EPUB3 nav/NCX labels are not used for chapter titles (chapter titles come from the first heading).
- Paged mode uses CSS multi-column layout inside the WebView; complex layouts (very tall tables/figures, wide images, nested multi-column CSS) can paginate approximately. Anchors are character offsets and snap to the nearest visible character.
- Custom reading fonts are capped at 2 MB and embedded as base64 `@font-face`; WOFF/WOFF2 rendering depends on the installed WebView, and TTC collections are not accepted.
- PDF reading is page-image based: paged mode displays one fitted page per screen, switching to paged resets the in-page offset (page index is preserved), and PDF does not support text selection, notes, search, or zoom.
- The selection toolbar prunes known system/WebView IDs and English copy/share/select-all titles; additional items added by WebView or OEM ROMs with other IDs or localized titles may remain.
- DRM/encrypted MOBI/AZW/AZW3, FB2, ZIP, and PDF files are not supported.
- Advanced MOBI/KF8 layout features (custom fonts, complex fixed layouts, embedded stylesheets beyond the basic text stream) are simplified.
- Quote-card layout and rendering run in Kotlin (`QuoteCardRenderer`), not the Rust `hbook-quote` layout pass, to preserve RTL shaping, tracking, and auto-fit behavior.
- Mark timestamps are not persisted in the shared TSV format (legacy parity).

## License and credits

Hbook source code is licensed under the [MIT License](LICENSE). Third-party license texts are in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and inside the app under **More → Open source licenses**.

Development was assisted by **DeepSeek**, **OpenCode**, and **NVIDIA Nemotron**; design work used the **ui-ux-pro-max** and **taste-skill** OpenCode skills. The full list of third-party repositories, build/CI actions, Android/Kotlin components, and all 55 third-party Rust crates bundled into `libhbook_jni.so` is in [CREDITS.md](CREDITS.md).
