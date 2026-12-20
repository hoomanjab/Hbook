package com.hooman.hbook

import android.content.Context
import android.net.Uri
import android.util.Log
import java.io.File

/**
 * Rust-backed EPUB loader (hbook-jni).
 *
 * Produces the same [EpubBook] model and cache layout as the legacy Kotlin
 * loader, but extracts and parses the archive in the safe Rust core. The
 * extraction directory is the app cache (caller-owned) because Android's
 * Rust temp dir is not app-writable.
 *
 * Callers should keep `EpubBook.open` as a fallback: this throws if the native
 * library is unavailable or the archive cannot be parsed by the Rust core.
 */
object RustEpub {
    private const val TAG = "HbookRustEpub"

    @Volatile
    private var nativeReady = false

    private fun ensureNative(context: Context): Boolean {
        if (nativeReady) return true
        synchronized(this) {
            if (nativeReady) return true
            try {
                HbookJni.init(context.applicationContext)
                nativeReady = true
            } catch (t: Throwable) {
                Log.w(TAG, "Rust core unavailable", t)
            }
        }
        return nativeReady
    }

    fun open(context: Context, uri: Uri): EpubBook {
        require(ensureNative(context)) { "Rust core unavailable" }
        val root = File(
            context.cacheDir,
            "books/${uri.lastPathSegment?.hashCode() ?: System.currentTimeMillis()}"
        )
        root.deleteRecursively()
        root.mkdirs()
        val archive = File(root, "source.epub")
        context.contentResolver.openInputStream(uri).use { input ->
            requireNotNull(input) { "Cannot read selected EPUB" }
            archive.outputStream().use(input::copyTo)
        }
        val extractDir = File(root, "content")
        var handle = 0L
        try {
            handle = HbookJni.nativeOpenEpubIn(archive.absolutePath, extractDir.absolutePath)
            check(handle != 0L) { "Rust EPUB parser returned an empty handle" }
            val title = HbookJni.nativeGetEpubTitle(handle).ifBlank { "Untitled" }
            val author = HbookJni.nativeGetEpubAuthor(handle)
            val count = HbookJni.nativeGetEpubChapterCount(handle)
            check(count > 0) { "This EPUB has no readable spine items" }
            val chapters = ArrayList<EpubChapter>(count)
            for (i in 0 until count) {
                val chapter = HbookJni.nativeGetEpubChapter(handle, i)
                    ?: error("Missing chapter $i from Rust EPUB parser")
                chapters += chapter
            }
            return EpubBook(title, author, chapters)
        } finally {
            if (handle != 0L) {
                try {
                    HbookJni.nativeFreeEpub(handle)
                } catch (t: Throwable) {
                    Log.w(TAG, "nativeFreeEpub failed", t)
                }
            }
        }
    }
}
