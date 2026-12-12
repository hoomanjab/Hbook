package com.offlinereader.fast.parser

import android.util.Base64
import android.util.Xml
import org.xmlpull.v1.XmlPullParser
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.util.zip.ZipInputStream

data class TocItem(val title: String, val chapterIndex: Int, val path: String)
data class ParsedBook(val title: String, val author: String, val coverPath: String?, val chapters: List<File>, val toc: List<TocItem>)

object BookParsers {

    fun parseEpub(epubFile: File, outDir: File): ParsedBook {
        if (!outDir.exists()) outDir.mkdirs()
        unzipSafely(epubFile, outDir)

        val container = File(outDir, "META-INF/container.xml")
        val opfRel = if (container.exists()) parseContainer(container) else null
        val opfPath = opfRel ?: outDir.walkTopDown().firstOrNull { it.extension.equals("opf", true) }?.relativeTo(outDir)?.path
            ?: return ParsedBook(epubFile.nameWithoutExtension, "ناشناس", null, emptyList(), emptyList())

        val opfFile = File(outDir, opfPath)
        val opfDir = opfFile.parentFile ?: outDir

        var title = epubFile.nameWithoutExtension
        var author = "ناشناس"
        var coverId: String? = null
        var ncxHref: String? = null
        var navHref: String? = null
        val manifest = mutableMapOf<String, String>()
        val spine = mutableListOf<String>()

        FileInputStream(opfFile).use { fis ->
            val p = Xml.newPullParser()
            p.setFeature(XmlPullParser.FEATURE_PROCESS_NAMESPACES, false)
            p.setInput(fis, "UTF-8")
            var ev = p.eventType
            while (ev != XmlPullParser.END_DOCUMENT) {
                if (ev == XmlPullParser.START_TAG) {
                    when (p.name.substringAfterLast(':')) {
                        "title" -> title = p.nextText().trim().ifEmpty { title }
                        "creator" -> author = p.nextText().trim().ifEmpty { author }
                        "meta" -> if (p.getAttributeValue(null, "name") == "cover") coverId = p.getAttributeValue(null, "content")
                        "item" -> {
                            val id = p.getAttributeValue(null, "id")
                            val href = p.getAttributeValue(null, "href")
                            val mt = p.getAttributeValue(null, "media-type")
                            val props = p.getAttributeValue(null, "properties") ?: ""
                            if (id != null && href != null) {
                                manifest[id] = href
                                if (mt == "application/x-dtbncx+xml") ncxHref = href
                                if (props.contains("nav")) navHref = href
                            }
                        }
                        "itemref" -> p.getAttributeValue(null, "idref")?.let { spine.add(it) }
                    }
                }
                ev = p.next()
            }
        }

        val cover = coverId?.let { manifest[it] }?.let { File(opfDir, it).takeIf { f -> f.exists() }?.absolutePath }
        val chapters = spine.mapNotNull { manifest[it]?.let { h -> File(opfDir, h).takeIf { f -> f.exists() } } }
        val idxMap = chapters.mapIndexed { i, f -> f.canonicalPath to i }.toMap()

        val toc = when {
            ncxHref != null && File(opfDir, ncxHref!!).exists() -> parseNcx(File(opfDir, ncxHref!!), idxMap)
            navHref != null && File(opfDir, navHref!!).exists() -> parseNav(File(opfDir, navHref!!), idxMap)
            else -> emptyList()
        }.ifEmpty { chapters.mapIndexed { i, f -> TocItem("فصل ${i + 1}", i, f.absolutePath) } }

        return ParsedBook(title, author, cover, chapters, toc)
    }

    fun parseFb2(fb2File: File, outDir: File): ParsedBook {
        if (!outDir.exists()) outDir.mkdirs()
        val text = fb2File.readText(Charsets.UTF_8)
        val title = Regex("<book-title>(.*?)</book-title>", RegexOption.DOT_MATCHES_ALL).find(text)?.groupValues?.get(1)?.trim()
            ?: fb2File.nameWithoutExtension
        val fn = Regex("<first-name>(.*?)</first-name>").find(text)?.groupValues?.get(1)?.trim() ?: ""
        val ln = Regex("<last-name>(.*?)</last-name>").find(text)?.groupValues?.get(1)?.trim() ?: ""
        val author = "$fn $ln".trim().ifEmpty { "ناشناس" }

        var coverPath: String? = null
        val binRegex = Regex("<binary[^>]*>(.*?)</binary>", RegexOption.DOT_MATCHES_ALL)
        binRegex.find(text)?.let { m ->
            runCatching {
                val bytes = Base64.decode(m.groupValues[1].replace("\\s".toRegex(), ""), Base64.DEFAULT)
                val cFile = File(outDir, "cover.jpg")
                cFile.writeBytes(bytes)
                coverPath = cFile.absolutePath
            }
        }

        val chapters = mutableListOf<File>()
        val toc = mutableListOf<TocItem>()
        val secs = Regex("<section>(.*?)</section>", RegexOption.DOT_MATCHES_ALL).findAll(text).toList()
        if (secs.isEmpty()) {
            val f = File(outDir, "ch_0.html").apply { writeText(text) }
            chapters.add(f)
            toc.add(TocItem(title, 0, f.absolutePath))
        } else {
            secs.forEachIndexed { idx, m ->
                val html = m.groupValues[1]
                    .replace("<title>", "<h2>").replace("</title>", "</h2>")
                    .replace("<emphasis>", "<em>").replace("</emphasis>", "</em>")
                    .replace("<empty-line/>", "<br/>")
                val secTitle = Regex("<h2>(.*?)</h2>", RegexOption.DOT_MATCHES_ALL)
                    .find(html)?.groupValues?.get(1)?.replace(Regex("<[^>]+>"), "")?.trim()?.ifEmpty { "بخش ${idx + 1}" }
                    ?: "بخش ${idx + 1}"
                val f = File(outDir, "ch_$idx.html").apply { writeText(html) }
                chapters.add(f)
                toc.add(TocItem(secTitle, idx, f.absolutePath))
            }
        }
        return ParsedBook(title, author, coverPath, chapters, toc)
    }

