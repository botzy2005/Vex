package com.vex.connect.core.link.transfer

import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import android.os.Environment
import android.os.StatFs
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import com.vex.connect.core.domain.model.PickedFile
import java.io.BufferedOutputStream
import java.io.FileNotFoundException
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream

/**
 * [FileStore] on Android's Storage Access Framework. The user picks files and a folder in the system picker, so no storage
 * permission is needed. A folder is a "tree" URI; the documents inside it are reached through [DocumentsContract].
 */
class SafFileStore(context: Context) : FileStore {
    private val resolver: ContentResolver = context.applicationContext.contentResolver

    override fun stat(uri: String): PickedFile? = runCatching {
        val u = Uri.parse(uri)
        var name: String? = null
        var size = -1L
        resolver.query(u, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { c ->
            if (c.moveToFirst()) {
                name = c.getString(0)
                if (!c.isNull(1)) size = c.getLong(1)
            }
        }
        if (size < 0) {
            // Some providers do not report a size; measure it by opening the file.
            size = resolver.openAssetFileDescriptor(u, "r")?.use { it.length } ?: -1L
        }
        val modified = resolver.query(u, arrayOf(DocumentsContract.Document.COLUMN_LAST_MODIFIED), null, null, null)?.use { c ->
            if (c.moveToFirst() && !c.isNull(0)) c.getLong(0).takeIf { it > 0 } else null
        }
        if (size < 0) null else PickedFile(uri, name?.takeIf { it.isNotBlank() } ?: u.lastPathSegment ?: "file", size, modified)
    }.onFailure { android.util.Log.w("VexConnect", "Could not read the file the picker returned", it) }.getOrNull()

    override fun openRead(uri: String): InputStream =
        resolver.openInputStream(Uri.parse(uri)) ?: throw FileNotFoundException("This file is no longer available.")

    // ------------------------------------------------------------ folder helpers

    private fun parent(folderUri: String): Pair<Uri, String> {
        val tree = Uri.parse(folderUri)
        val docId = DocumentsContract.getTreeDocumentId(tree)
        return DocumentsContract.buildDocumentUriUsingTree(tree, docId) to docId
    }

    private class Child(val docId: String, val name: String, val size: Long)

    private fun children(folderUri: String): List<Child> {
        val tree = Uri.parse(folderUri)
        val (_, docId) = parent(folderUri)
        val kids = DocumentsContract.buildChildDocumentsUriUsingTree(tree, docId)
        val out = ArrayList<Child>()
        resolver.query(
            kids,
            arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID, DocumentsContract.Document.COLUMN_DISPLAY_NAME, DocumentsContract.Document.COLUMN_SIZE),
            null, null, null,
        )?.use { c ->
            while (c.moveToNext()) out.add(Child(c.getString(0), c.getString(1) ?: "", if (c.isNull(2)) -1L else c.getLong(2)))
        }
        return out
    }

    private fun docUri(folderUri: String, docId: String): Uri = DocumentsContract.buildDocumentUriUsingTree(Uri.parse(folderUri), docId)

    override fun freeBytes(folderUri: String): Long? = runCatching {
        // Only the phone's main storage can be measured from a tree URI ("primary:..."); other volumes report nothing.
        val id = DocumentsContract.getTreeDocumentId(Uri.parse(folderUri))
        if (id.startsWith("primary:") || id == "primary") StatFs(Environment.getExternalStorageDirectory().path).availableBytes else null
    }.getOrNull()

    override fun folderLabel(folderUri: String): String? = runCatching {
        val id = DocumentsContract.getTreeDocumentId(Uri.parse(folderUri))
        val path = id.substringAfter(':', "")
        if (path.isEmpty()) "Phone storage" else "Phone storage / " + path.replace("/", " / ")
    }.getOrNull()

    override fun canWrite(folderUri: String): Boolean = runCatching { children(folderUri); true }.getOrDefault(false)

    override fun listNames(folderUri: String): List<String> = children(folderUri).map { it.name }

    // ------------------------------------------------------------ unfinished downloads

    override fun partialSize(folderUri: String, partialName: String): Long? =
        children(folderUri).firstOrNull { it.name == partialName }?.size?.takeIf { it >= 0 }

    override fun openPartialRead(folderUri: String, partialName: String): InputStream {
        val c = children(folderUri).firstOrNull { it.name == partialName } ?: throw FileNotFoundException("partial file is gone")
        return resolver.openInputStream(docUri(folderUri, c.docId)) ?: throw FileNotFoundException("partial file is gone")
    }

    override fun openPartialAppend(folderUri: String, partialName: String): OutputStream {
        val existing = children(folderUri).firstOrNull { it.name == partialName }
        val uri = if (existing != null) docUri(folderUri, existing.docId) else {
            DocumentsContract.createDocument(resolver, parent(folderUri).first, "application/octet-stream", partialName)
                ?: throw IOException("Could not create a file in the chosen folder.")
        }
        val out = resolver.openOutputStream(uri, "wa") ?: throw IOException("Could not write to the chosen folder.")
        return BufferedOutputStream(out, 256 * 1024)
    }

    override fun deletePartial(folderUri: String, partialName: String) {
        runCatching {
            children(folderUri).filter { it.name == partialName }.forEach { DocumentsContract.deleteDocument(resolver, docUri(folderUri, it.docId)) }
        }
    }

    override fun commit(folderUri: String, partialName: String, wantedName: String, unique: (String, List<String>) -> String): String {
        // Pick a name nobody has. If someone creates it between the check and the rename, ask again with the new listing.
        repeat(20) {
            val kids = children(folderUri)
            val part = kids.firstOrNull { it.name == partialName } ?: throw FileNotFoundException("partial file is gone")
            val name = unique(wantedName, kids.map { it.name })
            val renamed = DocumentsContract.renameDocument(resolver, docUri(folderUri, part.docId), name)
            if (renamed != null) {
                // Providers may adjust the name (for example add an extension); report what it really is.
                return runCatching { children(folderUri).firstOrNull { it.docId == DocumentsContract.getDocumentId(renamed) }?.name }.getOrNull() ?: name
            }
        }
        throw IOException("Could not save the file: too many files with that name.")
    }
}
