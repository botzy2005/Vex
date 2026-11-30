package com.vex.connect.core.domain.util

import com.vex.connect.core.domain.model.TransferDirection
import com.vex.connect.core.domain.model.TransferRecord
import com.vex.connect.core.domain.model.TransferStatus

/**
 * Transfer speed over a short sliding window, so the number follows what is happening now instead of the average since the
 * start. Time is passed in (no clock inside), which keeps it testable.
 */
class SpeedMeter(private val windowMillis: Long = 4_000L) {
    private val samples = ArrayDeque<Pair<Long, Long>>()

    /** Records that [totalBytes] had been transferred at [nowMillis]. */
    fun add(nowMillis: Long, totalBytes: Long) {
        // Time or bytes going backwards means a new start (for example after a resume): begin again.
        samples.lastOrNull()?.let { (t, b) -> if (nowMillis < t || totalBytes < b) samples.clear() }
        samples.addLast(nowMillis to totalBytes)
        while (samples.size > 2 && nowMillis - samples.first().first > windowMillis) samples.removeFirst()
    }

    /** Bytes per second, or 0 when there is not enough data yet (less than half a second of samples). */
    fun bytesPerSecond(): Long {
        if (samples.size < 2) return 0L
        val (t0, b0) = samples.first()
        val (t1, b1) = samples.last()
        val span = t1 - t0
        if (span < 500L) return 0L
        return ((b1 - b0) * 1000L) / span
    }

    /** Seconds left, or null when the speed is unknown or zero (stalled): a wrong estimate is worse than none. */
    fun etaSeconds(remainingBytes: Long): Long? {
        val speed = bytesPerSecond()
        if (speed <= 0L || remainingBytes < 0L) return null
        return (remainingBytes + speed - 1) / speed
    }

    fun reset() = samples.clear()
}

/** "12 s", "3 min 5 s", "1 h 4 min". Empty for null. */
fun formatEta(seconds: Long?): String {
    if (seconds == null || seconds < 0L) return ""
    return when {
        seconds < 60L -> "$seconds s"
        seconds < 3_600L -> "${seconds / 60} min ${seconds % 60} s"
        else -> "${seconds / 3_600} h ${(seconds % 3_600) / 60} min"
    }
}

/**
 * Where a download continues. [partialLength] is the size of the unfinished file on disk (null when there is none). A partial
 * that is longer than the file is wrong and is ignored, so the whole file is fetched again.
 */
fun resumeOffset(partialLength: Long?, size: Long): Long = when {
    partialLength == null || partialLength <= 0L -> 0L
    partialLength > size -> 0L
    else -> partialLength
}

/** Whether a finished history row can be offered for retry: only sent files, and only when the source is still known. */
fun canRetry(record: TransferRecord): Boolean =
    record.direction == TransferDirection.Sent &&
        (record.status == TransferStatus.Failed || record.status == TransferStatus.Cancelled) &&
        !record.sourceUri.isNullOrEmpty() &&
        record.deviceId.isNotEmpty()

/** Rows that are still in flight (they belong to a transfer the manager is running). */
fun isUnfinished(status: TransferStatus): Boolean =
    status == TransferStatus.Queued || status == TransferStatus.InProgress || status == TransferStatus.Paused

/** Ids chosen by the phone are odd, those chosen by the PC are even (so a bare id tells who is sending). */
fun nextPhoneTransferId(counter: Int): Int = counter * 2 + 1

/** Free-space check with a safety margin; unknown free space (null) is allowed, because the write itself will fail loudly. */
fun hasRoomFor(totalBytes: Long, freeBytes: Long?, marginBytes: Long = 64L * 1024 * 1024): Boolean =
    freeBytes == null || freeBytes >= totalBytes + marginBytes
