package com.vex.connect.core.link

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Decides when the app counts as really gone.
 *
 * Android's own file picker, the share sheet and the camera are separate screens. While one is open VEX Connect is
 * "stopped", and it is stopped again for a moment when the user switches apps. Closing every PC link at that instant
 * meant that a picked file came back to a phone that was offline: the result arrived while the links were still
 * reconnecting, and the send was dropped without a word. The links are now kept for [graceMs] after the app leaves the
 * screen and only closed if it has not come back by then.
 *
 * Not thread-safe by itself: call [setVisible] from one thread (the main thread, from onStart and onStop).
 */
class VisibilityGrace(
    private val scope: CoroutineScope,
    private val graceMs: Long,
    private val onParked: () -> Unit,
    private val onResumed: () -> Unit,
) {
    private var pending: Job? = null

    /**
     * True before the app has ever been on screen and after the grace period ran out (links closed); false while the app is on
     * screen or still within the grace period.
     */
    @Volatile var parked: Boolean = true
        private set

    fun setVisible(on: Boolean) {
        pending?.cancel()
        pending = null
        if (on) {
            // Resuming within the grace period changes nothing (the links never closed); after it, they are reopened.
            val wasParked = parked
            parked = false
            if (wasParked) onResumed()
        } else {
            pending = scope.launch {
                delay(graceMs)
                parked = true
                onParked()
            }
        }
    }
}
