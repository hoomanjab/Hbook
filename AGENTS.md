# Hbook Migration Rules (Strict)
- Do NOT install, download, or run Android SDK, NDK, Gradle, Java toolchains, emulators, or heavy mobile dependencies locally.
- APK builds run ONLY in GitHub Actions (CI), never on this local machine.
- Locally, restrict checks strictly to pure Rust / host-side logic (e.g. `cargo check`, `cargo test`, `cargo clippy` on host targets only — no Android cross-compile targets or SDK downloads).
- If a change requires Android packaging or APK verification, update the GitHub Actions workflow instead and let CI build it.