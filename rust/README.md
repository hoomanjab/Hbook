# Hbook Rust Workspace

Safe Rust implementation of the Hbook EPUB reader core logic, designed to be called from Android via JNI.

## Architecture

```
┌─────────────────────────────────────────────────────────────┐
│                    Android App (Kotlin)                      │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────────────┐  │
│  │   MainActivity   │  │   HbookJni    │  │   SharedPreferences   │  │
│  └──────┬────────┘  └──────┬────────┘  └──────────┬──────────┘  │
│         │                  │                       │             │
│         ▼                  ▼                       ▼             │
│  ┌─────────────────────────────────────────────────────────┐   │
│  │                   JNI Bridge (hbook-jni)                 │   │
│  └────────────────────┬────────────────────┬────────────────┘   │
│                       │                    │                     │
│         ┌─────────────┴─────────┐ ┌────────┴─────────┐          │
│         ▼                       ▼ ▼                  ▼          │
│  ┌─────────────┐         ┌─────────────┐    ┌─────────────┐   │
│  │ hbook-epub  │         │hbook-store  │    │hbook-quote  │   │
│  └─────────────┘         └─────────────┘    └─────────────┘   │
└─────────────────────────────────────────────────────────────┘
```

## Crates

| Crate | Purpose | Safety |
|-------|---------|--------|
| `hbook-epub` | EPUB parsing: ZIP extraction, OPF/spine parsing, chapter extraction | `#![forbid(unsafe_code)]` |
| `hbook-store` | Persistence abstraction: reading position, notes, highlights, quotes | `#![forbid(unsafe_code)]` |
| `hbook-quote` | Quote card text layout: wrapping, measurement, theme colors | `#![forbid(unsafe_code)]` |
| `hbook-jni` | JNI FFI bindings for Android interop | `unsafe` only at FFI boundary |

## Building

### Host (Linux/macOS/Windows)

```bash
cd rust
cargo check --workspace        # Compile check
cargo test --workspace         # Run all tests
cargo clippy --workspace       # Lint check
cargo doc --workspace          # Generate documentation
```

### Android (Cross-compilation)

Requires Android NDK and Rust targets:

```bash
# Add Android targets
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android

# Build release
cargo build --release --target aarch64-linux-android -p hbook-jni
cargo build --release --target armv7-linux-androideabi -p hbook-jni
cargo build --release --target i686-linux-android -p hbook-jni
cargo build --release --target x86_64-linux-android -p hbook-jni

# Or use the build script
./build-android.sh --release
```

Copies `libhbook_jni.so` to `../app/src/main/jniLibs/<arch>/` for Gradle.

## Testing

```bash
# Unit tests (all crates)
cargo test --workspace

# Integration tests
cargo test --test integration_tests

# With output
cargo test --workspace -- --nocapture
```

## EPUB Parsing (hbook-epub)

```rust
use hbook_epub::EpubBook;
use std::path::Path;

let book = EpubBook::open(Path::new("book.epub"))?;
println!("Title: {}", book.title);
println!("Author: {}", book.author);
println!("Chapters: {}", book.chapters.len());

for chapter in &book.chapters {
    println!("  {}: {}", chapter.id, chapter.title);
    // chapter.html contains full XHTML
    // chapter.base_url for resource resolution
}
```

**Features:**
- Path traversal protection (canonical path checks)
- EPUB 2 and 3 support
- UTF-8 and fallback encoding detection
- Automatic heading extraction (h1-h3)
- Spine-order chapter iteration

## Storage (hbook-store)

```rust
use hbook_store::{Store, MemoryStore, ReadingProgress, Mark, MarkType};

// In-memory (testing)
let store = Store::new(MemoryStore::new());

// File-based (desktop)
let store = Store::new(FileStore::new(StoreConfig::default())?);

// Android (via JNI - implemented in Kotlin)
// let store = Store::new(AndroidStore::new());

// Save progress
store.save_progress("book_key", ReadingProgress { chapter: 3, scroll_y: 150 })?;

// Save marks
store.save_mark("book_key", Mark::new(MarkType::Highlight, "Text".into(), None))?;
store.save_mark("book_key", Mark::new(MarkType::Note, "Text".into(), Some("My note".into())))?;
store.save_mark("book_key", Mark::new(MarkType::Quote, "Text".into(), None))?;

// Load
let progress = store.get_progress("book_key");
let marks = store.get_marks("book_key");
```

## Quote Layout (hbook-quote)

```rust
use hbook_quote::{QuoteLayout, QuoteTheme, QuoteConfig};

let mut layout = QuoteLayout::new(QuoteTheme::Night.to_config());
layout.wrap_text("Your quote text here. It wraps automatically.")?;

let render = layout.to_render_data();
// render.lines contains positioned text lines
// render.background_color, render.width, render.height
```

**Themes:** Ivory, White, Night, Moss, Rose, Petrol (matching Kotlin PaperTheme)

## JNI Interface (hbook-jni)

Exported functions (called from Kotlin `HbookJni`):

### EPUB
- `Java_com_hooman_hbook_HbookJni_openEpub(path) -> jlong` (handle)
- `Java_com_hooman_hbook_HbookJni_freeEpub(handle)`
- `Java_com_hooman_hbook_HbookJni_getEpubTitle(handle) -> jstring`
- `Java_com_hooman_hbook_HbookJni_getEpubAuthor(handle) -> jstring`
- `Java_com_hooman_hbook_HbookJni_getEpubChapterCount(handle) -> jint`
- `Java_com_hooman_hbook_HbookJni_getEpubChapter(handle, index) -> EpubChapter`

### Store
- `Java_com_hooman_hbook_HbookJni_saveProgress(bookKey, chapter, scrollY) -> jboolean`
- `Java_com_hooman_hbook_HbookJni_getProgress(bookKey) -> jlong` (packed)
- `Java_com_hooman_hbook_HbookJni_saveMark(bookKey, type, text, note, timestamp) -> jboolean`
- `Java_com_hooman_hbook_HbookJni_getMarks(bookKey) -> jstring` (JSON)

### Quote
- `Java_com_hooman_hbook_HbookJni_createQuoteLayout(text, themeOrdinal, width, height, fontSize, lineHeight) -> jstring` (JSON)

## CI/CD

GitHub Actions workflow (`.github/workflows/ci.yml`):

1. **Rust Host Checks** - `cargo check`, `clippy`, `test`, `doc` on ubuntu-latest
2. **Android Build** - Cross-compile for 4 architectures, build APK
3. **Kotlin Lint** - ktlint, detekt

## License

MIT OR Apache-2.0