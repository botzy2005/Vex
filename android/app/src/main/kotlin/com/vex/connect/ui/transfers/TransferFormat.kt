package com.vex.connect.ui.transfers

import android.text.format.DateUtils
import com.vex.connect.core.domain.model.ActiveTransfer
import com.vex.connect.core.domain.model.FileState
import com.vex.connect.core.domain.model.TransferDirection
import com.vex.connect.core.domain.model.TransferPhase
import com.vex.connect.core.domain.model.TransferRecord
import com.vex.connect.core.domain.model.TransferStatus
import com.vex.connect.core.domain.util.formatBytes
import com.vex.connect.core.domain.util.formatEta
import com.vex.connect.core.domain.util.formatSpeed

/** "Sending to Desk PC", "Receiving from Desk PC". */
fun activeTitle(t: ActiveTransfer): String =
    if (t.direction == TransferDirection.Sent) "Sending to ${t.deviceName}" else "Receiving from ${t.deviceName}"

/** The file currently moving, with its position when there are several ("photo.jpg (2 of 5)"). */
fun activeFileLabel(t: ActiveTransfer): String {
    val cur = t.currentFile ?: return "${t.files.size} file${if (t.files.size == 1) "" else "s"}"
    return if (t.files.size > 1) "${cur.name} (${cur.index + 1} of ${t.files.size})" else cur.name
}

/** The second line: waiting, or "42% · 3.2 MB/s · 12 s left". Speed and time left are left out until they are reliable. */
fun activeDetail(t: ActiveTransfer): String {
    if (t.phase == TransferPhase.WaitingForPeer) return "Waiting for the PC to accept"
    val parts = mutableListOf("${t.percent}%")
    if (t.speedBytesPerSecond > 0) parts += formatSpeed(t.speedBytesPerSecond)
    if (t.etaSeconds != null) parts += "${formatEta(t.etaSeconds)} left"
    return parts.joinToString(" · ")
}

fun activeSize(t: ActiveTransfer): String = "${formatBytes(t.bytesDone)} of ${formatBytes(t.totalBytes)}"

/** Whether a finished file's row can say what went wrong. */
fun historyDetail(r: TransferRecord): String {
    val who = if (r.direction == TransferDirection.Sent) "to ${r.deviceName}" else "from ${r.deviceName}"
    val base = "$who · ${formatBytes(r.sizeBytes)}"
    return when {
        r.status == TransferStatus.Failed && !r.error.isNullOrBlank() -> "$base · ${r.error}"
        r.status == TransferStatus.Cancelled -> "$base · Cancelled"
        else -> base
    }
}

/** True while at least one file of the transfer is still moving or waiting. */
fun isBusy(t: ActiveTransfer): Boolean = t.files.any { it.state == FileState.Active || it.state == FileState.Waiting }

/** "5 minutes ago", "Yesterday", "12 March". */
fun whenText(millis: Long?, now: Long = System.currentTimeMillis()): String = when {
    millis == null -> ""
    now - millis < DateUtils.MINUTE_IN_MILLIS -> "Just now"
    else -> DateUtils.getRelativeTimeSpanString(millis, now, DateUtils.MINUTE_IN_MILLIS, DateUtils.FORMAT_ABBREV_RELATIVE).toString()
}
