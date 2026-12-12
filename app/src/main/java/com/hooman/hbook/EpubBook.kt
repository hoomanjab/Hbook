package com.hooman.hbook

import android.content.Context
import android.net.Uri
import java.io.File
import java.util.zip.ZipFile
import javax.xml.parsers.DocumentBuilderFactory

data class EpubBook(
    val title: String,
    val firstChapter: String,
    val baseUrl: String
) {
    companion object {
        fun open(context: Context, uri: Uri): EpubBook {
            val archive = File(context.cacheDir, "current-book.epub")
            context.contentResolver.openInputStream(uri).use { input ->
                requireNotNull(input) { "Unable to read selected file" }
                archive.outputStream().use { output -> input.copyTo(output) }
            }
            val unpacked = File(context.cacheDir, "epub-content")
            unpacked.deleteRecursively()
            unpacked.mkdirs()
            ZipFile(archive).use { zip ->
                zip.entries().asSequence().forEach { entry ->
                    val target = File(unpacked, entry.name).canonicalFile
                    require(target.path.startsWith(unpacked.canonicalPath + File.separator) ||
                        target == unpacked.canonicalFile) { "Invalid EPUB archive path" }
                    if (entry.isDirectory) target.mkdirs() else {
                        target.parentFile?.mkdirs()
                        zip.getInputStream(entry).use { input ->
                            target.outputStream().use { output -> input.copyTo(output) }
                        }
                    }
                }
            }
            val container = File(unpacked, "META-INF/container.xml")
            require(container.isFile) { "Missing EPUB container.xml" }
            val containerDoc = parse(container)
            val rootfile = containerDoc.getElementsByTagName("rootfile").item(0)
                ?: error("Missing OPF package document")
            val opfPath = rootfile.attributes.getNamedItem("full-path").nodeValue
            val opf = File(unpacked, opfPath).canonicalFile
            require(opf.path.startsWith(unpacked.canonicalPath + File.separator)) { "Invalid OPF path" }
            val doc = parse(opf)
            val titleNode = doc.getElementsByTagNameNS("*", "title").item(0)
                ?: doc.getElementsByTagName("dc:title").item(0)
            val title = titleNode?.textContent?.trim()?.takeIf { it.isNotEmpty() } ?: "Untitled"
            val manifest = mutableMapOf<String, String>()
            val items = doc.getElementsByTagName("item")
            for (i in 0 until items.length) {
                val item = items.item(i)
                val id = item.attributes.getNamedItem("id")?.nodeValue ?: continue
                val href = item.attributes.getNamedItem("href")?.nodeValue ?: continue
                manifest[id] = href
            }
            val spine = doc.getElementsByTagName("itemref")
            require(spine.length > 0) { "The EPUB has no readable chapters" }
            val firstId = spine.item(0).attributes.getNamedItem("idref").nodeValue
            val href = manifest[firstId] ?: error("First chapter is missing from manifest")
            val chapter = File(opf.parentFile, href).canonicalFile
            require(chapter.path.startsWith(unpacked.canonicalPath + File.separator) && chapter.isFile) {
                "Chapter file not found"
            }
            val html = chapter.readText(Charsets.UTF_8)
            return EpubBook(title, html, chapter.parentFile.toURI().toString())
        }

        private fun parse(file: File) = DocumentBuilderFactory.newInstance().apply {
            isNamespaceAware = true
            setFeature("http://apache.org/xml/features/disallow-doctype-decl", true)
            setFeature("http://xml.org/sax/features/external-general-entities", false)
            setFeature("http://xml.org/sax/features/external-parameter-entities", false)
        }.newDocumentBuilder().parse(file)
    }
}
