package com.hooman.hbook

import android.util.Log
import java.io.File

/**
 * Rust-backed loader for reflowable books (hbook-jni).
 *
 * The archive has already been copied to the app cache by [BookLoader], with
 * its original extension preserved so the Rust format dispatcher can detect
 * EPUB, MOBI/AZW/AZW3, FB2/FBZ, plain text, and CBZ files. Produces the same
 * [EpubBook] model as the legacy Kotlin loader so the UI and reader code stay
 * format-agnostic.
 */
object RustEpub {
    private const val TAG = "HbookRustEpub"

    fun openArchive(archive: File, extractDir: File): EpubBook {
        var handle = 0L
        try {
            handle = HbookJni.nativeOpenBookIn(archive.absolutePath, extractDir.absolutePath)
            check(handle != 0L) { "Rust book parser returned an empty handle" }
            val title = HbookJni.nativeGetEpubTitle(handle).ifBlank { "Untitled" }
            val author = HbookJni.nativeGetEpubAuthor(handle)
            val count = HbookJni.nativeGetEpubChapterCount(handle)
            check(count > 0) { "This book has no readable content" }
            val chapters = ArrayList<EpubChapter>(count)
            for (i in 0 until count) {
                val chapter = HbookJni.nativeGetEpubChapter(handle, i)
                    ?: error("Missing chapter $i from Rust book parser")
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
