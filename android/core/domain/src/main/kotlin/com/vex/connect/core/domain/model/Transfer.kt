package com.vex.connect.core.domain.model

/** Where a whole transfer (one offer, one or more files) stands. */
enum class TransferPhase {
    /** We offered files and the other side has not answered yet. */
    WaitingForPeer,
    /** Data is moving. */
    Active,
}

enum class FileState { Waiting, Active, Done, Failed }

data class ActiveFile(
    val index: Int,
    val name: String,
    val size: Long,
    val done: Long,
    val state: FileState,
)

/** A transfer that is running right now. It leaves this list when it ends; the result is then in the history. */
data class ActiveTransfer(
    /** Unique per device and transfer id; stable for the whole transfer. */
    val key: String,
    val deviceId: String,
    val deviceName: String,
    val direction: TransferDirection,
    val phase: TransferPhase,
    val files: List<ActiveFile>,
    val bytesDone: Long,
    val totalBytes: Long,
    val speedBytesPerSecond: Long,
    /** Null when it cannot be estimated reliably (just started, or no recent progress). */
    val etaSeconds: Long?,
) {
    val percent: Int get() = percentOf(bytesDone, totalBytes)
    val currentFile: ActiveFile? get() = files.firstOrNull { it.state == FileState.Active } ?: files.firstOrNull { it.state == FileState.Waiting }
    val filesDone: Int get() = files.count { it.state == FileState.Done || it.state == FileState.Failed }
}

data class OfferedFile(val index: Int, val name: String, val size: Long)

/** Files a PC wants to send to this phone. Nothing is saved until the user accepts. */
data class IncomingOffer(
    val key: String,
    val deviceId: String,
    val deviceName: String,
    val files: List<OfferedFile>,
) {
    val totalBytes: Long get() = files.sumOf { it.size }
}

/** A file the user chose to send (or that another app shared with VEX Connect). */
data class PickedFile(
    val uri: String,
    val name: String,
    val size: Long,
    /** Last-modified time in milliseconds when the provider reports one. */
    val modifiedMillis: Long?,
)

fun percentOf(done: Long, total: Long): Int {
    if (total <= 0L) return if (done > 0L) 100 else 0
    return ((done.coerceIn(0L, total) * 100L) / total).toInt()
}
