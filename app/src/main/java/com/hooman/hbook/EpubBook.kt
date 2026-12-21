package com.hooman.hbook

import android.content.Context
import android.net.Uri
import org.w3c.dom.Element
import java.io.File
import java.nio.ByteBuffer
import java.nio.charset.Charset
import java.nio.charset.CodingErrorAction
import java.util.Locale
import java.util.zip.ZipFile
import javax.xml.parsers.DocumentBuilderFactory

data class EpubChapter(val id: String, val href: String, val title: String, val html: String, val baseUrl: String)
data class EpubBook(val title: String, val author: String, val chapters: List<EpubChapter>) {
    companion object {
        fun open(context: Context, uri: Uri): EpubBook {
            val root = File(context.cacheDir, "books/${uri.lastPathSegment?.hashCode() ?: System.currentTimeMillis()}")
            root.deleteRecursively(); root.mkdirs()
            val rootCanonical = root.canonicalFile
            val archive = File(root, "source.epub")
            context.contentResolver.openInputStream(uri).use { input ->
                requireNotNull(input) { "Cannot read selected EPUB" }
                archive.outputStream().use { output ->
                    copyStreamLimited(
                        input,
                        output,
                        BookLimits.MAX_ARCHIVE_BYTES,
                        "EPUB file is too large"
                    )
                }
            }
            ZipFile(archive).use { zip ->
                require(zip.size() <= BookLimits.MAX_ZIP_ENTRIES) {
                    "EPUB archive has too many entries"
                }
                var extractedBytes = 0L
                val entries = zip.entries()
                while (entries.hasMoreElements()) {
                    val entry = entries.nextElement()
                    val raw = entry.name.replace('\\', '/')
                    val decoded = Uri.decode(raw)
                    require(
                        !decoded.startsWith("/") &&
                            !Regex("^[A-Za-z]:").containsMatchIn(decoded)
                    ) { "Unsafe EPUB path" }
                    val parts = decoded.split('/').filter { it.isNotEmpty() && it != "." }
                    require(parts.none { it == ".." }) { "Unsafe EPUB path" }
                    if (parts.isEmpty()) continue
                    val target = File(root, parts.joinToString(File.separator)).canonicalFile
                    require(target.path == rootCanonical.path || target.path.startsWith(rootCanonical.path + File.separator)) {
                        "Unsafe EPUB path"
                    }
                    if (entry.isDirectory || raw.endsWith("/")) {
                        target.mkdirs()
                    } else {
                        target.parentFile?.mkdirs()
                        val remainingTotal = BookLimits.MAX_ZIP_TOTAL_BYTES - extractedBytes
                        val limit = minOf(BookLimits.MAX_ZIP_ENTRY_BYTES, remainingTotal)
                        require(limit > 0L) { "EPUB content is too large" }
                        require(entry.size <= limit) { "EPUB entry is too large" }
                        try {
                            extractedBytes += zip.getInputStream(entry).use { src ->
                                target.outputStream().use { dst ->
                                    copyStreamLimited(
                                        src,
                                        dst,
                                        limit,
                                        "EPUB entry is too large"
                                    )
                                }
                            }
                        } catch (t: Throwable) {
                            target.delete()
                            throw t
                        }
                    }
                }
            }
            val containerFiles = ArrayList<String>()
            val containerFile = File(root, "META-INF/container.xml")
            if (containerFile.isFile && containerFile.length() <= BookLimits.MAX_XML_BYTES) {
                runCatching {
                    val container = parse(containerFile)
                    val rootfiles = container.getElementsByTagNameNS("*", "rootfile")
                        .let { if (it.length > 0) it else container.getElementsByTagName("rootfile") }
                    for (i in 0 until rootfiles.length) {
                        val fullPath = (rootfiles.item(i) as? Element)?.getAttribute("full-path")?.trim().orEmpty()
                        if (fullPath.isNotEmpty()) containerFiles += fullPath
                    }
                }
            }
            var opf: File? = null
            for (fullPath in containerFiles) {
                val candidate = resolveCaseInsensitive(root, fullPath) ?: continue
                if (!candidate.isFile) continue
                val canonical = candidate.canonicalFile
                if (canonical.path.startsWith(rootCanonical.path + File.separator) &&
                    canonical.length() <= BookLimits.MAX_XML_BYTES
                ) {
                    opf = canonical
                    break
                }
            }
            if (opf == null) {
                opf = root.walkTopDown()
                    .maxDepth(10)
                    .take(BookLimits.MAX_ZIP_ENTRIES)
                    .filter {
                        it.isFile && it.extension.equals("opf", ignoreCase = true) &&
                            it.length() <= BookLimits.MAX_XML_BYTES
                    }
                    .minByOrNull { it.path.count { ch -> ch == File.separatorChar } }
                    ?.canonicalFile
            }
            val opfFile = requireNotNull(opf) {
                "Invalid EPUB: META-INF/container.xml and OPF package not found"
            }
            val pkg = parse(opfFile)
            fun metaAll(name: String): List<String> {
                val nodes = pkg.getElementsByTagNameNS("*", name).let {
                    if (it.length > 0) it else pkg.getElementsByTagName(name)
                }
                val out = ArrayList<String>(nodes.length)
                for (i in 0 until nodes.length) {
                    val text = nodes.item(i)?.textContent?.trim().orEmpty()
                    if (text.isNotEmpty()) out += text
                }
                return out
            }
            val title = metaAll("title").firstOrNull().orEmpty().ifBlank { "Untitled" }
            val author = metaAll("creator").joinToString(", ")
            val manifest = linkedMapOf<String, Pair<String, String>>()
            val items = pkg.getElementsByTagNameNS("*", "item").let {
                if (it.length > 0) it else pkg.getElementsByTagName("item")
            }
            for (i in 0 until items.length) {
                val el = items.item(i) as? Element ?: continue
                val id = el.getAttribute("id").trim()
                val href = el.getAttribute("href").trim()
                if (id.isEmpty() || href.isEmpty()) continue
                manifest[id] = href to el.getAttribute("media-type").trim()
            }
            val spine = pkg.getElementsByTagNameNS("*", "itemref").let {
                if (it.length > 0) it else pkg.getElementsByTagName("itemref")
            }
            require(spine.length <= BookLimits.MAX_CHAPTERS) {
                "EPUB has too many spine items"
            }
            val chapters = mutableListOf<EpubChapter>()
            var totalChapterBytes = 0L
            for (i in 0 until spine.length) {
                val idref = (spine.item(i) as? Element)?.getAttribute("idref")?.trim().orEmpty()
                if (idref.isEmpty()) continue
                val entry = manifest[idref] ?: continue
                val href = entry.first
                if (!isHtmlContent(entry.second, href)) continue
                val file = resolveCaseInsensitive(opfFile.parentFile ?: root, href) ?: continue
                if (!file.isFile) continue
                val canonical = file.canonicalFile
                if (!canonical.path.startsWith(rootCanonical.path + File.separator)) {
                    throw IllegalArgumentException("Unsafe EPUB path")
                }
                val remainingTotal = BookLimits.MAX_TOTAL_CHAPTER_BYTES - totalChapterBytes
                val limit = minOf(BookLimits.MAX_CHAPTER_BYTES, remainingTotal)
                require(limit > 0L) { "EPUB chapters exceed size limit" }
                val bytes = try {
                    readBytesLimited(canonical, limit)
                        ?: throw IllegalArgumentException("EPUB chapter exceeds size limit")
                } catch (e: IllegalArgumentException) {
                    throw e
                } catch (_: Exception) {
                    continue
                }
                totalChapterBytes += bytes.size
                val html = decodeHtml(bytes)
                val heading = extractHeading(html)
                val chapterTitle = heading?.takeIf { it.isNotBlank() } ?: "Chapter ${chapters.size + 1}"
                val baseUrl = canonical.parentFile?.toURI()?.toString()?.let {
                    if (it.endsWith("/")) it else "$it/"
                }.orEmpty()
                chapters += EpubChapter(idref, href, chapterTitle, html, baseUrl)
            }
            require(chapters.isNotEmpty()) { "This EPUB has no readable spine items" }
            return EpubBook(title, author, chapters)
        }

        private fun isHtmlContent(mediaType: String, href: String): Boolean {
            val normalizedType = mediaType.substringBefore(';').trim().lowercase(Locale.ROOT)
            val lowerHref = href.substringBefore('#').substringBefore('?').trim().lowercase(Locale.ROOT)
            val extensionIsHtml = lowerHref.endsWith(".xhtml") || lowerHref.endsWith(".html") ||
                lowerHref.endsWith(".htm") || lowerHref.endsWith(".xht") || lowerHref.endsWith(".svg")
            return when (normalizedType) {
                "application/xhtml+xml", "text/html", "application/xml", "text/xml",
                "text/x-oeb1-document", "image/svg+xml" -> true
                "", "application/octet-stream", "application/xhtml" -> extensionIsHtml
                else -> false
            }
        }

        private fun resolveCaseInsensitive(base: File, href: String): File? {
            val withoutFragment = href.substringBefore('#').substringBefore('?')
            val decoded = Uri.decode(withoutFragment).replace('\\', '/')
            var current = base
            for (rawPart in decoded.split('/')) {
                val part = rawPart.trim()
                if (part.isEmpty() || part == ".") continue
                if (part == "..") {
                    current = current.parentFile ?: return null
                    continue
                }
                val direct = File(current, part)
                if (direct.exists()) {
                    current = direct
                    continue
                }
                val found = current.listFiles()?.firstOrNull { it.name.equals(part, ignoreCase = true) }
                    ?: return null
                current = found
            }
            return current
        }

        private fun decodeHtml(bytes: ByteArray): String {
            if (bytes.size >= 3 && bytes[0] == 0xEF.toByte() && bytes[1] == 0xBB.toByte() && bytes[2] == 0xBF.toByte()) {
                return String(bytes, 3, bytes.size - 3, Charsets.UTF_8)
            }
            if (bytes.size >= 2 && bytes[0] == 0xFE.toByte() && bytes[1] == 0xFF.toByte()) {
                return String(bytes, 2, bytes.size - 2, Charsets.UTF_16BE)
            }
            if (bytes.size >= 2 && bytes[0] == 0xFF.toByte() && bytes[1] == 0xFE.toByte()) {
                return String(bytes, 2, bytes.size - 2, Charsets.UTF_16LE)
            }
            val strictUtf8 = runCatching {
                Charsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(bytes))
                    .toString()
                    .removePrefix("\uFEFF")
            }.getOrNull()
            if (strictUtf8 != null) return strictUtf8
            val head = String(bytes, 0, minOf(bytes.size, 2048), Charsets.ISO_8859_1)
            val match = Regex(
                "(?i)(?:encoding\\s*=\\s*[\"']([^\"']+)[\"']|charset\\s*=\\s*[\"']?([^\"'\\s;>]+))"
            ).find(head)
            val label = match?.groupValues?.getOrNull(1)?.takeIf { it.isNotBlank() }
                ?: match?.groupValues?.getOrNull(2)
            if (label != null) {
                val charset = runCatching { Charset.forName(label.trim()) }.getOrNull()
                if (charset != null) return String(bytes, charset)
            }
            val fallback = runCatching { Charset.forName("windows-1252") }.getOrNull() ?: Charsets.ISO_8859_1
            return String(bytes, fallback)
        }

