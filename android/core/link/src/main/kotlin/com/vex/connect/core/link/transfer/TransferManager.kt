package com.vex.connect.core.link.transfer

import com.vex.connect.core.domain.model.ActiveFile
import com.vex.connect.core.domain.model.ActiveTransfer
import com.vex.connect.core.domain.model.FileState
import com.vex.connect.core.domain.model.IncomingOffer
import com.vex.connect.core.domain.model.OfferedFile
import com.vex.connect.core.domain.model.PickedFile
import com.vex.connect.core.domain.model.TransferDirection
import com.vex.connect.core.domain.model.TransferPhase
import com.vex.connect.core.domain.model.TransferRecord
import com.vex.connect.core.domain.model.TransferStatus
import com.vex.connect.core.domain.repository.SettingsRepository
import com.vex.connect.core.domain.repository.TransferRepository
import com.vex.connect.core.domain.util.SpeedMeter
import com.vex.connect.core.domain.util.hasRoomFor
import com.vex.connect.core.domain.util.nextPhoneTransferId
import com.vex.connect.core.domain.util.resumeOffset
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import uniffi.vex_link_ffi.AcceptFileInfo
import uniffi.vex_link_ffi.IncomingMessage
import uniffi.vex_link_ffi.OfferFileInfo
import uniffi.vex_link_ffi.SessionMessage

/** What the transfer logic needs from a live, encrypted link to one PC. Implemented by [com.vex.connect.core.link.LinkManager]. */
interface TransferLink {
    /** The session version the PC announced. File transfer needs 2. */
    val peerProtocol: Int
    /** Seals and writes a control message (in order with every other message on the link). */
    fun control(message: SessionMessage)
    fun chunk(id: Int, idx: Int, offset: Long, data: ByteArray)
}

const val TRANSFER_PROTOCOL = 2
/**
 * The reason both sides put in a Cancel message when the user cancelled on purpose (the PC uses the same text). A Cancel with
 * any other reason means "stopped because something went wrong" and is shown as failed, with that reason, on both screens.
 */
const val USER_CANCEL = "Cancelled"
const val MAX_ACTIVE_PER_DEVICE = 3
const val MAX_FILES_PER_OFFER = 100
private const val CHUNK = 32 * 1024
private const val PUBLISH_EVERY_MS = 150L
private const val OFFER_WAIT_MS = 120_000L
private const val LOST = "The connection to the PC was lost. Try again to continue where it stopped."

/**
 * Runs file transfers over the encrypted links. One manager for the whole app.
 *
 * Sending (phone to PC): offer, wait for the PC's user to accept, then each file in order: read in 32 KiB pieces, never more
 * than 1 MiB unacknowledged, hash while reading, FileDone with the SHA-256, wait for the PC's verdict.
 * Receiving (PC to phone): the offer waits for the user. On accept each file is written to `<name>.<key>.vexpart` in the chosen
 * folder, hashed while written, and renamed to its final name only when the checksum matches. A cancel deletes the unfinished
 * file; a lost connection keeps it so the next try can continue.
 *
 * Reading of incoming messages happens on the link's reader thread (the `on...` functions); sending runs in coroutines.
 */
