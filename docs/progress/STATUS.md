# Hbook + Lexi Migration Status

> Persistent memory for the autonomous migration plan. Read this first after any context loss.
> Last updated: 2026-12-21 (Phase 0 complete)

## Ground Rules (do not violate)
- No Android SDK/NDK/Gradle/Java/Rust installs or Android builds locally. Android verification is CI-only.
- Never push to `main`, force-push, rewrite history, merge to `main`, tag, or publish a release without explicit confirmation.
- Branch flow: `develop/lexi` (integration) -> `phase-N-*` branches -> PR into `develop/lexi`; merge only when CI is green and all quality gates pass.
- Domain crates: `#![forbid(unsafe_code)]`; `unsafe` only in `rust/hbook-jni`. Never change existing JNI signatures or persistence keys unless the phase explicitly requires it.
- Every JNI export is panic-guarded, checks `exception_check`, throws Java exceptions, never unwinds across FFI; no `panic = "abort"`.
- Treat all input as untrusted (bounds, checked arithmetic, size/count/decompression caps, no unwrap/expect/indexing on file data, zip-slip-safe paths). Never copy GPL/AGPL code (e.g. readmdict, mdict-query); flag GPL/AGPL deps immediately.
- No `#[allow]`; no weakened/deleted tests; no copyrighted dictionary files or secrets committed; never commit `.opencode/`.
- Quality gates before every push: `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --all-targets`, `cargo test --workspace --doc`, `cargo doc --workspace --no-deps`; CI also runs Gradle `assembleDebug`, `lintDebug`, `assembleRelease`.
- Stop and write a question in this file if: same CI failure persists after 3 fixes; dependency needs GPL/AGPL or unclear license; work needs a real device/sample file not provided (mark BLOCKED, do independent work, continue); change alters existing JNI signatures/persistence keys/offline guarantee; destructive/irreversible/uncertain security decision.

## Branch / Release State
- `main`: `a6de102` (v1.1.0). Do not touch/push `/merge` without confirmation.
- `fix/reader-pages`: v1.1.2 work, PR #9 open against `main` (do not merge/tag/release without confirmation). CI green on `d1d68fa` (run 50800217668) and earlier `2c3267d` (run 50798643216).
- `develop/lexi`: to be created from `fix/reader-pages` after Phase 0 docs commit.
- Current phase branch: none (Phase 0 on `fix/reader-pages`).

## Phase Status
| Phase | Status | Notes |
| --- | --- | --- |
| 0 — v1.1.2 landing + Phase 0 audit | DONE (CI green; device checks UNVERIFIED) | PR #9 open, CI run 50800217668 green; report `docs/progress/PHASE-0.md` |
| 1 — Hbook hardening / reader spec reconciliation | NOT STARTED | Reconcile v1.1.2 with stricter Phase 1 requirements (fonts 20 MB/max 20, internal scheme, CSP nonce, sanitization, malicious EPUB tests, alignment/hyphenation) |
| 2 — Rust cover extraction + library UX | NOT STARTED | New JNI cover APIs only; caps; thumbnails; grid modes; favorites migration |
| 3 — Lexi module skeleton | NOT STARTED | New `lexi` Gradle module, own applicationId, arm64-v8a, no INTERNET + CI manifest guard, StarDict import, definition WebView lockdown |
| 4 — Dictionary engines | NOT STARTED | Clean-room MDX/MDD, StarDict, tabfile; reject macOS `.dictionary` and encrypted/locked; compact index; synthetic tests; real-file check BLOCKED if no samples |
| 5 — Offline bilingual TTS | NOT STARTED | `sherpa-onnx` pinned prebuilts + checksums/licenses; user-imported models; `hbook-textseg`; serialized queue; Android TTS fallback; device checks UNVERIFIED |
| 6 — Taste pass, copy, final gates | NOT STARTED | Screen audit, WebView renders 390x844 all themes, copy EN/FA/rustdoc, final gates/sizes/notices/release notes, `FINAL.md`, stop without tag/release |

## Phase 0 Real Verification (local + CI)
- Local host checks on final code: `cargo check --workspace --all-targets` exit 0; `cargo clippy --workspace --all-targets -- -D warnings` exit 0; `cargo test --workspace --all-targets` 156 passed (epub 54, formats 51, jni 17, quote 13, store 21; 0 failed; doc 6 passed separately); `cargo doc --workspace --no-deps` exit 0; `python design-system/build_tokens.py --check` exit 0 (40 themes, contrast checks pass).
- CI run 50800217668 (`fix/reader-pages` @ `d1d68fa`): Rust Host Checks pass (check, clippy, tests incl. doctests, doc) + Android APK Build pass (cargo-ndk 4 ABIs, assembleDebug, lintDebug, assembleRelease, artifact uploads) + CI Summary pass.
- License scan: 55 Rust crates in Android target tree, 56 license texts, no GPL/AGPL/LGPL in Android tree. Host metadata flagged `r-efi 7.2.0` (`MIT OR Apache-2.0 OR LGPL-2.1-or-later`) but it is not in `cargo tree -p hbook-jni --target aarch64-linux-android` (tri-license, Windows-only target dep). Notices regeneration script exits 0 and leaves tracked outputs unchanged; warning: `jni-sys-macros 0.4.1` has no license file on disk (MIT OR Apache-2.0 per metadata).
- APK sizes (bytes):
  - Release unsigned: v1.0.0 `8,562,595`; v1.1.0 `9,166,255`; v1.1.2 (CI artifact) `9,226,247` (+59,992 vs v1.1.0; +663,652 vs v1.0.0, +7.75%).
  - Debug (CI artifact): v1.1.2 `10,645,809`.
  - Per-ABI `lib/` uncompressed (v1.0.0 -> v1.1.2): arm64-v8a 1,903,480 -> 2,187,128 (+283,648); armeabi-v7a 750,984 -> 943,184 (+192,200); x86 2,068,328 -> 2,408,480 (+340,152); x86_64 2,064,040 -> 2,399,056 (+335,016). JNI `.so` arm64 969,576 -> 1,251,096; armeabi 742,992 -> 935,192; x86 1,059,836 -> 1,397,796; x86_64 1,050,032 -> 1,382,792.
- UNVERIFIED: anything requiring an Android device/emulator or manual UX inspection (see `PHASE-0.md` checklist).

## Open Questions / Blockers
- Sample real dictionaries/voice models are not present in the repo or workspace. Phase 4 real-file verification and Phase 5 on-device verification must be marked BLOCKED/UNVERIFIED unless samples appear; synthetic tests still required.
- Source of the `کوت خوان` theme name unconfirmed (non-blocking).
- Pre-existing `cargo fmt --check` drift noted; CI does not run rustfmt; no global reformat applied.

## Next Action
- Commit Phase 0 docs, push `fix/reader-pages`, confirm CI green, then create `develop/lexi` from it.
- Create `phase-1-hardening` from `develop/lexi`, implement stricter Phase 1 security/font/CSP/alignment requirements, run gates + CI, open PR into `develop/lexi`, merge when green.
