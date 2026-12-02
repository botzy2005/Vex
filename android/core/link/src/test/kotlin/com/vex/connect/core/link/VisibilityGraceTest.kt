package com.vex.connect.core.link

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The links must survive the file picker: leaving the screen briefly closes nothing. */
@OptIn(ExperimentalCoroutinesApi::class)
class VisibilityGraceTest {
    private class Probe(scope: TestScope, grace: Long = 20_000) {
        var parked = 0
        var resumed = 0
        val grace = VisibilityGrace(scope, grace, { parked++ }, { resumed++ })
    }

    @Test fun beforeTheFirstVisitTheLinksAreParked() = runTest {
        val p = Probe(this)
        assertTrue(p.grace.parked)
        assertEquals(0, p.resumed)
    }

    @Test fun comingToTheScreenOpensTheLinks() = runTest {
        val p = Probe(this)
        p.grace.setVisible(true)
        assertFalse(p.grace.parked)
        assertEquals(1, p.resumed)
    }

    @Test fun thePickerRoundTripNeverClosesTheLinks() = runTest {
        // Reproduces the Stage 3 bug: the file picker stops the activity, the result arrives right after it starts again.
        val p = Probe(this)
        p.grace.setVisible(true)
        p.grace.setVisible(false) // the picker opens
        advanceTimeBy(5_000) // the user chooses a file
        runCurrent()
        assertFalse("links must still be open while the picker is on screen", p.grace.parked)
        p.grace.setVisible(true) // the picker closes
        advanceTimeBy(60_000)
        runCurrent()
        assertEquals("nothing was closed", 0, p.parked)
        assertEquals("nothing needed reopening", 1, p.resumed)
        assertFalse(p.grace.parked)
    }

    @Test fun leavingForLongerThanTheGraceClosesTheLinksAndReturningReopensThem() = runTest {
        val p = Probe(this)
        p.grace.setVisible(true)
        p.grace.setVisible(false)
        advanceTimeBy(19_999)
        runCurrent()
        assertEquals(0, p.parked)
        advanceTimeBy(2)
        runCurrent()
        assertEquals(1, p.parked)
        assertTrue(p.grace.parked)
        p.grace.setVisible(true)
        assertEquals(2, p.resumed)
        assertFalse(p.grace.parked)
    }

    @Test fun repeatedQuickSwitchesCloseNothing() = runTest {
        val p = Probe(this)
        p.grace.setVisible(true)
        repeat(10) {
            p.grace.setVisible(false)
            advanceTimeBy(3_000)
            runCurrent()
            p.grace.setVisible(true)
        }
        advanceTimeBy(100_000)
        runCurrent()
        assertEquals(0, p.parked)
        assertEquals(1, p.resumed)
    }
}
