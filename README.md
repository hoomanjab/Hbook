# Hbook

Native Android EPUB reader built on a safe Rust core with a Kotlin UI.

## Architecture

- **Rust core** (`rust/`): `hbook-epub` (ZIP extraction, OPF spine parsing), `hbook-store` (progress and mark persistence), `hbook-quote` (quote-card layout), and `hbook-jni` (JNI bridge). Domain crates are `#![forbid(unsafe_code)]`; host tests run with `cargo test`.
- **Kotlin UI** (`app/`): edge-to-edge library and reader screens, overlay sheets (appearance, contents, notes, selection, note editor, menu, quote preview), generated quote-card PNG sharing, RTL support, and TalkBack focus handling.
- **Design system** (`design-system/`): `tokens.json` is the single source of truth; `build_tokens.py` generates `ThemeTokens.kt` and `preview/tokens.css`, verifies WCAG AA contrast for all six paper themes (Ivory, White, Night, Moss, Rose, Petrol), and drives the HTML preview harness used for reference screenshots.

## Build

Host-side Rust checks only (no Android toolchain needed):

```sh
cd rust
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo doc --workspace --no-deps --document-private-items
```

Android builds run **only in GitHub Actions** (`.github/workflows/ci.yml`), which compiles the 4-ABI JNI libraries and uploads debug and unsigned release APKs. Per `AGENTS.md`, no Android SDK/NDK/Gradle/Java toolchain is installed or run locally.

Regenerate design tokens after editing `design-system/tokens.json`:

```sh
python design-system/build_tokens.py          # regenerate
python design-system/build_tokens.py --check  # verify sync + contrast
```

## Known limitations

- On-device validation is still pending for TalkBack behavior, Persian shaping and quote-card rendering, system font scale/IME/cutout handling, and real EPUB rendering in the WebView.
- EPUB navigation follows OPF spine order; EPUB3 nav/NCX labels are not parsed yet, and pagination is continuous WebView scrolling.
- EPUB parsing now runs in the Rust core through `HbookJni` (with the legacy Kotlin loader kept as a runtime fallback); reading progress and marks still go through the legacy Kotlin `ReaderStore` until the UI is switched to the Rust store bridge (which now persists to the same `hbook_reader` SharedPreferences keys and TSV mark format).
