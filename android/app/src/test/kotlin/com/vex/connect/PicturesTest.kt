package com.vex.connect

import android.graphics.Bitmap
import android.graphics.Canvas
import android.util.Base64
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import com.vex.connect.core.designsystem.theme.VexTheme
import com.vex.connect.core.domain.model.ActiveFile
import com.vex.connect.core.domain.model.ActiveTransfer
import com.vex.connect.core.domain.model.ConnectionState
import com.vex.connect.core.domain.model.DeviceKind
import com.vex.connect.core.domain.model.DeviceLink
import com.vex.connect.core.domain.model.FileState
import com.vex.connect.core.domain.model.IncomingOffer
import com.vex.connect.core.domain.model.LinkPhase
import com.vex.connect.core.domain.model.OfferedFile
import com.vex.connect.core.domain.model.PairedDevice
import com.vex.connect.core.domain.model.TransferDirection
import com.vex.connect.core.domain.model.TransferPhase
import com.vex.connect.core.domain.model.TransferRecord
import com.vex.connect.core.domain.model.TransferStatus
import com.vex.connect.ui.HomeUiState
import com.vex.connect.ui.PcChoice
import com.vex.connect.ui.TransfersUiState
import com.vex.connect.ui.buildDevicesState
import com.vex.connect.ui.devices.DevicesContent
import com.vex.connect.ui.home.HomeContent
import com.vex.connect.ui.onboarding.OnboardingScreen
import com.vex.connect.ui.transfers.TransfersContent
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.ByteArrayOutputStream

/** Opens the screens at the size of a phone and uses them. On a build machine their pictures are printed as base64 lines. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w393dp-h852dp-xhdpi")
class PicturesTest {
    @get:Rule val rule = createAndroidComposeRule<ComponentActivity>()

    private val pc = PcChoice("d1", "Desk PC")
    private val offer = IncomingOffer("o1", "d1", "Desk PC", listOf(OfferedFile(0, "report.pdf", 5_000_000), OfferedFile(1, "slides.pptx", 12_000_000)))
    private val moving = ActiveTransfer(
        "a1", "d1", "Desk PC", TransferDirection.Sent, TransferPhase.Active,
        listOf(ActiveFile(0, "holiday.mp4", 90_000_000, 40_000_000, FileState.Active)), 40_000_000, 90_000_000, 21_000_000, 3,
    )

    private fun record(id: Long, name: String, dir: TransferDirection, st: TransferStatus, minutes: Long, error: String? = null) = TransferRecord(
        id = id, deviceName = "Desk PC", fileName = name, sizeBytes = 2_400_000, direction = dir, status = st, startedAtMillis = 0,
        finishedAtMillis = System.currentTimeMillis() - minutes * 60_000, deviceId = "d1", error = error, sourceUri = "content://x/$id",
    )
    private val history = listOf(
        record(1, "IMG_20260412_a_rather_long_name_of_a_picture.jpg", TransferDirection.Sent, TransferStatus.Completed, 0),
        record(2, "contract.pdf", TransferDirection.Received, TransferStatus.Completed, 34),
        record(3, "clip.mp4", TransferDirection.Sent, TransferStatus.Failed, 60 * 26, "Wi-Fi lost"),
    )

    private fun show(name: String, dark: Boolean = true, content: @Composable () -> Unit) {
        rule.setContent {
            VexTheme(darkTheme = dark) {
                CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onBackground) {
                    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) { content() }
                }
            }
        }
        picture(name)
    }

    private fun picture(name: String) {
        rule.waitForIdle()
        if (System.getenv("CI") == null) return
        rule.runOnUiThread {
            val view = rule.activity.window.decorView
            val bitmap = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
            view.draw(Canvas(bitmap))
            val out = ByteArrayOutputStream()
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
            Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP).chunked(8000).forEach { println("PICTURE $name $it") }
        }
    }

    @Test fun homeSendsOffersAndLeadsOn() {
        val asked = mutableListOf<String>()
        show("home") {
            HomeContent(
                HomeUiState(ConnectionState.Connected("Desk PC"), listOf(pc), listOf(offer), listOf(moving), history), PaddingValues(),
                onPair = {}, onTransfers = { asked += "transfers" }, onSend = { asked += it.id }, onRetry = {},
            )
        }
        rule.onNodeWithText("Send files").performClick()
        rule.onNodeWithText("Desk PC wants to send 2 files").performClick()
        assertEquals(listOf("d1", "transfers"), asked)
        rule.onNodeWithText("Just now").assertExists()
    }

    @Test fun homeBeforePairing() {
        var pair = 0
        show("home-new", dark = false) { HomeContent(HomeUiState(), PaddingValues(), onPair = { pair++ }, onTransfers = {}, onSend = {}, onRetry = {}) }
        rule.onNodeWithText("Pair a PC").performClick()
        assertEquals(1, pair)
        rule.onNodeWithText("Send files").assertDoesNotExist()
    }

    @Test fun transfers() = show("transfers") {
        TransfersContent(
            TransfersUiState(offers = listOf(offer), active = listOf(moving), items = history, historyEmpty = false, connected = listOf(pc), folderChosen = true, folderLabel = "Download/VEX"),
            sharedCount = 0, contentPadding = PaddingValues(), onFilter = {}, onClear = {}, onSend = { _, _ -> }, onSendShared = {}, onDropShared = {}, onCancel = {},
            onAccept = {}, onDecline = {}, onRetry = {}, onDismissMessage = {}, onFolder = {}, onFolderAndAccept = { _, _ -> },
        )
    }

    @Test fun devicesKeepsItsRareActionsInAMenu() {
        val asked = mutableListOf<String>()
        val state = buildDevicesState(
            listOf(PairedDevice("d1", "Desk PC", DeviceKind.Windows, 1L, System.currentTimeMillis()), PairedDevice("d2", "Laptop", DeviceKind.Windows, 1L, null)),
            mapOf("d1" to DeviceLink(phase = LinkPhase.Connected), "d2" to DeviceLink(held = true)), emptyList(), null, null,
        ) { "ab12-cd34" }
        show("devices") {
            DevicesContent(state, PaddingValues(), onPair = {}, onRename = { _, _ -> true }, onToggle = { asked += it.device.id }, onRemove = {}, onDismissNotice = {})
        }
        rule.onNodeWithText("Reconnect").performClick()
        rule.onNodeWithContentDescription("Options for Desk PC").performClick()
        rule.onNodeWithText("Rename").assertIsDisplayed()
        rule.onNodeWithText("Remove").assertIsDisplayed()
        rule.onNodeWithText("Disconnect").performClick()
        assertEquals(listOf("d2", "d1"), asked)
    }

    @Test fun introduction() {
        var done = 0
        show("introduction") { OnboardingScreen(onDone = { done++ }) }
        rule.onNodeWithText("Skip").performClick()
        assertEquals(1, done)
    }
}
