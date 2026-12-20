# Credits

Hbook is developed and maintained by [hoomanjab](https://github.com/hoomanjab).

## AI assistance

- **DeepSeek** — model assistance for architecture, migration, implementation, and review. https://www.deepseek.com · https://github.com/deepseek-ai
- **OpenCode** — coding agent runtime used to plan, edit, verify, and ship the repository. https://opencode.ai · https://github.com/anomalyco/opencode
- **NVIDIA Nemotron** — model assistance for architecture, migration, implementation, and review. https://github.com/NVIDIA-NeMo/Nemotron

## Design tooling

Used as local OpenCode design skills during the UI/UX redesign; no skill code or assets are bundled in the APK.

| Skill | Repository | License |
| --- | --- | --- |
| ui-ux-pro-max | https://github.com/nextlevelbuilder/ui-ux-pro-max-skill | MIT |
| taste-skill | https://github.com/Leonxlnx/taste-skill | MIT |

- **ui-ux-pro-max** — UI/UX guidance, design-system tokens, typography/palette checks, accessibility review.
- **taste-skill** — visual direction, component critique, front-end quality checks.

## Android and Kotlin runtime components

| Component | License | Repository |
| --- | --- | --- |
| AndroidX (core-ktx, appcompat, and transitive artifacts) | Apache-2.0 | https://github.com/androidx/androidx |
| Kotlin standard library | Apache-2.0 | https://github.com/JetBrains/kotlin |
| Material Components for Android | Apache-2.0 | https://github.com/material-components/material-components-android |

## Build and CI tooling

| Tool / Action | Repository |
| --- | --- |
| Rust toolchain | https://github.com/rust-lang/rust |
| cargo-ndk | https://github.com/bbqsrc/cargo-ndk |
| Gradle | https://github.com/gradle/gradle |
| actions/checkout | https://github.com/actions/checkout |
| actions/setup-java | https://github.com/actions/setup-java |
| actions/cache | https://github.com/actions/cache |
| actions/upload-artifact | https://github.com/actions/upload-artifact |
| android-actions/setup-android | https://github.com/android-actions/setup-android |
| gradle/actions | https://github.com/gradle/actions |
| dtolnay/rust-toolchain | https://github.com/dtolnay/rust-toolchain |

<!-- BEGIN RUST CRATE TABLE -->
## Rust crates bundled in `libhbook_jni.so` (Android)

The 55 crates below are compiled into the Android JNI library. License texts are in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and `app/src/main/assets/third_party_notices.txt`.

| Crate | Version | License | Repository |
| --- | --- | --- | --- |
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 | https://github.com/oyvindln/adler2 |
| android_log-sys | 0.3.2 | MIT OR Apache-2.0 | https://github.com/rust-mobile/android_log-sys-rs |
| android_logger | 0.15.1 | MIT OR Apache-2.0 | https://github.com/rust-mobile/android_logger-rs |
| android_system_properties | 0.1.7 | MIT OR Apache-2.0 | https://github.com/nical/android_system_properties |
| bitflags | 2.13.2 | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags |
| byteorder | 1.5.1 | Unlicense OR MIT | https://github.com/BurntSushi/byteorder |
| bytes | 1.12.2 | MIT | https://github.com/tokio-rs/bytes |
| cesu8 | 1.1.0 | Apache-2.0/MIT | https://github.com/emk/cesu8-rs |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 | https://github.com/rust-lang/cfg-if |
| chrono | 0.4.46 | MIT OR Apache-2.0 | https://github.com/chronotope/chrono |
| combine | 4.6.10 | MIT | https://github.com/Marwes/combine |
| crc32fast | 1.5.6 | MIT OR Apache-2.0 | https://github.com/srijs/rust-crc32fast |
| encoding_rs | 0.8.44 | (Apache-2.0 OR MIT) AND BSD-3-Clause | https://github.com/hsivonen/encoding_rs |
| env_filter | 0.1.4 | MIT OR Apache-2.0 | https://github.com/rust-cli/env_logger |
| errno | 0.3.15 | MIT OR Apache-2.0 | https://github.com/lambda-fairy/rust-errno |
| fastrand | 2.5.0 | Apache-2.0 OR MIT | https://github.com/smol-rs/fastrand |
| flate2 | 1.1.11 | MIT OR Apache-2.0 | https://github.com/rust-lang/flate2-rs |
| getrandom | 0.4.4 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| iana-time-zone | 0.1.65 | MIT OR Apache-2.0 | https://github.com/strawlab/iana-time-zone |
| itoa | 1.0.19 | MIT OR Apache-2.0 | https://github.com/dtolnay/itoa |
| jni | 0.21.1 | MIT/Apache-2.0 | https://github.com/jni-rs/jni-rs |
| jni-sys | 0.3.1 | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-sys |
| jni-sys | 0.4.1 | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-sys |
| jni-sys-macros | 0.4.1 | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-sys |
| libc | 0.2.191 | MIT OR Apache-2.0 | https://github.com/rust-lang/libc |
| linux-raw-sys | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/sunfishcode/linux-raw-sys |
| log | 0.4.35 | MIT OR Apache-2.0 | https://github.com/rust-lang/log |
| memchr | 2.8.4 | Unlicense OR MIT | https://github.com/BurntSushi/memchr |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| multiversion_no_op | 1.0.0 | Apache-2.0 OR MIT | https://github.com/hsivonen/multiversion_no_op |
| num-traits | 0.2.19 | MIT OR Apache-2.0 | https://github.com/rust-num/num-traits |
| once_cell | 1.21.4 | MIT OR Apache-2.0 | https://github.com/matklad/once_cell |
| percent-encoding | 2.3.2 | MIT OR Apache-2.0 | https://github.com/servo/rust-url/ |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 |
| quote | 1.0.47 | MIT OR Apache-2.0 | https://github.com/dtolnay/quote |
| rustix | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/rustix |
| scopeguard | 1.2.0 | MIT OR Apache-2.0 | https://github.com/bluss/scopeguard |
| serde | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_core | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_derive | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | https://github.com/serde-rs/json |
| simd-adler32 | 0.3.10 | MIT | https://github.com/mcountryman/simd-adler32 |
| simdutf8 | 0.1.5 | MIT OR Apache-2.0 | https://github.com/rusticstuff/simdutf8 |
| syn | 2.0.119 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| syn | 3.0.10 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| tempfile | 3.27.0 | MIT OR Apache-2.0 | https://github.com/Stebalien/tempfile |
| textwrap | 0.16.4 | MIT | https://github.com/mgeisler/textwrap |
| thiserror | 1.0.69 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| thiserror-impl | 1.0.69 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident |
| unicode-width | 0.2.3 | MIT OR Apache-2.0 | https://github.com/unicode-rs/unicode-width |
| xml-rs | 0.8.29 | MIT | https://github.com/kornelski/xml-rs |
| xmltree | 0.10.3 | MIT | https://github.com/eminence/xmltree-rs |
| zip | 0.6.6 | MIT | https://github.com/zip-rs/zip.git |
| zmij | 1.0.23 | MIT | https://github.com/dtolnay/zmij |
<!-- END RUST CRATE TABLE -->

## License texts

- [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) — complete third-party notices with full license texts.
- `app/src/main/assets/third_party_notices.txt` — the same notices bundled and shown in the app under **More → Open source licenses**.
- [LICENSE](LICENSE) — Hbook's own MIT license.
