package com.vex.connect.core.link.transfer

import com.vex.connect.core.domain.model.PickedFile
import java.io.InputStream
import java.io.OutputStream

/**
 * The phone's files, as the transfer logic needs them. Android hands out files as content URIs (never plain paths), so
 * everything goes through here: [SafFileStore] for the real phone, a fake in the unit tests.
 */
interface FileStore {
    /** Name, size and modified time of a file the user picked, or null when it can no longer be read. */
    fun stat(uri: String): PickedFile?
    fun openRead(uri: String): InputStream

    /** Free bytes where [folderUri] lives, or null when Android does not say (the write then fails loudly if full). */
    fun freeBytes(folderUri: String): Long?
    /** A readable name for the folder, for the screen. */
    fun folderLabel(folderUri: String): String?
    /** True when the app can still write to the folder (the permission survives restarts only when it was kept). */
    fun canWrite(folderUri: String): Boolean
    fun listNames(folderUri: String): List<String>

    /** Size of an unfinished download in the folder, or null when there is none. */
    fun partialSize(folderUri: String, partialName: String): Long?
    fun openPartialRead(folderUri: String, partialName: String): InputStream
    /** Opens the unfinished download for appending, creating it when it does not exist yet. */
    fun openPartialAppend(folderUri: String, partialName: String): OutputStream
    fun deletePartial(folderUri: String, partialName: String)
    /** Gives a finished download its final name without ever replacing an existing file. Returns the name used. */
    fun commit(folderUri: String, partialName: String, wantedName: String, unique: (String, List<String>) -> String): String
}
