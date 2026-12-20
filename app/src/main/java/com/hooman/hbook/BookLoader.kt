package com.hooman.hbook

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Log
import java.io.File
import java.util.Locale
import java.util.zip.ZipFile

sealed class LoadedBook {
    data class Reflowable(val book: EpubBook, val format: String) : LoadedBook()
    data class Pdf(val book: PdfBook) : LoadedBook()
}

/**
 * Copies a picked document into the app cache, detects its format, and opens
 * it with the Rust core or the platform PDF renderer.
 *
 * Supported inputs:
 * - EPUB (`.epub`) with Kotlin `EpubBook` fallback
 * - MOBI / AZW / AZW3 / PRC / PDB (`.mobi`, `.azw`, `.azw3`, `.prc`, `.pdb`)
 * - FictionBook (`.fb2`, `.fbz`)
 * - Plain text and Markdown (`.txt`, `.text`, `.md`, `.markdown`)
 * - Comic archives (`.cbz`, and image-only `.zip`)
 * - PDF (`.pdf`) via `android.graphics.pdf.PdfRenderer`
 */
object BookLoader {
    private const val TAG = "HbookBookLoader"

    private val KNOWN_EXTENSIONS = setOf(
        "epub", "mobi", "azw", "azw3", "prc", "pdb", "fb2", "fbz",
        "txt", "text", "md", "markdown", "cbz", "zip", "pdf"
    )

    fun displayName(context: Context, uri: Uri): String {
        var found: String? = null
        runCatching {
            context.contentResolver.query(
                uri,
                arrayOf(OpenableColumns.DISPLAY_NAME),
                null,
                null,
                null
            )?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (index >= 0) {
                        val value = cursor.getString(index)
                        if (!value.isNullOrBlank()) found = value
                    }
                }
            }
        }
        return found
            ?: uri.lastPathSegment?.substringAfterLast('/')?.substringAfterLast('\\')
            ?: "book"
    }

    fun open(context: Context, uri: Uri): LoadedBook {
        val name = displayName(context, uri)
        val requestedExt = extensionOf(name)
        val root = File(
            context.cacheDir,
            "books/${uri.lastPathSegment?.hashCode() ?: System.currentTimeMillis()}"
        )
        root.deleteRecursively()
        root.mkdirs()
        val copyName = if (requestedExt.isNotEmpty()) "source.$requestedExt" else "source.bin"
        val archive = File(root, copyName)
        context.contentResolver.openInputStream(uri).use { input ->
            requireNotNull(input) { "Cannot read selected file" }
            archive.outputStream().use(input::copyTo)
        }

        val ext = when {
            requestedExt.isNotEmpty() -> requestedExt
            else -> sniffExtension(archive)
        }
        if (ext == "pdf" || hasPdfHeader(archive)) {
            val pdf = PdfSupport.inspect(archive, name)
            return LoadedBook.Pdf(pdf)
        }

        val rustExt = if (ext == "zip") {
            zipKind(archive)
        } else if (ext in KNOWN_EXTENSIONS) {
            ext
        } else {
            sniffExtension(archive).ifEmpty { ext }
        }
        val rustArchive = if (rustExt.isNotEmpty() && rustExt != archive.extension) {
            val renamed = File(archive.parentFile, "source.$rustExt")
            if (archive.renameTo(renamed)) renamed else archive
        } else {
            archive
        }

        val tryRust = runCatching {
            check(RustCore.ensure(context)) { "Rust core unavailable" }
            RustEpub.openArchive(rustArchive, File(root, "content"))
        }
        val book = tryRust.getOrElse { error ->
            val looksLikeEpub = rustExt == "epub" || (rustExt.isEmpty() && isEpubZip(rustArchive))
            if (looksLikeEpub) {
                Log.w(TAG, "Rust loader failed; using Kotlin EPUB loader", error)
                EpubBook.open(context, uri)
            } else {
                throw error
            }
        }
        return LoadedBook.Reflowable(book, formatLabel(rustExt))
    }

    private fun extensionOf(name: String): String {
        val clean = name.substringBefore('?').substringBefore('#')
        val ext = clean.substringAfterLast('.', "").trim().lowercase(Locale.ROOT)
        if (ext.isEmpty() || ext == clean.lowercase(Locale.ROOT)) return ""
        return if (ext in KNOWN_EXTENSIONS) ext else {
            // Keep unknown extensions so the Rust detector can still sniff the
            // magic bytes, but avoid path-like garbage from display names.
            if (ext.length in 1..8 && ext.all { it.isLetterOrDigit() }) ext else ""
        }
    }

    private fun formatLabel(ext: String): String = when (ext) {
        "epub" -> "EPUB"
        "mobi" -> "MOBI"
        "azw" -> "AZW"
        "azw3" -> "AZW3"
        "prc", "pdb" -> "MOBI"
        "fb2" -> "FB2"
        "fbz" -> "FBZ"
        "txt", "text" -> "TXT"
        "md", "markdown" -> "TXT"
        "cbz" -> "CBZ"
        else -> ext.uppercase(Locale.ROOT).ifBlank { "BOOK" }
    }

    private fun hasPdfHeader(file: File): Boolean {
        val head = ByteArray(1024)
        val count = runCatching { file.inputStream().use { it.read(head) } }.getOrDefault(0)
        if (count < 5) return false
        val text = String(head, 0, count, Charsets.ISO_8859_1)
        return text.contains("%PDF-")
    }

    private fun sniffExtension(file: File): String {
        val head = ByteArray(1024)
        val count = runCatching { file.inputStream().use { it.read(head) } }.getOrDefault(0)
        if (count <= 0) return ""
        if (hasPdfHeader(file)) return "pdf"
        if (count >= 4 && head[0] == 0x50.toByte() && head[1] == 0x4B.toByte()) {
            return zipKind(file)
        }
        if (count >= 68 && String(head, 60, 8, Charsets.ISO_8859_1) == "BOOKMOBI") return "mobi"
        val textHead = String(head, 0, minOf(count, 512), Charsets.ISO_8859_1)
        if (textHead.contains("<FictionBook", ignoreCase = true)) return "fb2"
        if (textHead.contains("FictionBook", ignoreCase = true) && file.extension == "fbz") return "fbz"
        return ""
    }

    private fun zipKind(file: File): String {
        if (!file.isFile) return "cbz"
        return runCatching {
            ZipFile(file).use { zip ->
                var looksEpub = false
                var hasFb2 = false
                zip.entries().asSequence().forEach { entry ->
                    if (!entry.isDirectory) {
                        val entryName = entry.name
                        if (entryName == "mimetype" || entryName.endsWith(".opf", ignoreCase = true)) {
                            looksEpub = true
                        }
                        if (entryName.endsWith(".fb2", ignoreCase = true)) {
                            hasFb2 = true
                        }
                    }
                }
                when {
                    looksEpub -> "epub"
                    hasFb2 -> "fbz"
                    else -> "cbz"
                }
            }
        }.getOrDefault("cbz")
    }

    private fun isEpubZip(file: File): Boolean = zipKind(file) == "epub"
}
