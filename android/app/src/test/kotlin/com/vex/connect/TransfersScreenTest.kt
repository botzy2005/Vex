package com.vex.connect

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import com.vex.connect.core.designsystem.theme.VexTheme
import com.vex.connect.core.domain.model.ActiveFile
import com.vex.connect.core.domain.model.ActiveTransfer
import com.vex.connect.core.domain.model.FileState
import com.vex.connect.core.domain.model.IncomingOffer
import com.vex.connect.core.domain.model.OfferedFile
import com.vex.connect.core.domain.model.TransferDirection
import com.vex.connect.core.domain.model.TransferPhase
import com.vex.connect.core.domain.model.TransferRecord
import com.vex.connect.core.domain.model.TransferStatus
import com.vex.connect.core.domain.util.canRetry
import com.vex.connect.ui.PcChoice
import com.vex.connect.ui.TransfersUiState
import com.vex.connect.ui.transfers.TransfersContent
import com.vex.connect.ui.transfers.activeDetail
import com.vex.connect.ui.transfers.activeFileLabel
import com.vex.connect.ui.transfers.activeKey
import com.vex.connect.ui.transfers.activeSize
import com.vex.connect.ui.transfers.activeTitle
import com.vex.connect.ui.transfers.historyDetail
import com.vex.connect.ui.transfers.offerKey
import com.vex.connect.ui.transfers.recordKey
import com.vex.connect.ui.transfers.transfersListKeys
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

private fun file(i: Int, name: String, size: Long, done: Long, st: FileState) = ActiveFile(i, name, size, done, st)

private fun active(key: String = "k1", dir: TransferDirection = TransferDirection.Sent, phase: TransferPhase = TransferPhase.Active) = ActiveTransfer(
    key = key, deviceId = "d1", deviceName = "Desk PC", direction = dir, phase = phase,
    files = listOf(file(0, "a.jpg", 1_000_000, 1_000_000, FileState.Done), file(1, "b.mp4", 9_000_000, 3_000_000, FileState.Active)),
    bytesDone = 4_000_000, totalBytes = 10_000_000, speedBytesPerSecond = 2_000_000, etaSeconds = 3,
)

private fun record(id: Long, dir: TransferDirection, st: TransferStatus, src: String? = null, err: String? = null) = TransferRecord(
    id = id, deviceName = "Desk PC", fileName = "f$id.txt", sizeBytes = 2_000, direction = dir, status = st,
    startedAtMillis = 0, finishedAtMillis = 1, deviceId = "d1", error = err, sourceUri = src,
)

class TransferFormatTest {
    @Test fun titlesAndLabels() {
        assertEquals("Sending to Desk PC", activeTitle(active()))
        assertEquals("Receiving from Desk PC", activeTitle(active(dir = TransferDirection.Received)))
        assertEquals("b.mp4 (2 of 2)", activeFileLabel(active()))
    }

    @Test fun detailShowsSpeedAndTimeOnlyWhenKnown() {
        assertEquals("40% · 2.0 MB/s · 3 s left", activeDetail(active()))
        val fresh = active().copy(speedBytesPerSecond = 0, etaSeconds = null)
        assertEquals("40%", activeDetail(fresh))
        assertEquals("Waiting for the PC to accept", activeDetail(active(phase = TransferPhase.WaitingForPeer)))
        assertEquals("4.0 MB of 10.0 MB", activeSize(active()))
    }

    @Test fun historyExplainsFailuresAndCancellations() {
        assertEquals("to Desk PC · 2 kB", historyDetail(record(1, TransferDirection.Sent, TransferStatus.Completed)))
        assertEquals("from Desk PC · 2 kB · Disk full", historyDetail(record(2, TransferDirection.Received, TransferStatus.Failed, err = "Disk full")))
        assertEquals("to Desk PC · 2 kB · Cancelled", historyDetail(record(3, TransferDirection.Sent, TransferStatus.Cancelled)))
    }

    @Test fun retryIsOfferedOnlyForSentFilesWhoseSourceIsKnown() {
        assertTrue(canRetry(record(1, TransferDirection.Sent, TransferStatus.Failed, src = "content://x/1")))
        assertTrue(canRetry(record(2, TransferDirection.Sent, TransferStatus.Cancelled, src = "content://x/2")))
        assertFalse(canRetry(record(3, TransferDirection.Sent, TransferStatus.Failed, src = null)))
        assertFalse(canRetry(record(4, TransferDirection.Received, TransferStatus.Failed, src = "content://x/4")))
        assertFalse(canRetry(record(5, TransferDirection.Sent, TransferStatus.Completed, src = "content://x/5")))
    }
}

