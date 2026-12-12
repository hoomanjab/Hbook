# Hbook

A native Android EPUB reader focused on fast reading, Persian typography, and a quiet interface.

## Product scope

- EPUB reading with RTL and mixed Persian/Latin text support.
- Minimal reading screen based on the supplied interface references.
- Local notes and highlights.
- Text-selection actions: Note, Highlight, Copy, Quote.
- Integrated quote-card maker using the reader's theme palette.
- Per-book reading progress and reading appearance settings.

No dictionary, translation, AI, account system, or cloud sync is planned.

## Engineering status

This repository is the clean, independent implementation. The first milestone is the Android application shell and EPUB import/rendering pipeline. Features will be marked complete only after implementation and build verification.

## Build

Open the project in Android Studio and let Gradle sync. The project uses Kotlin and Android's native toolchain.
