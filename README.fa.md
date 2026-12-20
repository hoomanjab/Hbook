# Hbook

[English](README.md) | [فارسی](README.fa.md)

خوانندهٔ کتاب الکترونیک اندروید با هستهٔ Rust امن، پل JNI و رابط کاربری Kotlin. فایل‌های محلی EPUB، PDF، MOBI/AZW/AZW3/PRC، FB2/FBZ، TXT/Markdown و CBZ را می‌خواند.

| | |
| --- | --- |
| بسته | `com.hooman.hbook` |
| نسخه | `1.1.0` (`versionCode` 4) |
| SDK | minSdk 26، targetSdk 35، compileSdk 35 |
| انتشار | [v1.1.0 — Hbook-v1.1.0.apk](https://github.com/hoomanjab/Hbook/releases/tag/v1.1.0) (امضاشده) |
| مجوز | [MIT](LICENSE) |

## امکانات

- ورود فایل محلی از طریق انتخابگر اسناد سیستم (SAF) با مجوز خواندن برای EPUB، PDF، MOBI/AZW/AZW3/PRC، FB2/FBZ، TXT/Markdown و آرشیو کمیک CBZ.
- تجزیهٔ مقاوم EPUB 2/3 در Rust: پاک‌سازی XML (اعلان XML، DOCTYPE و entityهای HTML)، رمزگشایی BOM و کدگذاری اعلام‌شده، حل مسیر بدون حساسیت به بزرگی/کوچکی حروف و با percent-decoding، پشتیبانی چند rootfile، جست‌وجوی جایگزین OPF وقتی `META-INF/container.xml` ناقص یا ناموجود است، رد کردن spine itemهای ناخوانا و استخراج امن ZIP.
- هستهٔ چندقالبی Rust (`hbook-formats`) برای MOBI/AZW/AZW3/PRC بدون DRM (رمزگشایی PalmDOC، متادیتای EXTH، تصاویر داخلی)، FB2/FBZ (متادیتا، بخش‌ها و تصاویر binary)، متن ساده/Markdown (تشخیص کدگذاری و فصل‌بندی بر اساس سرفصل) و CBZ (مرتب‌سازی طبیعی صفحات).
- خواندن PDF با `android.graphics.pdf.PdfRenderer` پلتفرم (بدون وابستگی اضافه): صفحات با اسکرول عمودی و رندر تنبل روی رشتهٔ پس‌زمینه، کش LRU برای bitmap، شیت پرش به صفحه، قاب صفحات هماهنگ با تم و ذخیرهٔ پیشرفت صفحه/offset.
- کتاب‌های قابل‌بازچینش در WebView تمام‌صفحه رندر می‌شوند؛ فصل‌ها در کش برنامه استخراج و با آدرس‌های پایه `file:///` بارگذاری می‌شوند.
- شش تم کاغذی (Ivory، White، Night، Moss، Rose، Petrol)، کنترل اندازهٔ قلم و ارتفاع خط، ذخیرهٔ تم انتخابی، پشتیبانی RTL.
- اقدام‌های انتخاب متن برای کتاب‌های قابل‌بازچینش: هایلایت، یادداشت، نقل‌قول، کپی؛ شیت یادداشت‌ها و هایلایت‌ها؛ ساخت و اشتراک تصویر کارت نقل‌قول.
- ذخیرهٔ پیشرفت مطالعه و نشان‌ها از طریق store راست و JNI در کلیدهای SharedPreferences قدیمی `hbook_reader` و قالب TSV، سازگار با fallback کاتلین.
- fallback کاتلین برای بارگذاری EPUB (`EpubBook`) و ذخیره‌سازی (`ReaderStore`)؛ مسیر Rust اصلی است و در هر خطا به کاتلین برمی‌گردد. fallback کاتلین EPUB نیز همان حل مقاوم container/OPF/spine و رمزگشایی کدگذاری را دارد.
- ذخیرهٔ پیشرفت اسکرول با debounce (۳۰۰ میلی‌ثانیه پس از توقف اسکرول و flush در `onPause` و خروج از خواننده).
- آیکون adaptive با نسخهٔ monochrome و صفحهٔ مجوزهای متن‌باز داخل برنامه.

## معماری

### هستهٔ Rust (`rust/`)

همهٔ کریت‌های دامنه `#![forbid(unsafe_code)]` دارند.

- `hbook-epub`: استخراج ZIP (stored/deflate)، تجزیهٔ مقاوم `container.xml`/OPF/manifest/spine، استخراج فصل‌ها در پوشهٔ داده‌شده، آدرس‌های پایه `file:///` و نگهداری پوشهٔ استخراج. API عمومی: `EpubBook::open`، `EpubBook::open_in` و `EpubBook::from_chapters`.
- `hbook-formats`: تشخیص قالب (ابتدا magic bytes و سپس پسوند)، MOBI/AZW/AZW3/PRC (PalmDB/PalmDOC با متادیتای EXTH و استخراج تصاویر)، FB2/FBZ (پاک‌سازی XML، متادیتا، بخش‌ها و تصاویر binary)، متن ساده/Markdown (BOM/UTF-16/کدگذاری‌های قدیمی، تشخیص سرفصل و بخش‌بندی فصل) و CBZ (استخراج امن ZIP و مرتب‌سازی طبیعی صفحات). خروجی یک `ParsedBook` مستقل از قالب با `base_dir` برای هر فصل است.
- `hbook-store`: مدل‌های پیشرفت و نشان (`Mark`، `MarkType`، `ReadingProgress`)، `AndroidStore` با `AndroidStoreBridge` اختیاری و fallback حافظه‌ای، `FileStore` دسکتاپ، سریال‌سازی JSON و تست‌های سازگاری TSV.
- `hbook-quote`: شکستن خط، برش، اندازه‌گیری و چیدمان کارت نقل‌قول. رندر کارت نقل‌قول در اندروید از `StaticLayout`/Canvas کاتلین استفاده می‌کند تا شکل‌دهی RTL، tracking و auto-fit دقیق بماند.
- `hbook-jni`: کتابخانهٔ `cdylib` با ۱۴ تابع JNI panic-safe. `nativeOpenBookIn` بر اساس قالب تشخیص‌داده‌شده مسیر را تعیین می‌کند: EPUB از `hbook-epub`؛ MOBI/AZW/AZW3/PRC، FB2/FBZ، TXT/MD و CBZ از `hbook-formats` که به همان handle نوع `EpubBook` برای `nativeGetEpub*`/`nativeFreeEpub` تبدیل می‌شود؛ PDF در اینجا رد می‌شود و در کاتلین رندر می‌شود. `KotlinStoreBridge` برای ذخیره‌سازی، متدهای استاتیک `HbookJni` را صدا می‌زند. در اندروید `android_logger` استفاده می‌شود و `env_logger`، `dirs` و وابستگی‌های فقط دسکتاپ از بیلد اندروید حذف شده‌اند.

### اپ کاتلین (`app/src/main/java/com/hooman/hbook/`)

- `MainActivity.kt`: صفحه‌های کتابخانه و خواننده برای کتاب‌های قابل‌بازچینش و PDF، ورود SAF، رندر WebView، حالت PDF، شیت‌ها (فهرست/صفحات، ظاهر، یادداشت‌ها، کارت نقل‌قول، منو، مجوزها و خطا با جزئیات)، پل انتخاب متن و ذخیرهٔ debounce شدهٔ پیشرفت.
- `RustCore.kt`: راه‌اندازی یک‌باره و thread-safe کتابخانهٔ native با پرچم `volatile`.
- `BookLoader.kt`: خواندن نام نمایشی، کپی سند انتخاب‌شده در `cacheDir/books/<hash>/`، تشخیص قالب از پسوند، magic bytes و محتوای ZIP، هدایت PDF به `PdfSupport`، باز کردن کتاب‌های قابل‌بازچینش با `RustEpub` و fallback به `EpubBook.open` برای EPUB.
- `RustEpub.kt`: فراخوانی `nativeOpenBookIn` برای هر آرشیو قابل‌بازچینش و خواندن عنوان/نویسنده/فصل‌ها از handle برگشتی.
- `PdfReaderView.kt`: `PdfBook`، `PdfSupport` (اعتبارسنجی PDF و ثبت نسبت ابعاد صفحات روی رشتهٔ پس‌زمینه) و `PdfReaderView` (رندر تنبل `PdfRenderer`، کش LRU، پرش به صفحه، callback پیشرفت و آزادسازی منابع).
- `RustStore.kt`: پوشش store روی JNI، تبدیل JSON نشان‌های Rust به TSV قدیمی و fallback به `ReaderStore` در صورت خطا/false/نبود کتابخانه.
- `HbookJni.kt`: اعلان‌های native (`nativeOpenBookIn` و توابع قبلی EPUB/store/quote) و callbackهای SharedPreferences با نام `hbook_reader` (کلیدهای `.chapter`، `.scroll`، `.marks`؛ قالب TSV با `Highlight`/`Note`/`Quote`).
- `EpubBook.kt` و `ReaderStore.kt`: پیاده‌سازی‌های قدیمی کاتلین که به‌عنوان fallback حفظ شده‌اند؛ `EpubBook.open` نیز همان حل مقاوم container/OPF/spine و رمزگشایی کدگذاری را دارد.
- `QuoteCardRenderer.kt`: رندر پلتفرمی کارت نقل‌قول.
- `Ui.kt` و `ThemeTokens.kt`: اجزای مشترک رابط کاربری و توکن‌های تولیدشدهٔ طراحی.
- منابع دیگر: `res/drawable/*`، آیکون adaptive در `res/mipmap-anydpi-v26/` و متون مجوز در `assets/third_party_notices.txt`.

### سیستم طراحی (`design-system/`)

`tokens.json` تنها منبع حقیقت است. `build_tokens.py` فایل‌های `ThemeTokens.kt` و توکن‌های پیش‌نمایش را می‌سازد و کنتراست WCAG AA را برای هر شش تم بررسی می‌کند.

### اسکریپت‌ها

`scripts/generate_third_party_notices.py` گراف وابستگی‌های Rust در اندروید را با `cargo tree --target aarch64-linux-android` حل می‌کند، فایل‌های مجوز را جمع می‌کند و `THIRD-PARTY-NOTICES.md`، `app/src/main/assets/third_party_notices.txt` و جدول کریت‌های Rust در `CREDITS.md` را بازتولید می‌کند.

## ساخت و بررسی

طبق `AGENTS.md`، ابزارهای Android SDK/NDK/Gradle/Java هرگز روی سیستم محلی نصب یا اجرا نمی‌شوند. بیلد و امضای اندروید فقط در GitHub Actions انجام می‌شود.

بررسی‌های host فقط برای Rust:

```sh
cd rust
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo doc --workspace --no-deps --document-private-items
```

توکن‌های طراحی و مجوزها:

```sh
python design-system/build_tokens.py
python design-system/build_tokens.py --check
python scripts/generate_third_party_notices.py
```

### ورک‌فلوهای CI

- `.github/workflows/ci.yml` (push به `main`/`rust-migration`/`release/**` و pull requestها): بررسی‌های host راست (شامل doc test)، بیلد APK اندروید (کتابخانهٔ JNI چهار ABI با `cargo-ndk`، خروجی APK دیباگ و release بدون امضا)، lint کاتلین (`ktlintCheck`/`detekt`، فعلاً غیرمسدودکننده) و خلاصهٔ CI.
- `.github/workflows/release.yml` (تگ `v*` یا اجرای دستی): بیلد کتابخانهٔ JNI چهار ABI، امضای APK با secretهای `HBOOK_KEYSTORE_BASE64`، `HBOOK_KEYSTORE_PASSWORD`، `HBOOK_KEY_ALIAS` و `HBOOK_KEY_PASSWORD`، تأیید با `apksigner` و انتشار `Hbook-<tag>.apk` به‌همراه `THIRD-PARTY-NOTICES.md` و `CREDITS.md` در GitHub Releases.

### وضعیت بررسی (نسخهٔ v1.1.0)

- تست‌های host راست: ۱۴۰ تست موفق (`hbook-epub` ۴۴، `hbook-formats` ۵۱، `hbook-jni` ۱۴، `hbook-quote` ۱۰، `hbook-store` ۲۱)؛ ۶ doc test موفق؛ check، clippy با `-D warnings` و doc موفق.
- CI: همهٔ jobها موفق؛ APK امضاشده با APK Signature Scheme v2 تأیید شد؛ هر ۱۴ خروجی JNI در `libhbook_jni.so` برای `arm64-v8a`، `armeabi-v7a`، `x86` و `x86_64` موجود است.
- تست روی دستگاه واقعی هنوز انجام نشده: TalkBack، شکل‌دهی فارسی/RTL، رندر کارت نقل‌قول، اندازهٔ قلم/IME/cutout سیستم، رندر صفحه‌های PDF و رندر EPUB در WebView.

## محدودیت‌های شناخته‌شده

- ناوبری EPUB از ترتیب spine در OPF پیروی می‌کند؛ از برچسب‌های nav/NCX در EPUB3 برای عنوان فصل استفاده نمی‌شود (عنوان از اولین سرفصل استخراج می‌شود) و صفحه‌بندی به‌صورت اسکرول پیوستهٔ WebView است.
- فایل‌های MOBI/AZW/AZW3، FB2، ZIP و PDF دارای DRM/رمزگذاری پشتیبانی نمی‌شوند.
- قابلیت‌های پیشرفتهٔ چیدمان MOBI/KF8 (فونت‌های سفارشی، چیدمان ثابت پیچیده، استایل‌شیت‌های فراتر از جریان متن پایه) ساده‌سازی می‌شوند؛ خواندن PDF مبتنی بر تصویر صفحه است و انتخاب متن، یادداشت، جست‌وجو یا بزرگ‌نمایی ندارد.
- چیدمان و رندر کارت نقل‌قول در کاتلین (`QuoteCardRenderer`) انجام می‌شود، نه در مسیر چیدمان `hbook-quote` راست، تا شکل‌دهی RTL، tracking و auto-fit حفظ شود.
- timestamp نشان‌ها در قالب مشترک TSV ذخیره نمی‌شود (سازگاری با نسخهٔ قدیمی).
- خطاهای `ktlintCheck`/`detekt` در CI گزارش می‌شوند اما job خلاصه آن‌ها را مسدودکننده در نظر نمی‌گیرد.

## مجوز و اعتبارها

کد Hbook تحت [مجوز MIT](LICENSE) منتشر شده است. متن مجوزهای شخص ثالث در [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) و داخل برنامه در مسیر **More → Open source licenses** موجود است.

در توسعهٔ این پروژه از **DeepSeek**، **OpenCode** و **NVIDIA Nemotron** (انویدیا نِماترون) کمک گرفته شده است؛ کار طراحی نیز از اسکیل‌های OpenCode با نام‌های **ui-ux-pro-max** و **taste-skill** بهره برده است. فهرست کامل مخزن‌های شخص ثالث، اکشن‌های ساخت/CI، اجزای Android/Kotlin و هر ۵۵ کریت Rust موجود در بیلد اندروید در [CREDITS.md](CREDITS.md) آمده است.