class TransferManager(
    private val scope: CoroutineScope,
    private val transfers: TransferRepository,
    private val settings: SettingsRepository,
    private val files: FileStore,
    private val core: TransferCore,
    private val clockMillis: () -> Long = System::currentTimeMillis,
    private val acceptWaitMs: Long = 150_000L,
    private val resultWaitMs: Long = 120_000L,
    private val offerWaitMs: Long = OFFER_WAIT_MS,
) {
    private val _active = MutableStateFlow<List<ActiveTransfer>>(emptyList())
    val active: StateFlow<List<ActiveTransfer>> = _active.asStateFlow()

    private val _offers = MutableStateFlow<List<IncomingOffer>>(emptyList())
    val offers: StateFlow<List<IncomingOffer>> = _offers.asStateFlow()

    private val _message = MutableStateFlow<String?>(null)
    /** A short message for the screen after something was refused or ended (for example "Too many transfers at once"). */
    val message: StateFlow<String?> = _message.asStateFlow()
    fun clearMessage() { _message.value = null }
    /** Shows a message on the Transfers screen (used for problems that happen before a transfer exists). */
    fun postMessage(text: String) { _message.value = text }

    private sealed interface Ev {
        data class Accepted(val files: List<AcceptFileInfo>) : Ev
        data class Declined(val reason: String) : Ev
        data class Ack(val idx: Int, val offset: Long) : Ev
        data class Result(val idx: Int, val ok: Boolean, val reason: String?) : Ev
        /** The PC sent Cancel. [byUser]: it carried the user-cancel reason (a deliberate cancel), not a problem report. */
        data class Cancelled(val reason: String, val byUser: Boolean) : Ev
        data object Lost : Ev
    }

    private class Spec(val index: Int, val name: String, val size: Long, val modified: Long?, val sourceUri: String?)

    private class CurFile(val state: ReceiveState, val out: OutputStream, val partial: String)

    private inner class Xfer(
        val key: String,
        val link: TransferLink,
        val deviceId: String,
        val deviceName: String,
        val id: Int,
        val dir: TransferDirection,
        val specs: List<Spec>,
    ) {
        val startedAt = clockMillis()
        val group = (startedAt shl 12) or (id.toLong() and 0xFFF)
        val done = LongArray(specs.size)
        val states = Array(specs.size) { FileState.Waiting }
        val rows = LongArray(specs.size)
        val meter = SpeedMeter()
        @Volatile var phase = TransferPhase.WaitingForPeer
        @Volatile var finished = false
        var lastPublish = 0L
        val events = Channel<Ev>(Channel.UNLIMITED)
        var job: Job? = null

        // receiving only
        var folder: String? = null
        var resume = LongArray(specs.size)
        var partials: List<String> = emptyList()
        var next = 0
        var cur: CurFile? = null
        var failed = 0
        var lastReason: String? = null

        val total: Long get() = specs.sumOf { it.size }
        val bytes: Long get() = done.sum()
    }

    private val links = ConcurrentHashMap<String, TransferLink>()
    private val names = ConcurrentHashMap<String, String>()
    private val xfers = ConcurrentHashMap<String, Xfer>()
    /** An offer waiting for the user. [modified] (per file) is what makes resuming a download safe. */
    private class PendingOffer(val deviceId: String, val offer: IncomingOffer, val modified: List<Long?>)
    private val pending = ConcurrentHashMap<String, PendingOffer>()
    private val idCounter = AtomicInteger(0)

    /** Database writes run one after another in order, so a row always exists before it is finished. */
    private val dbQueue = Channel<suspend () -> Unit>(Channel.UNLIMITED)

    init {
        scope.launch(Dispatchers.IO) { for (op in dbQueue) runCatching { op() } }
    }

    /** Rows left unfinished by an earlier run of the app can never finish: mark them failed. Call once at startup. */
    suspend fun recoverAfterRestart() {
        transfers.failUnfinished(clockMillis(), "The app was closed before this finished.")
    }

    // ------------------------------------------------------------ links

    fun attach(deviceId: String, deviceName: String, link: TransferLink) {
        links[deviceId] = link
        names[deviceId] = deviceName
    }

    /** The link to this PC ended: running transfers fail (partial downloads are kept), waiting offers disappear. */
    fun detach(deviceId: String, link: TransferLink) {
        if (!links.remove(deviceId, link)) return
        pending.entries.filter { it.value.deviceId == deviceId }.forEach { pending.remove(it.key) }
        publishOffers()
        xfers.values.filter { it.deviceId == deviceId && !it.finished }.forEach { x ->
            synchronized(x) {
                x.events.trySend(Ev.Lost)
                x.job?.cancel()
                closeCurrent(x, keepPartial = true)
                end(x, TransferStatus.Failed, LOST)
            }
        }
    }

    fun hasActive(deviceId: String): Boolean = xfers.values.any { it.deviceId == deviceId && !it.finished }
    fun hasAnyActive(): Boolean = xfers.values.any { !it.finished }

    // ------------------------------------------------------------ sending (phone to PC)

    /** Offers [picked] to the PC. Returns an explanation when it cannot start, or null when the transfer began. */
    fun send(deviceId: String, picked: List<PickedFile>): String? {
        val link = links[deviceId] ?: return "This PC is not connected."
        if (link.peerProtocol < TRANSFER_PROTOCOL) return "VEX on this PC is too old for file transfer. Update VEX on the PC."
        if (picked.isEmpty()) return "No files were chosen."
        if (picked.size > MAX_FILES_PER_OFFER) return "Choose at most $MAX_FILES_PER_OFFER files at a time."
        if (xfers.values.count { it.deviceId == deviceId && !it.finished } >= MAX_ACTIVE_PER_DEVICE) {
            return "Too many transfers at once. Wait for one to finish."
        }
        val id = nextPhoneTransferId(idCounter.getAndIncrement())
        val infos = picked.mapIndexed { i, p -> OfferFileInfo(i, p.name, p.size, p.modifiedMillis) }
        try {
            core.validateOffer(id, infos, true)
        } catch (e: Exception) {
            return "These files cannot be sent (a file may be larger than 20 GB)."
        }
        val specs = picked.mapIndexed { i, p -> Spec(i, p.name, p.size, p.modifiedMillis, p.uri) }
        val x = Xfer("$deviceId:$id", link, deviceId, names[deviceId] ?: "PC", id, TransferDirection.Sent, specs)
        xfers[x.key] = x
        queueRows(x)
        publish(x, force = true)
        x.job = scope.launch(Dispatchers.IO) { runSend(x, infos) }
        return null
    }

    private sealed interface SendStop {
        data object Cancelled : SendStop
        /** The user cancelled on the PC: recorded as cancelled (not failed), the same word the PC shows. */
        data class RemoteCancelled(val reason: String) : SendStop
        data class Declined(val reason: String) : SendStop
        data class Failed(val reason: String) : SendStop
    }

    private class StopException(val stop: SendStop) : Exception()

    /** A deliberate cancel on the PC ends as cancelled; a Cancel that reports a problem ends as failed with its reason. */
    private fun cancelStop(e: Ev.Cancelled): SendStop =
        if (e.byUser) SendStop.RemoteCancelled(e.reason.ifBlank { "Cancelled on the PC." }) else SendStop.Failed(e.reason)

    private suspend fun runSend(x: Xfer, infos: List<OfferFileInfo>) {
        try {
            x.link.control(SessionMessage.Offer(x.id, infos))
            val accepted = awaitAccept(x)
            val ok = accepted.size == x.specs.size && accepted.withIndex().all { (i, a) -> a.idx == i && a.resumeFrom in 0..x.specs[i].size }
            if (!ok) throw StopException(SendStop.Failed("The PC's answer did not match the offer."))
            synchronized(x) { x.phase = TransferPhase.Active }
            publish(x, force = true)
            var failedFiles = 0
            for (spec in x.specs) {
                if (!sendOne(x, spec, accepted[spec.index].resumeFrom)) failedFiles++
            }
            if (failedFiles == 0) end(x, TransferStatus.Completed, null)
            else end(x, TransferStatus.Failed, "$failedFiles of ${x.specs.size} file${if (x.specs.size == 1) "" else "s"} did not arrive.")
        } catch (e: CancellationException) {
            throw e
        } catch (e: StopException) {
            when (val s = e.stop) {
                SendStop.Cancelled -> {}
                is SendStop.RemoteCancelled -> end(x, TransferStatus.Cancelled, s.reason)
                is SendStop.Declined -> end(x, TransferStatus.Failed, s.reason.ifBlank { "The PC declined." })
                is SendStop.Failed -> {
                    runCatching { x.link.control(SessionMessage.Cancel(x.id, s.reason.take(200))) }
                    end(x, TransferStatus.Failed, s.reason)
                }
            }
        } catch (e: IOException) {
            runCatching { x.link.control(SessionMessage.Cancel(x.id, "Could not read the file")) }
            end(x, TransferStatus.Failed, "Could not read a file: ${e.message ?: "it may have been moved or deleted"}.")
        } catch (e: Exception) {
            end(x, TransferStatus.Failed, LOST)
        }
    }

    /** Waits up to [ms] for an event that [pick] turns into a value. [pick] may throw to end the transfer. */
    private suspend fun <T : Any> awaitEvent(x: Xfer, ms: Long, pick: (Ev) -> T?): T? = withTimeoutOrNull(ms) {
        var found: T? = null
        while (found == null) found = pick(x.events.receive())
        found
    }

    private fun stopOn(e: Ev) {
        when (e) {
            is Ev.Cancelled -> throw StopException(cancelStop(e))
            is Ev.Declined -> throw StopException(SendStop.Declined(e.reason))
            Ev.Lost -> throw StopException(SendStop.Failed(LOST))
            else -> {}
        }
    }

    private suspend fun awaitAccept(x: Xfer): List<AcceptFileInfo> {
        val ev = awaitEvent(x, acceptWaitMs) { e -> stopOn(e); (e as? Ev.Accepted) }
            ?: throw StopException(SendStop.Failed("The PC did not answer. Open VEX on the PC and try again."))
        return ev.files
    }

    /** Returns whether the PC confirmed the file. */
    private suspend fun sendOne(x: Xfer, spec: Spec, resume: Long): Boolean {
        val uri = spec.sourceUri ?: throw StopException(SendStop.Failed("The file is no longer available."))
        val current = files.stat(uri)
        if (current == null || current.size != spec.size) {
            throw StopException(SendStop.Failed("${spec.name} changed after it was selected. Select it again."))
        }
        files.openRead(uri).use { input ->
            val sender = core.newSender(spec.size)
            if (resume > 0) {
                skipBytes(input, sender, resume)
                synchronized(x) { x.done[spec.index] = resume }
            }
            synchronized(x) { x.states[spec.index] = FileState.Active }
            markStarted(x, spec.index)
            publish(x, force = true)
            val buf = ByteArray(CHUNK)
            while (true) {
                currentCoroutineContext().ensureActive()
                drainAcks(x, spec, sender)
                val n = sender.nextLen()
                if (n != null) {
                    readFully(input, buf, n)
                    val data = if (n == buf.size) buf else buf.copyOf(n)
                    val offset = sender.sentChunk(data)
                    x.link.chunk(x.id, spec.index, offset, data)
                    synchronized(x) { x.done[spec.index] = offset + n }
                    publish(x, force = false)
                    continue
                }
                if (sender.isDone()) break
                // The window is full: wait for the PC to confirm some of it.
                handleSendEvent(x, spec, sender, x.events.receive())
            }
            val sha = sender.finish()
            x.link.control(SessionMessage.FileDone(x.id, spec.index, sha))
            return awaitResult(x, spec)
        }
    }

    private fun drainAcks(x: Xfer, spec: Spec, sender: SendState) {
        while (true) {
            val e = x.events.tryReceive().getOrNull() ?: return
            handleSendEvent(x, spec, sender, e)
        }
    }

    private fun handleSendEvent(x: Xfer, spec: Spec, sender: SendState, e: Ev) {
        when (e) {
            is Ev.Ack -> if (e.idx == spec.index) {
                try { sender.onAck(e.offset) } catch (ex: Exception) {
                    throw StopException(SendStop.Failed("The PC acknowledged data it was never sent."))
                }
            }
            is Ev.Cancelled -> throw StopException(cancelStop(e))
            is Ev.Declined -> throw StopException(SendStop.Declined(e.reason))
            Ev.Lost -> throw StopException(SendStop.Failed(LOST))
            else -> {}
        }
    }

    private suspend fun awaitResult(x: Xfer, spec: Spec): Boolean {
        val r = awaitEvent(x, resultWaitMs) { e -> stopOn(e); (e as? Ev.Result)?.takeIf { it.idx == spec.index } }
            ?: throw StopException(SendStop.Failed("The PC did not confirm the file."))
        synchronized(x) {
            if (r.ok) {
                x.done[spec.index] = spec.size
                x.states[spec.index] = FileState.Done
            } else {
                x.states[spec.index] = FileState.Failed
                x.lastReason = r.reason?.take(200)
            }
        }
        finishRow(x, spec.index, if (r.ok) TransferStatus.Completed else TransferStatus.Failed, if (r.ok) null else (r.reason?.take(200) ?: "The PC could not save the file."))
        publish(x, force = true)
        return r.ok
    }

    private fun skipBytes(input: InputStream, sender: SendState, count: Long) {
        val piece = ByteArray(1 shl 20)
        var left = count
        while (left > 0) {
            val n = minOf(left, piece.size.toLong()).toInt()
            readFully(input, piece, n)
            sender.skip(if (n == piece.size) piece else piece.copyOf(n))
            left -= n
        }
    }

    private fun readFully(input: InputStream, buf: ByteArray, n: Int) {
        var read = 0
        while (read < n) {
            val r = input.read(buf, read, n - read)
            if (r < 0) throw StopException(SendStop.Failed("A file ended earlier than expected. It may have changed."))
            read += r
        }
    }

    // ------------------------------------------------------------ receiving (PC to phone)

    /** The PC offers files. Called on the link's reader thread. */
    private fun onOffer(deviceId: String, m: SessionMessage.Offer) {
        val link = links[deviceId] ?: return
        val key = "$deviceId:${m.id}"
        fun decline(reason: String) {
            runCatching { link.control(SessionMessage.Decline(m.id, reason)) }
        }
        val valid = try {
            core.validateOffer(m.id, m.files, false)
        } catch (e: Exception) {
            decline("That offer is not valid.")
            return
        }
        if (xfers.containsKey(key) || pending.containsKey(key)) {
            decline("That transfer is already in progress.")
            return
        }
        val busy = xfers.values.count { it.deviceId == deviceId && !it.finished } + pending.values.count { it.deviceId == deviceId }
        if (busy >= MAX_ACTIVE_PER_DEVICE) {
            decline("Too many transfers at once. Wait for one to finish.")
            return
        }
        val offer = IncomingOffer(key, deviceId, names[deviceId] ?: "PC", valid.map { OfferedFile(it.idx, it.name, it.size) })
        pending[key] = PendingOffer(deviceId, offer, valid.map { it.modified })
        publishOffers()
        scope.launch {
            delay(offerWaitMs)
            if (pending.remove(key) != null) {
                decline("Nobody answered in time.")
                publishOffers()
            }
        }
    }

    /** The user chose Accept. Returns an explanation when it cannot start. */
    suspend fun accept(key: String): String? {
        val entry = pending[key] ?: return "That offer is no longer available."
        val deviceId = entry.deviceId
        val offer = entry.offer
        val link = links[deviceId] ?: run { pending.remove(key); publishOffers(); return "The PC is no longer connected." }
        val id = key.substringAfterLast(':').toInt()
        val folder = settings.settings.first().receiveFolderUri
        fun refuse(reason: String): String {
            pending.remove(key); publishOffers()
            runCatching { link.control(SessionMessage.Decline(id, reason)) }
            return reason
        }
        if (folder == null || !files.canWrite(folder)) return refuse("Choose a folder to save received files in first.")
        val specs = offer.files.map { Spec(it.index, it.name, it.size, entry.modified.getOrNull(it.index), null) }
        val total = offer.totalBytes
        val x = Xfer(key, link, deviceId, offer.deviceName, id, TransferDirection.Received, specs)
        x.folder = folder
        // Unfinished downloads of the same files continue where they stopped.
        // Identical files in one offer (same name, size and time) each need their own partial file.
        val partials = specs.mapIndexed { i, s ->
            val occurrence = specs.subList(0, i).count { o -> o.name == s.name && o.size == s.size && o.modified == s.modified }
            core.partialName(s.name, deviceId, s.size, s.modified, occurrence)
        }
        val resume = LongArray(specs.size)
        for ((i, s) in specs.withIndex()) {
            val len = if (s.modified != null) files.partialSize(folder, partials[i]) else null
            val usable = resumeOffset(len, s.size)
            if (len != null && usable == 0L) files.deletePartial(folder, partials[i])
            resume[i] = usable
        }
        val need = specs.indices.sumOf { specs[it].size - resume[it] }
        if (!hasRoomFor(need, files.freeBytes(folder))) {
            return refuse("Not enough free space on this phone for ${total / 1_000_000} MB.")
        }
        x.partials = partials
        x.resume = resume
        pending.remove(key)
        publishOffers()
        specs.indices.forEach { x.done[it] = resume[it] }
        x.phase = TransferPhase.Active
        xfers[key] = x
        queueRows(x)
        publish(x, force = true)
        runCatching {
            link.control(SessionMessage.Accept(id, specs.indices.map { AcceptFileInfo(it, resume[it]) }))
        }.onFailure { synchronized(x) { end(x, TransferStatus.Failed, LOST) } }
        return null
    }

    fun decline(key: String) {
        val deviceId = pending.remove(key)?.deviceId ?: return
        publishOffers()
        val id = key.substringAfterLast(':').toIntOrNull() ?: return
        runCatching { links[deviceId]?.control(SessionMessage.Decline(id, "Declined on the phone.")) }
    }

    private fun onChunk(deviceId: String, c: IncomingMessage.Chunk) {
        val x = xfers["$deviceId:${c.id}"] ?: return
        synchronized(x) {
            if (x.finished || x.dir != TransferDirection.Received) return
            if (c.idx < x.next) return // a straggler from a file that already finished
            if (c.idx != x.next || c.idx >= x.specs.size) return abort(x, "The PC sent data for the wrong file.", keep = true)
            try {
                if (x.cur == null) begin(x, c.idx)
                val cur = x.cur!!
                cur.state.accept(c.offset, c.data)
                cur.out.write(c.data)
                x.done[c.idx] = cur.state.nextOffset()
                publish(x, force = false)
                cur.state.ackDue()?.let { off ->
                    cur.out.flush()
                    x.link.control(SessionMessage.Ack(x.id, c.idx, off))
                }
            } catch (e: IOException) {
                abort(x, "Could not write to the chosen folder. The phone's storage may be full.", keep = true)
            } catch (e: Exception) {
                abort(x, "The file did not arrive in order.", keep = true)
            }
        }
    }

    private fun begin(x: Xfer, idx: Int) {
        val folder = x.folder ?: throw IOException("no folder")
        val spec = x.specs[idx]
        val state = core.newReceiver(spec.size)
        val resume = x.resume[idx]
        if (resume > 0) {
            files.openPartialRead(folder, x.partials[idx]).use { input ->
                val piece = ByteArray(1 shl 20)
                var left = resume
                while (left > 0) {
                    val n = minOf(left, piece.size.toLong()).toInt()
                    var read = 0
                    while (read < n) {
                        val r = input.read(piece, read, n - read)
                        if (r < 0) throw IOException("The partly received file changed. Send it again.")
                        read += r
                    }
                    state.seed(if (n == piece.size) piece else piece.copyOf(n))
                    left -= n
                }
            }
        }
        val out = files.openPartialAppend(folder, x.partials[idx])
        x.cur = CurFile(state, out, x.partials[idx])
        x.states[idx] = FileState.Active
        markStarted(x, idx)
    }

    private fun onFileDone(deviceId: String, m: SessionMessage.FileDone) {
        val x = xfers["$deviceId:${m.id}"] ?: return
        synchronized(x) {
            if (x.finished || x.dir != TransferDirection.Received || m.idx < x.next) return
            if (m.idx != x.next || m.idx >= x.specs.size) return abort(x, "The PC finished the wrong file.", keep = true)
            try {
                if (x.cur == null) begin(x, m.idx) // an empty file, or one that was already complete on disk
            } catch (e: Exception) {
                return abort(x, "Could not create a file in the chosen folder.", keep = true)
            }
            val cur = x.cur!!
            x.cur = null
            val spec = x.specs[m.idx]
            val folder = x.folder!!
            val flushed = runCatching { cur.out.flush(); cur.out.close() }
            val verdict: String? = when {
                flushed.isFailure -> "Could not write to the chosen folder. The phone's storage may be full."
                else -> try {
                    cur.state.finish(m.sha256)
                    try {
                        files.commit(folder, cur.partial, spec.name, core::unique)
                        null
                    } catch (e: Exception) {
                        "Could not save the file: ${e.message ?: "unknown error"}"
                    }
                } catch (e: Exception) {
                    files.deletePartial(folder, cur.partial) // a corrupt partial must never be resumed
                    "The file did not arrive intact (its checksum did not match). Nothing was saved."
                }
            }
            if (verdict == null) {
                x.done[m.idx] = spec.size
                x.states[m.idx] = FileState.Done
                finishRow(x, m.idx, TransferStatus.Completed, null)
            } else {
                x.failed++
                x.states[m.idx] = FileState.Failed
                x.lastReason = verdict
                finishRow(x, m.idx, TransferStatus.Failed, verdict)
            }
            runCatching { x.link.control(SessionMessage.FileResult(x.id, m.idx, verdict == null, verdict)) }
            x.next++
            publish(x, force = true)
            if (x.next == x.specs.size) {
                if (x.failed == 0) end(x, TransferStatus.Completed, null)
                else end(x, TransferStatus.Failed, "${x.failed} of ${x.specs.size} file${if (x.specs.size == 1) "" else "s"} did not arrive.")
            }
        }
    }

    /** Stop receiving because something went wrong here. The PC is told; partial files stay unless [keep] is false. */
    private fun abort(x: Xfer, reason: String, keep: Boolean) {
        runCatching { x.link.control(SessionMessage.Cancel(x.id, reason.take(200))) }
        closeCurrent(x, keepPartial = keep)
        if (!keep) deleteAllPartials(x)
        end(x, TransferStatus.Failed, reason)
    }

    private fun closeCurrent(x: Xfer, keepPartial: Boolean) {
        val cur = x.cur ?: return
        x.cur = null
        runCatching { cur.out.flush() }
        runCatching { cur.out.close() }
        if (!keepPartial) x.folder?.let { files.deletePartial(it, cur.partial) }
    }

    private fun deleteAllPartials(x: Xfer) {
        val folder = x.folder ?: return
        x.partials.forEach { files.deletePartial(folder, it) }
    }

    // ------------------------------------------------------------ messages from the link

    /** Called on the link's reader thread for every decrypted message. */
    fun onIncoming(deviceId: String, m: IncomingMessage) {
        when (m) {
            is IncomingMessage.Chunk -> onChunk(deviceId, m)
            is IncomingMessage.Control -> onMessage(deviceId, m.message)
        }
    }

    fun onMessage(deviceId: String, m: SessionMessage) {
        when (m) {
            is SessionMessage.Offer -> onOffer(deviceId, m)
            is SessionMessage.Accept -> toSender(deviceId, m.id, Ev.Accepted(m.files))
            is SessionMessage.Decline -> toSender(deviceId, m.id, Ev.Declined(m.reason))
            is SessionMessage.Ack -> toSender(deviceId, m.id, Ev.Ack(m.idx, m.offset))
            is SessionMessage.FileResult -> toSender(deviceId, m.id, Ev.Result(m.idx, m.ok, m.reason))
            is SessionMessage.FileDone -> onFileDone(deviceId, m)
            is SessionMessage.Cancel -> onPeerCancel(deviceId, m)
            else -> {}
        }
    }

    private fun toSender(deviceId: String, id: Int, ev: Ev) {
        xfers["$deviceId:$id"]?.takeIf { it.dir == TransferDirection.Sent }?.events?.trySend(ev)
    }

    private fun onPeerCancel(deviceId: String, m: SessionMessage.Cancel) {
        val key = "$deviceId:${m.id}"
        if (pending.remove(key) != null) { publishOffers(); return }
        val x = xfers[key] ?: return
        // The PC applies the same rule to our messages (see USER_CANCEL), so both screens always show the same word:
        // a deliberate cancel is "cancelled", a Cancel that reports a problem is "failed" with its reason.
        val reason = m.reason.trim()
        val byUser = reason.isEmpty() || reason == USER_CANCEL
        val why = if (byUser) "Cancelled on the PC." else "The PC stopped this transfer: ${reason.take(120)}"
        synchronized(x) {
            if (x.finished) return
            if (x.dir == TransferDirection.Sent) {
                x.events.trySend(Ev.Cancelled(why, byUser))
            } else {
                closeCurrent(x, keepPartial = false)
                deleteAllPartials(x) // stopped on purpose or for good: nothing to resume
                end(x, if (byUser) TransferStatus.Cancelled else TransferStatus.Failed, why)
            }
        }
    }

    // ------------------------------------------------------------ the user's actions

    /** Cancel a running transfer (or decline a waiting offer). */
    fun cancel(key: String) {
        if (pending.containsKey(key)) return decline(key)
        val x = xfers[key] ?: return
        synchronized(x) {
            if (x.finished) return
            runCatching { x.link.control(SessionMessage.Cancel(x.id, USER_CANCEL)) }
            x.job?.cancel()
            closeCurrent(x, keepPartial = false)
            if (x.dir == TransferDirection.Received) deleteAllPartials(x)
            end(x, TransferStatus.Cancelled, "Cancelled on this phone.")
        }
    }

    /** Sends a failed or cancelled file again. Returns an explanation when that is not possible. */
    suspend fun retry(recordId: Long): String? {
        val r = transfers.get(recordId) ?: return "That transfer is no longer in the history."
        val uri = r.sourceUri ?: return "This file cannot be sent again from here."
        val picked = files.stat(uri) ?: return "The file is no longer available. Choose it again."
        return send(r.deviceId, listOf(picked))
    }

    // ------------------------------------------------------------ bookkeeping

    private fun end(x: Xfer, status: TransferStatus, reason: String?) {
        synchronized(x) {
            if (x.finished) return
            x.finished = true
            x.job = null
            for (i in x.specs.indices) {
                if (x.states[i] == FileState.Done || x.states[i] == FileState.Failed) continue
                // Files that never completed end with the transfer.
                val st = if (status == TransferStatus.Completed) TransferStatus.Completed else if (status == TransferStatus.Cancelled) TransferStatus.Cancelled else TransferStatus.Failed
                x.states[i] = FileState.Failed
                finishRow(x, i, st, reason)
            }
        }
        xfers.remove(x.key)
        if (reason != null && status == TransferStatus.Failed) _message.value = reason
        publishAll()
    }

    private fun queueRows(x: Xfer) {
        for (spec in x.specs) {
            val rec = TransferRecord(
                id = 0, deviceName = x.deviceName, fileName = spec.name, sizeBytes = spec.size, direction = x.dir,
                status = TransferStatus.Queued, startedAtMillis = x.startedAt, finishedAtMillis = null,
                deviceId = x.deviceId, groupId = x.group, bytesDone = 0, error = null, sourceUri = spec.sourceUri,
            )
            val i = spec.index
            dbQueue.trySend { x.rows[i] = transfers.insert(rec) }
        }
    }

    private fun markStarted(x: Xfer, idx: Int) {
        dbQueue.trySend { if (x.rows[idx] != 0L) transfers.markStarted(x.rows[idx]) }
    }

    private fun finishRow(x: Xfer, idx: Int, status: TransferStatus, error: String?) {
        val done = x.done[idx]
        val at = clockMillis()
        dbQueue.trySend { if (x.rows[idx] != 0L) transfers.finish(x.rows[idx], status, done, at, error) }
    }

    private fun publish(x: Xfer, force: Boolean) {
        val now = clockMillis()
        synchronized(x) {
            x.meter.add(now, x.bytes)
            if (!force && now - x.lastPublish < PUBLISH_EVERY_MS) return
            x.lastPublish = now
        }
        publishAll()
    }

    private fun publishAll() {
        _active.value = xfers.values.filter { !it.finished }.sortedBy { it.startedAt }.map { x ->
            synchronized(x) {
                ActiveTransfer(
                    key = x.key, deviceId = x.deviceId, deviceName = x.deviceName, direction = x.dir, phase = x.phase,
                    files = x.specs.map { ActiveFile(it.index, it.name, it.size, x.done[it.index], x.states[it.index]) },
                    bytesDone = x.bytes, totalBytes = x.total,
                    speedBytesPerSecond = x.meter.bytesPerSecond(),
                    etaSeconds = x.meter.etaSeconds(x.total - x.bytes),
                )
            }
        }
    }

    private fun publishOffers() {
        _offers.update { pending.values.map { it.offer }.sortedBy { it.key } }
    }
}
