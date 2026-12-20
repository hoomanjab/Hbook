# Hbook

[English](README.md) | [فارسی](README.fa.md)

Android ebook reader with a Safe Rust core, JNI bridge, and Kotlin UI. Reads local EPUB, PDF, MOBI/AZW/AZW3/PRC, FB2/FBZ, TXT/Markdown, and CBZ files.

| | |
| --- | --- |
| Package | `com.hooman.hbook` |
| Version | `1.1.0` (`versionCode` 4) |
| SDK | minSdk 26, targetSdk 35, compileSdk 35 |
| Release | [v1.1.0 — Hbook-v1.1.0.apk](https://github.com/hoomanjab/Hbook/releases/tag/v1.1.0) (signed) |
| License | [MIT](LICENSE) |

## Features

- Local import through the system document picker (SAF) with read permission for EPUB, PDF, MOBI/AZW/AZW3/PRC, FB2/FBZ, TXT/Markdown, and CBZ comic archives.
- Hardened EPUB 2/3 parsing in Rust: XML declaration/DOCTYPE/HTML-entity sanitization, BOM and declared-encoding decoding, case-insensitive and percent-decoded path resolution, multi-rootfile support, OPF scan fallback when `META-INF/container.xml` is missing or malformed, missing spine item skipping, and safe ZIP extraction.
- Multi-format Rust core (`hbook-formats`) for DRM-free MOBI/AZW/AZW3/PRC (PalmDOC decompression, EXTH metadata, embedded images), FB2/FBZ (metadata, sections, binary images), plain text/Markdown (encoding detection, heading-based chapters), and CBZ (natural page ordering).
- PDF reading with the platform `android.graphics.pdf.PdfRenderer` (no extra dependency): vertically scrolling pages rendered lazily on a background thread, bitmap LRU cache, page-jump sheet, theme-aware page frames, and persisted page/offset progress.
- Reflowable books render in an edge-to-edge WebView; chapters are extracted to the app cache and loaded from `file:///` base URLs.
- Six paper themes (Ivory, White, Night, Moss, Rose, Petrol), font size and line-height controls, persistent theme selection, RTL support.
- Text selection actions for reflowable books: highlight, note, quote, copy; notes and highlights sheet; quote-card PNG rendering and sharing.
- Reading progress and marks persisted through the Rust store and JNI into the legacy `hbook_reader` SharedPreferences keys and TSV mark format, so the Kotlin fallback remains data-compatible.
- Kotlin fallbacks for both EPUB loading (`EpubBook`) and storage (`ReaderStore`); native path is primary and falls back on any failure. The Kotlin EPUB fallback mirrors the resilient container/OPF/spine resolution and encoding handling.
- Debounced scroll progress writes (300 ms after scrolling settles, flushed on `onPause` and when leaving the reader).
- Adaptive launcher icon with monochrome variant and an in-app open-source licenses sheet.

## Architecture

### Rust core (`rust/`)

All domain crates declare `#![forbid(unsafe_code)]`.

- `hbook-epub`: ZIP extraction (stored/deflate), tolerant `container.xml`/OPF/manifest/spine parsing, chapter extraction to a caller-provided directory, `file:///` base URLs, and retained extraction root. Public API: `EpubBook::open`, `EpubBook::open_in`, `EpubBook::from_chapters`.
- `hbook-formats`: format detection (magic bytes first, extension fallback), MOBI/AZW/AZW3/PRC (PalmDB/PalmDOC with EXTH metadata and image extraction), FB2/FBZ (XML sanitization, metadata, sections, binary images), plain text/Markdown (BOM/UTF-16/legacy encodings, heading detection, chapter chunking), and CBZ (Safe ZIP extraction, natural page sort). Returns a format-agnostic `ParsedBook` with per-chapter `base_dir`.
- `hbook-store`: progress/mark models (`Mark`, `MarkType`, `ReadingProgress`), `AndroidStore` backed by an optional `AndroidStoreBridge` with in-memory fallback, desktop `FileStore`, JSON serialization, and TSV parity parsing.
- `hbook-quote`: deterministic text wrapping, truncation, measurement, and quote-card layout. Android quote-card rendering uses the platform `StaticLayout`/Canvas path in Kotlin for RTL shaping, tracking, and auto-fit fidelity.
- `hbook-jni`: `cdylib` exposing 14 panic-safe JNI functions. `nativeOpenBookIn` dispatches by detected format: EPUB through `hbook-epub`; MOBI/AZW/AZW3/PRC, FB2/FBZ, TXT/MD, and CBZ through `hbook-formats` converted into the same `EpubBook` handle used by `nativeGetEpub*`/`nativeFreeEpub`; PDF is rejected here and rendered in Kotlin. `KotlinStoreBridge` calls `HbookJni` static callbacks for SharedPreferences persistence. Android target uses `android_logger`; `env_logger`, `dirs`, and desktop-only features are excluded from the Android build.

### Kotlin app (`app/src/main/java/com/hooman/hbook/`)

- `MainActivity.kt`: library and reader screens for reflowable books and PDFs, SAF import, WebView rendering, PDF mode, sheets (contents/pages, appearance, notes, quote cards, menu, licenses, errors with details), selection bridge, and debounced progress persistence.
- `RustCore.kt`: synchronized one-time `HbookJni.init` with `volatile` readiness flag.
- `BookLoader.kt`: resolves display names, copies the picked document into `cacheDir/books/<hash>/`, sniffs format from extension, magic bytes, and ZIP contents, routes PDFs to `PdfSupport`, opens reflowable files with `RustEpub`, and falls back to `EpubBook.open` for EPUB.
- `RustEpub.kt`: calls `nativeOpenBookIn` for any reflowable archive and reads title/author/chapters from the returned handle.
- `PdfReaderView.kt`: `PdfBook`, `PdfSupport` (validates PDFs and records page aspect ratios on a background thread), and `PdfReaderView` (lazy `PdfRenderer` rendering, LRU cache, page jump, progress callbacks, resource cleanup).
- `RustStore.kt`: JNI store facade, converts Rust mark JSON to legacy TSV, falls back to `ReaderStore` on exception/false/unavailable library.
- `HbookJni.kt`: native declarations (`nativeOpenBookIn` and the existing EPUB/store/quote functions) and `hbook_reader` SharedPreferences callbacks (`.chapter`, `.scroll`, `.marks`; TSV `Highlight`/`Note`/`Quote`).
- `EpubBook.kt`, `ReaderStore.kt`: legacy Kotlin implementations kept as runtime fallbacks; `EpubBook.open` mirrors the tolerant container/OPF/spine path resolution and encoding decoding.
- `QuoteCardRenderer.kt`: platform quote-card renderer.
- `Ui.kt`, `ThemeTokens.kt`: shared view primitives and generated design tokens.
- Other resources: `res/drawable/*`, adaptive icon in `res/mipmap-anydpi-v26/`, license notices in `assets/third_party_notices.txt`.

### Design system (`design-system/`)

`tokens.json` is the single source of truth. `build_tokens.py` generates `ThemeTokens.kt` and preview tokens and checks WCAG AA contrast for all six themes.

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
cargo doc --workspace --no-deps --document-private-items
```

Design tokens and notices:

```sh
python design-system/build_tokens.py
python design-system/build_tokens.py --check
python scripts/generate_third_party_notices.py
```

### CI workflows

- `.github/workflows/ci.yml` (push to `main`/`rust-migration`/`release/**`, pull requests): Rust host checks (including doc tests), Android APK build (4-ABI JNI via `cargo-ndk`, debug APK and unsigned release APK artifacts), Kotlin lint (`ktlintCheck`/`detekt`, currently non-blocking), and CI summary.
- `.github/workflows/release.yml` (`v*` tag push or manual dispatch): builds the 4-ABI JNI library, signs the release APK using repository secrets `HBOOK_KEYSTORE_BASE64`, `HBOOK_KEYSTORE_PASSWORD`, `HBOOK_KEY_ALIAS`, and `HBOOK_KEY_PASSWORD`, verifies it with `apksigner`, and publishes `Hbook-<tag>.apk` plus `THIRD-PARTY-NOTICES.md` and `CREDITS.md` to GitHub Releases.

### Verification status (v1.1.0)

- Host Rust: 140 tests pass (`hbook-epub` 44, `hbook-formats` 51, `hbook-jni` 14, `hbook-quote` 10, `hbook-store` 21); 6 doc tests pass; check, clippy with `-D warnings`, and docs pass.
- CI: all jobs pass; release APK verified with APK Signature Scheme v2; all 14 JNI exports present in `libhbook_jni.so` for `arm64-v8a`, `armeabi-v7a`, `x86`, and `x86_64`.
- On-device checks are still pending: TalkBack, Persian shaping/RTL, quote-card rendering, system font scale/IME/cutout handling, PDF page rendering, and EPUB rendering in the WebView.

## Known limitations

- EPUB navigation follows OPF spine order; EPUB3 nav/NCX labels are not used for chapter titles (chapter titles come from the first heading), and pagination is continuous WebView scrolling.
- DRM/encrypted MOBI/AZW/AZW3, FB2, ZIP, and PDF files are not supported.
- Advanced MOBI/KF8 layout features (custom fonts, complex fixed layouts, embedded stylesheets beyond the basic text stream) are simplified; PDF reading is page-image based and does not support text selection, notes, search, or zoom.
- Quote-card layout and rendering run in Kotlin (`QuoteCardRenderer`), not the Rust `hbook-quote` layout pass, to preserve RTL shaping, tracking, and auto-fit behavior.
- Mark timestamps are not persisted in the shared TSV format (legacy parity).
- `ktlintCheck`/`detekt` failures are reported by CI but not enforced by the summary job.

## License and credits

Hbook source code is licensed under the [MIT License](LICENSE). Third-party license texts are in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and inside the app under **More → Open source licenses**.

Development was assisted by **DeepSeek**, **OpenCode**, and **NVIDIA Nemotron**; design work used the **ui-ux-pro-max** and **taste-skill** OpenCode skills. The full list of third-party repositories, build/CI actions, Android/Kotlin components, and all 55 shipped Rust crates is in [CREDITS.md](CREDITS.md).