/** Running transfers, waiting offers and history share one lazy list: no two rows may share a key. */
class TransfersKeysTest {
    @Test fun sameIdInDifferentRowKindsDoesNotCollide() {
        val state = TransfersUiState(
            offers = listOf(IncomingOffer("1", "d1", "Desk PC", listOf(OfferedFile(0, "a", 1)))),
            active = listOf(active(key = "1")),
            items = listOf(record(1, TransferDirection.Sent, TransferStatus.Completed)),
            historyEmpty = false,
        )
        val keys = transfersListKeys(state)
        assertEquals(listOf(offerKey("1"), activeKey("1"), recordKey(1)), keys)
        assertEquals(keys.size, keys.toSet().size)
    }
}

/** Opens the real Transfers screen (no phone needed) with every kind of row. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w411dp-h4000dp")
class TransfersScreenTest {
    @get:Rule val rule = createComposeRule()

    private fun show(state: TransfersUiState, shared: Int = 0) {
        rule.setContent {
            VexTheme(darkTheme = true) {
                TransfersContent(
                    state = state, sharedCount = shared, contentPadding = PaddingValues(),
                    onFilter = {}, onClear = {}, onSend = { _, _ -> }, onSendShared = {}, onDropShared = {}, onCancel = {},
                    onAccept = {}, onDecline = {}, onRetry = {}, onDismissMessage = {}, onFolder = {}, onFolderAndAccept = { _, _ -> },
                )
            }
        }
    }

    @Test fun opensWithNothingAndExplainsHowToStart() {
        show(TransfersUiState())
        rule.onNodeWithText("No transfers yet").assertIsDisplayed()
        rule.onNodeWithText("Send files to a PC").assertIsDisplayed()
        rule.onNodeWithText("No folder chosen yet").assertIsDisplayed()
    }

    @Test fun everyFailureOfASendIsShownOnTheScreenAndCanBeDismissed() {
        // Each message the send path can post must be visible: nothing may fail silently after the picker closes.
        val messages = listOf(
            "Reconnecting to the PC…",
            "No PC was chosen for these files. Connect to a PC, then choose the files again.",
            "Could not reach the PC. Open VEX on the PC, make sure both are on the same Wi-Fi, then choose the files again.",
            "None of the chosen files could be read. The app that provides them may not allow access.",
            "Could not start the transfer (SecurityException: Permission Denial). Try again.",
        )
        var current by mutableStateOf(messages.first())
        rule.setContent {
            VexTheme(darkTheme = true) {
                TransfersContent(
                    state = TransfersUiState(message = current), sharedCount = 0, contentPadding = PaddingValues(),
                    onFilter = {}, onClear = {}, onSend = { _, _ -> }, onSendShared = {}, onDropShared = {}, onCancel = {},
                    onAccept = {}, onDecline = {}, onRetry = {}, onDismissMessage = {}, onFolder = {}, onFolderAndAccept = { _, _ -> },
                )
            }
        }
        for (text in messages) {
            current = text
            rule.waitForIdle()
            rule.onNodeWithText(text).assertIsDisplayed()
            rule.onNodeWithText("Dismiss").assertIsDisplayed()
        }
    }

    @Test fun opensWithAnOfferARunningTransferAndHistorySharingTheSameId() {
        show(
            TransfersUiState(
                offers = listOf(IncomingOffer("1", "d1", "Desk PC", listOf(OfferedFile(0, "report.pdf", 5_000_000)))),
                active = listOf(active(key = "1")),
                items = listOf(
                    record(1, TransferDirection.Sent, TransferStatus.Failed, src = "content://x/1", err = "Wi-Fi lost"),
                    record(2, TransferDirection.Received, TransferStatus.Completed),
                ),
                historyEmpty = false,
                connected = listOf(PcChoice("d1", "Desk PC")),
                folderChosen = false,
            ),
        )
        rule.onNodeWithText("Desk PC wants to send 1 file (5.0 MB)").assertIsDisplayed()
        rule.onNodeWithText("Choose folder and accept").assertIsDisplayed()
        rule.onNodeWithText("Sending to Desk PC").assertIsDisplayed()
        rule.onNodeWithText("40% · 2.0 MB/s · 3 s left").assertIsDisplayed()
        rule.onNodeWithText("Send again").assertIsDisplayed()
        rule.onNodeWithText("Choose files for Desk PC").assertIsDisplayed()
    }

    @Test fun sharedFilesAskWhichPc() {
        show(TransfersUiState(connected = listOf(PcChoice("d1", "Desk PC"))), shared = 3)
        rule.onNodeWithText("3 files shared from another app").assertIsDisplayed()
        rule.onNodeWithText("Send to Desk PC").assertIsDisplayed()
    }

    @Test fun sharedFilesWithNoConnectedPcSaySo() {
        show(TransfersUiState(), shared = 1)
        rule.onNodeWithText("1 file shared from another app").assertIsDisplayed()
        rule.onNodeWithText("No PC is connected. Open VEX on your PC; the files stay here until you choose where to send them.").assertIsDisplayed()
    }
}