        private fun extractHeading(html: String): String? {
            val match = Regex("(?is)<h[1-3](?:\\s[^>]*)?>(.*?)</h[1-3]\\s*>").find(html) ?: return null
            val inner = match.groupValues[1].replace(Regex("(?is)<[^>]+>"), "")
            return decodeEntities(inner).trim().takeIf { it.isNotBlank() }
        }

        private fun decodeEntities(text: String): String {
            val entity = Regex("&(#x[0-9A-Fa-f]+|#[0-9]+|[A-Za-z][A-Za-z0-9]+);")
            return entity.replace(text) { m ->
                val name = m.groupValues[1]
                val codePoint = when {
                    name.startsWith("#x") || name.startsWith("#X") -> name.substring(2).toIntOrNull(16)
                    name.startsWith("#") -> name.substring(1).toIntOrNull()
                    else -> null
                }
                val ch: CharArray? = if (codePoint != null) {
                    if (Character.isValidCodePoint(codePoint)) Character.toChars(codePoint) else null
                } else {
                    when (name) {
                        "amp" -> charArrayOf('&')
                        "lt" -> charArrayOf('<')
                        "gt" -> charArrayOf('>')
                        "quot" -> charArrayOf('"')
                        "apos" -> charArrayOf('\'')
                        "nbsp" -> charArrayOf('\u00A0')
                        "mdash" -> charArrayOf('\u2014')
                        "ndash" -> charArrayOf('\u2013')
                        "hellip" -> charArrayOf('\u2026')
                        "lsquo" -> charArrayOf('\u2018')
                        "rsquo" -> charArrayOf('\u2019')
                        "ldquo" -> charArrayOf('\u201C')
                        "rdquo" -> charArrayOf('\u201D')
                        else -> null
                    }
                }
                if (ch != null) String(ch) else m.value
            }
        }

        private fun parse(file: File): org.w3c.dom.Document {
            require(file.length() <= BookLimits.MAX_XML_BYTES) { "EPUB XML file is too large" }
            return DocumentBuilderFactory.newInstance().apply {
                isNamespaceAware = true
                isExpandEntityReferences = false
                runCatching { setFeature("http://xml.org/sax/features/external-general-entities", false) }
                runCatching { setFeature("http://xml.org/sax/features/external-parameter-entities", false) }
                runCatching { setFeature("http://apache.org/xml/features/nonvalidating/load-external-dtd", false) }
                runCatching { setFeature("http://apache.org/xml/features/disallow-doctype-decl", true) }
            }.newDocumentBuilder().parse(file)
        }
    }
}
