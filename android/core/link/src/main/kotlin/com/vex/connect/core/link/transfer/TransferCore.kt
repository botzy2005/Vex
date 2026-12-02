package com.vex.connect.core.link.transfer

import uniffi.vex_link_ffi.FileReceiveState
import uniffi.vex_link_ffi.FileSendState
import uniffi.vex_link_ffi.OfferFileInfo
import uniffi.vex_link_ffi.isPartialFileName
import uniffi.vex_link_ffi.partialFileName
import uniffi.vex_link_ffi.sanitizeFileName
import uniffi.vex_link_ffi.uniqueFileName
import uniffi.vex_link_ffi.validateOffer as ffiValidateOffer

/** Sending one file: the window, the running hash and the acknowledgements (no I/O). */
interface SendState {
    /** How many bytes to read next, or null when everything was sent or the window is full. */
    fun nextLen(): Int?
    /** Records that [data] is being sent and returns the offset it belongs at. */
    fun sentChunk(data: ByteArray): Long
    fun onAck(offset: Long)
    /** Resuming: the receiver already has these first bytes; they are hashed but not sent. */
    fun skip(prefix: ByteArray)
    fun isDone(): Boolean
    /** SHA-256 of the whole file as 64 hex characters. */
    fun finish(): String
}

/** Receiving one file: order, size and the running hash (no I/O). */
interface ReceiveState {
    fun seed(prefix: ByteArray)
    fun nextOffset(): Long
    /** Checks a chunk and adds it to the hash. The caller then writes it. */
    fun accept(offset: Long, data: ByteArray)
    /** An acknowledgement to send, or null. */
    fun ackDue(): Long?
    /** Throws when the checksum does not match. */
    fun finish(claimed: String)
}

/**
 * Everything the transfer logic takes from the shared Rust library. The real implementation is [NativeTransferCore]; the unit
 * tests (which cannot load the Android native library) use a plain-Kotlin one.
 */
interface TransferCore {
    fun newSender(size: Long): SendState
    fun newReceiver(size: Long): ReceiveState
    /** Returns the validated files, or throws when the offer is not acceptable. */
    fun validateOffer(id: Int, files: List<OfferFileInfo>, fromPhone: Boolean): List<OfferFileInfo>
    fun sanitize(name: String): String
    fun unique(name: String, existing: List<String>): String
    fun partialName(name: String, deviceId: String, size: Long, modified: Long?, occurrence: Int): String
    fun isPartial(name: String): Boolean
}

class NativeTransferCore : TransferCore {
    private class Sender(val s: FileSendState) : SendState {
        override fun nextLen() = s.nextLen()
        override fun sentChunk(data: ByteArray) = s.sentChunk(data)
        override fun onAck(offset: Long) = s.onAck(offset)
        override fun skip(prefix: ByteArray) = s.skip(prefix)
        override fun isDone() = s.isDone()
        override fun finish() = s.finish().also { s.close() }
    }

    private class Receiver(val r: FileReceiveState) : ReceiveState {
        override fun seed(prefix: ByteArray) = r.seed(prefix)
        override fun nextOffset() = r.nextOffset()
        override fun accept(offset: Long, data: ByteArray) = r.accept(offset, data)
        override fun ackDue() = r.ackDue()
        override fun finish(claimed: String) = try { r.finish(claimed) } finally { r.close() }
    }

    override fun newSender(size: Long): SendState = Sender(FileSendState(size))
    override fun newReceiver(size: Long): ReceiveState = Receiver(FileReceiveState(size))
    // Named differently on import: inside this class a bare validateOffer would be this method calling itself.
    override fun validateOffer(id: Int, files: List<OfferFileInfo>, fromPhone: Boolean): List<OfferFileInfo> = ffiValidateOffer(id, files, fromPhone)
    override fun sanitize(name: String) = sanitizeFileName(name)
    override fun unique(name: String, existing: List<String>) = uniqueFileName(name, existing)
    override fun partialName(name: String, deviceId: String, size: Long, modified: Long?, occurrence: Int) = partialFileName(name, deviceId, size, modified, occurrence)
    override fun isPartial(name: String) = isPartialFileName(name)
}
