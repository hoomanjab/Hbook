# Hbook

Native Kotlin Android EPUB reader foundation. Current implementation includes EPUB ZIP extraction with path traversal checks, OPF spine parsing, multi-chapter navigation, WebView chapter rendering with local resource base URLs, local reading-position persistence, paper themes, font-size and line-spacing controls, note/highlight storage, text-selection actions, and a generated quote-card PNG share flow.

## Build

Open in Android Studio (JDK 17, Android SDK 35) or run `gradle assembleDebug`. Github Actions builds a debug APK on pushes to `main`.

## Known limitations in this milestone

- EPUB navigation currently follows OPF spine order; EPUB3 nav/NCX labels are not yet parsed.
- Pagination is continuous WebView scrolling, not fixed-layout page turns.
- Mark records are stored locally, but highlights are not yet painted back into the XHTML after reopening.
- The quote renderer currently uses a single-line text draw per wrapped line and needs full Persian shaping/layout validation on-device.
- Custom font binaries were not bundled because the referenced ZIP attachments were not available to this build session.
- This source has not yet passed an Android Gradle build or device test; CI is configured to perform the first build.