    fun parseCbz(cbzFile: File, outDir: File): List<File> {
        if (!outDir.exists()) outDir.mkdirs()
        unzipSafely(cbzFile, outDir)
        val exts = setOf("jpg", "jpeg", "png", "webp", "gif", "bmp")
        return outDir.walkTopDown().filter { it.isFile && it.extension.lowercase() in exts }.sortedBy { it.name.lowercase() }.toList()
    }

    fun markdownToHtml(md: String): String {
        val sb = StringBuilder()
        var inCode = false
        for (raw in md.lines()) {
            val line = raw.trimEnd()
            if (line.startsWith("```")) {
                sb.append(if (!inCode) "<pre><code>" else "</code></pre>")
                inCode = !inCode
                continue
            }
            if (inCode) { sb.append(escapeHtml(line)).append("\n"); continue }
            when {
                line.startsWith("### ") -> sb.append("<h3>").append(inlineMd(line.drop(4))).append("</h3>")
                line.startsWith("## ") -> sb.append("<h2>").append(inlineMd(line.drop(3))).append("</h2>")
                line.startsWith("# ") -> sb.append("<h1>").append(inlineMd(line.drop(2))).append("</h1>")
                line.startsWith("> ") -> sb.append("<blockquote>").append(inlineMd(line.drop(2))).append("</blockquote>")
                line.startsWith("- ") || line.startsWith("* ") -> sb.append("<li>").append(inlineMd(line.drop(2))).append("</li>")
                line.isBlank() -> sb.append("<br/>")
                else -> sb.append("<p>").append(inlineMd(line)).append("</p>")
            }
        }
        return sb.toString()
    }

    private fun inlineMd(t: String): String = escapeHtml(t)
        .replace(Regex("\\*\\*(.+?)\\*\\*"), "<b>$1</b>")
        .replace(Regex("\\*(.+?)\\*"), "<i>$1</i>")
        .replace(Regex("`(.+?)`"), "<code>$1</code>")

    fun escapeHtml(t: String): String = t.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")

    private fun unzipSafely(zipFile: File, outDir: File) {
        val canon = outDir.canonicalPath
        ZipInputStream(FileInputStream(zipFile)).use { zis ->
            var e = zis.nextEntry
            while (e != null) {
                val out = File(outDir, e.name)
                if (!out.canonicalPath.startsWith(canon)) throw SecurityException("Unsafe zip entry")
                if (e.isDirectory) out.mkdirs() else {
                    out.parentFile?.mkdirs()
                    FileOutputStream(out).use { fos -> zis.copyTo(fos) }
                }
                zis.closeEntry()
                e = zis.nextEntry
            }
        }
    }

    private fun parseContainer(f: File): String? {
        FileInputStream(f).use { fis ->
            val p = Xml.newPullParser()
            p.setInput(fis, "UTF-8")
            var ev = p.eventType
            while (ev != XmlPullParser.END_DOCUMENT) {
                if (ev == XmlPullParser.START_TAG && p.name.endsWith("rootfile")) return p.getAttributeValue(null, "full-path")
                ev = p.next()
            }
        }
        return null
    }

    private fun parseNcx(f: File, idxMap: Map<String, Int>): List<TocItem> {
        val out = mutableListOf<TocItem>()
        var label = ""
        FileInputStream(f).use { fis ->
            val p = Xml.newPullParser()
            p.setInput(fis, "UTF-8")
            var ev = p.eventType
            while (ev != XmlPullParser.END_DOCUMENT) {
                if (ev == XmlPullParser.START_TAG) {
                    when (p.name.substringAfterLast(':')) {
                        "text" -> label = p.nextText().trim()
                        "content" -> {
                            val src = p.getAttributeValue(null, "src")?.substringBefore('#')
                            if (!src.isNullOrBlank()) {
                                val resolved = File(f.parentFile, src).canonicalPath
                                out.add(TocItem(label.ifEmpty { "بخش" }, idxMap[resolved] ?: 0, resolved))
                            }
                        }
                    }
                }
                ev = p.next()
            }
        }
        return out
    }

    private fun parseNav(f: File, idxMap: Map<String, Int>): List<TocItem> {
        val out = mutableListOf<TocItem>()
        val html = f.readText()
        val re = Regex("<a[^>]*href=\"([^\"]+)\"[^>]*>(.*?)</a>", RegexOption.DOT_MATCHES_ALL)
        for (m in re.findAll(html)) {
            val href = m.groupValues[1].substringBefore('#')
            val label = m.groupValues[2].replace(Regex("<[^>]+>"), "").trim()
            val resolved = File(f.parentFile, href).canonicalPath
            val idx = idxMap[resolved] ?: continue
            if (label.isNotBlank()) out.add(TocItem(label, idx, resolved))
        }
        return out
    }
}
