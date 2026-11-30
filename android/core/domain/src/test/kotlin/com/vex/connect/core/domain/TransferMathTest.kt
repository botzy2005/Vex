package com.vex.connect.core.domain

import com.vex.connect.core.domain.model.ActiveFile
import com.vex.connect.core.domain.model.ActiveTransfer
import com.vex.connect.core.domain.model.FileState
import com.vex.connect.core.domain.model.IncomingOffer
import com.vex.connect.core.domain.model.OfferedFile
import com.vex.connect.core.domain.model.TransferDirection
import com.vex.connect.core.domain.model.TransferPhase
import com.vex.connect.core.domain.model.TransferRecord
import com.vex.connect.core.domain.model.TransferStatus
import com.vex.connect.core.domain.model.percentOf
import com.vex.connect.core.domain.util.SpeedMeter
import com.vex.connect.core.domain.util.canRetry
import com.vex.connect.core.domain.util.formatEta
import com.vex.connect.core.domain.util.hasRoomFor
import com.vex.connect.core.domain.util.isUnfinished
import com.vex.connect.core.domain.util.nextPhoneTransferId
import com.vex.connect.core.domain.util.resumeOffset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TransferMathTest {
    @Test fun speedFollowsTheRecentWindow() {
        val m = SpeedMeter(windowMillis = 4_000)
        assertEquals(0L, m.bytesPerSecond())
        m.add(0, 0)
        assertEquals("one sample is not enough", 0L, m.bytesPerSecond())
        m.add(200, 200_000)
        assertEquals("under half a second is too little data", 0L, m.bytesPerSecond())
        m.add(1_000, 1_000_000)
        assertEquals(1_000_000L, m.bytesPerSecond())
        // it slows down: after the window passes only the new rate counts
        m.add(6_000, 1_500_000)
        m.add(10_000, 1_900_000)
        assertEquals(100_000L, m.bytesPerSecond())
    }

    @Test fun etaIsNullWhenStalledOrUnknown() {
        val m = SpeedMeter()
        assertNull(m.etaSeconds(1_000))
        m.add(0, 0)
        m.add(2_000, 2_000_000)
        assertEquals(1_000_000L, m.bytesPerSecond())
        assertEquals(5L, m.etaSeconds(5_000_000))
        assertEquals("rounds up", 1L, m.etaSeconds(1))
        m.add(10_000, 2_000_000) // nothing moved for 8 s
        assertNull(m.etaSeconds(5_000_000))
    }

    @Test fun aRestartedCounterStartsAgain() {
        val m = SpeedMeter()
        m.add(0, 0); m.add(1_000, 1_000)
        m.add(2_000, 0) // bytes went backwards (a new file or a resume)
        assertEquals(0L, m.bytesPerSecond())
    }

    @Test fun etaText() {
        assertEquals("", formatEta(null))
        assertEquals("12 s", formatEta(12))
        assertEquals("3 min 5 s", formatEta(185))
        assertEquals("1 h 4 min", formatEta(3_840))
        assertEquals("", formatEta(-1))
    }

    @Test fun resumeOnlyFromAPartialThatFits() {
        assertEquals(0L, resumeOffset(null, 100))
        assertEquals(0L, resumeOffset(0, 100))
        assertEquals(40L, resumeOffset(40, 100))
        assertEquals(100L, resumeOffset(100, 100))
        assertEquals("longer than the file is wrong", 0L, resumeOffset(101, 100))
    }

    @Test fun percentIsClamped() {
        assertEquals(0, percentOf(0, 0))
        assertEquals(100, percentOf(5, 0))
        assertEquals(50, percentOf(50, 100))
        assertEquals(100, percentOf(500, 100))
        assertEquals(0, percentOf(-5, 100))
        assertEquals(33, percentOf(1, 3))
    }

    private fun record(dir: TransferDirection, st: TransferStatus, uri: String? = "content://x", dev: String = "d") = TransferRecord(
        1, "PC", "a", 1, dir, st, 0, 1, deviceId = dev, sourceUri = uri,
    )

    @Test fun retryOnlyWhenItIsSafe() {
        assertTrue(canRetry(record(TransferDirection.Sent, TransferStatus.Failed)))
        assertTrue(canRetry(record(TransferDirection.Sent, TransferStatus.Cancelled)))
        assertFalse("received files cannot be re-requested from the phone", canRetry(record(TransferDirection.Received, TransferStatus.Failed)))
        assertFalse(canRetry(record(TransferDirection.Sent, TransferStatus.Completed)))
        assertFalse("no known source", canRetry(record(TransferDirection.Sent, TransferStatus.Failed, uri = null)))
        assertFalse("rows from older versions have no device", canRetry(record(TransferDirection.Sent, TransferStatus.Failed, dev = "")))
    }

    @Test fun unfinishedStatuses() {
        assertTrue(isUnfinished(TransferStatus.Queued) && isUnfinished(TransferStatus.InProgress) && isUnfinished(TransferStatus.Paused))
        assertFalse(isUnfinished(TransferStatus.Completed) || isUnfinished(TransferStatus.Failed) || isUnfinished(TransferStatus.Cancelled))
    }

    @Test fun phoneIdsAreOdd() {
        assertEquals(listOf(1, 3, 5), (0..2).map(::nextPhoneTransferId))
        assertTrue((0..1000).all { nextPhoneTransferId(it) % 2 == 1 })
    }

    @Test fun roomCheckAllowsUnknownSpace() {
        assertTrue(hasRoomFor(1_000, null))
        assertTrue(hasRoomFor(1_000, 1_000 + 64L * 1024 * 1024))
        assertFalse(hasRoomFor(1_000, 1_000))
    }

    @Test fun transferSummaries() {
        val files = listOf(
            ActiveFile(0, "a", 100, 100, FileState.Done),
            ActiveFile(1, "b", 100, 30, FileState.Active),
            ActiveFile(2, "c", 100, 0, FileState.Waiting),
        )
        val t = ActiveTransfer("d:1", "d", "PC", TransferDirection.Sent, TransferPhase.Active, files, 130, 300, 10, 17)
        assertEquals(43, t.percent)
        assertEquals("b", t.currentFile?.name)
        assertEquals(1, t.filesDone)
        val offer = IncomingOffer("d:2", "d", "PC", listOf(OfferedFile(0, "a", 5), OfferedFile(1, "b", 7)))
        assertEquals(12L, offer.totalBytes)
    }
}
