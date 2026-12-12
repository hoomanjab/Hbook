package com.hooman.hbook

import android.content.Context
import android.net.Uri
import org.w3c.dom.Element
import java.io.File
import java.net.URLDecoder
import java.util.zip.ZipFile
import javax.xml.parsers.DocumentBuilderFactory

data class EpubChapter(val id: String, val href: String, val title: String, val html: String, val baseUrl: String)
data class EpubBook(val title: String, val author: String, val chapters: List<EpubChapter>) {
    companion object {
        fun open(context: Context, uri: Uri): EpubBook {
            val root = File(context.cacheDir, "books/${uri.lastPathSegment?.hashCode() ?: System.currentTimeMillis()}")
            root.deleteRecursively(); root.mkdirs()
            val archive = File(root, "source.epub")
            context.contentResolver.openInputStream(uri).use { input -> requireNotNull(input) { "Cannot read selected EPUB" }; archive.outputStream().use(input::copyTo) }
            ZipFile(archive).use { zip ->
                zip.entries().asSequence().forEach { entry ->
                    val target = File(root, entry.name).canonicalFile
                    require(target.path.startsWith(root.canonicalPath + File.separator) || target == root.canonicalFile) { "Unsafe EPUB path" }
                    if (entry.isDirectory) target.mkdirs() else { target.parentFile?.mkdirs(); zip.getInputStream(entry).use { src -> target.outputStream().use(src::copyTo) } }
                }
            }
            val container = parse(File(root, "META-INF/container.xml"))
            val rootfile = container.getElementsByTagNameNS("*", "rootfile").item(0) as? Element ?: error("Invalid EPUB container")
            val opf = File(root, rootfile.getAttribute("full-path")).canonicalFile
            require(opf.path.startsWith(root.canonicalPath + File.separator))
            val pkg = parse(opf)
            fun meta(name: String): String = pkg.getElementsByTagNameNS("*", name).item(0)?.textContent?.trim().orEmpty()
            val title = meta("title").ifBlank { "Untitled" }
            val author = meta("creator")
            val manifest = linkedMapOf<String, Pair<String,String>>()
            val items = pkg.getElementsByTagNameNS("*", "item")
            for (i in 0 until items.length) {
                val el = items.item(i) as Element
                manifest[el.getAttribute("id")] = el.getAttribute("href") to el.getAttribute("media-type")
            }
            val spine = pkg.getElementsByTagNameNS("*", "itemref")
            val chapters = mutableListOf<EpubChapter>()
            for (i in 0 until spine.length) {
                val id = (spine.item(i) as Element).getAttribute("idref")
                val href = manifest[id]?.first ?: continue
                val file = File(opf.parentFile, URLDecoder.decode(href.substringBefore('#'), "UTF-8")).canonicalFile
                require(file.path.startsWith(root.canonicalPath + File.separator) && file.isFile)
                val html = file.readText(Charsets.UTF_8)
                val heading = Regex("(?is)<h[1-3][^>]*>(.*?)</h[1-3]>").find(html)?.groupValues?.get(1)?.replace(Regex("<[^>]+>"), "")?.trim()
                chapters += EpubChapter(id, href, heading?.takeIf { it.isNotBlank() } ?: "Chapter ${i+1}", html, file.parentFile.toURI().toString())
            }
            require(chapters.isNotEmpty()) { "This EPUB has no readable spine items" }
            return EpubBook(title, author, chapters)
        }
        private fun parse(file: File) = DocumentBuilderFactory.newInstance().apply {
            isNamespaceAware = true
            setFeature("http://apache.org/xml/features/disallow-doctype-decl", true)
            setFeature("http://xml.org/sax/features/external-general-entities", false)
            setFeature("http://xml.org/sax/features/external-parameter-entities", false)
        }.newDocumentBuilder().parse(file)
    }
}
