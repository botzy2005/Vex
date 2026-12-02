package com.vex.connect

import com.vex.connect.core.domain.model.DeviceLink
import com.vex.connect.core.domain.model.LinkPhase
import com.vex.connect.ui.awaitConnected
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

private const val PC = "9673f611a095b08f3e78bb3e801969b0"

private fun up() = DeviceLink(phase = LinkPhase.Connected)
private fun down() = DeviceLink(phase = LinkPhase.Connecting)

/**
 * A file chosen in Android's picker comes back while the link to the PC may still be reconnecting. The send waits for the
 * link (and says so) instead of being dropped.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class SendFlowTest {
    @Test fun anAlreadyConnectedPcIsUsedAtOnce() = runTest {
        val links = MutableStateFlow(mapOf(PC to up()))
        assertTrue(awaitConnected(links, PC, 10_000))
        assertEquals("no waiting was needed", 0L, testScheduler.currentTime)
    }

    @Test fun aLinkThatComesBackWhilePickerResultIsHandledIsWaitedFor() = runTest {
        // The state right after the picker closed: the app was stopped, so no PC is connected yet.
        val links = MutableStateFlow(emptyMap<String, DeviceLink>())
        launch {
            delay(3_000)
            links.value = mapOf(PC to down())
            delay(1_500)
            links.value = mapOf(PC to up())
        }
        assertTrue(awaitConnected(links, PC, 10_000))
        assertEquals(4_500L, testScheduler.currentTime)
    }

    @Test fun aPcThatNeverComesBackIsReportedAfterTheTimeout() = runTest {
        val links = MutableStateFlow(mapOf(PC to down()))
        assertFalse(awaitConnected(links, PC, 10_000))
        assertEquals(10_000L, testScheduler.currentTime)
    }

    @Test fun anotherPcBeingConnectedDoesNotCount() = runTest {
        val links = MutableStateFlow(mapOf("other" to up()))
        assertFalse(awaitConnected(links, PC, 5_000))
    }
}
