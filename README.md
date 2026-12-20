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

Signed release APKs are built and published to [GitHub Releases](https://github.com/hoomanjab/Hbook/releases) by `.github/workflows/release.yml` when a `v*` tag is pushed (or via manual dispatch). Signing uses the `HBOOK_KEYSTORE_BASE64`, `HBOOK_KEYSTORE_PASSWORD`, `HBOOK_KEY_ALIAS`, and `HBOOK_KEY_PASSWORD` repository secrets; without them local/CI release builds stay unsigned.

Regenerate design tokens after editing `design-system/tokens.json`:

```sh
python design-system/build_tokens.py          # regenerate
python design-system/build_tokens.py --check  # verify sync + contrast
```

## License

Hbook's own source code is licensed under the [MIT License](LICENSE). Third-party components bundled in the Android app are listed with their license texts in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and in the in-app **More → Open source licenses** sheet. Regenerate the notices after changing Rust dependencies:

```sh
python scripts/generate_third_party_notices.py
```

## Known limitations

- On-device validation is still pending for TalkBack behavior, Persian shaping and quote-card rendering, system font scale/IME/cutout handling, and real EPUB rendering in the WebView.
- EPUB navigation follows OPF spine order; EPUB3 nav/NCX labels are not parsed yet, and pagination is continuous WebView scrolling.
- Reading progress and marks use the Rust store through `HbookJni` (`RustStore`), which forwards persistence to the legacy `hbook_reader` SharedPreferences keys and TSV mark format, so data stays compatible with the Kotlin `ReaderStore` fallback. EPUB loading (`RustEpub`) similarly falls back to `EpubBook` if the native library or parser fails.
- Quote-card layout and rendering still run in Kotlin (`QuoteCardRenderer` with Android `StaticLayout`/Canvas) rather than the Rust `hbook-quote` layout pass, which only approximates platform text measurement and would regress RTL shaping, tracking, and auto-fit fidelity.
