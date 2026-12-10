package com.vex.connect.core.link.transfer

import com.vex.connect.core.domain.model.AppSettings
import com.vex.connect.core.domain.model.PickedFile
import com.vex.connect.core.domain.model.ThemeMode
import com.vex.connect.core.domain.model.TransferDirection
import com.vex.connect.core.domain.model.TransferRecord
import com.vex.connect.core.domain.model.TransferStatus
import com.vex.connect.core.domain.repository.SettingsRepository
import com.vex.connect.core.domain.repository.TransferRepository
import java.io.ByteArrayInputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import uniffi.vex_link_ffi.AcceptFileInfo
import uniffi.vex_link_ffi.IncomingMessage
import uniffi.vex_link_ffi.OfferFileInfo
import uniffi.vex_link_ffi.SessionMessage

// ------------------------------------------------------------------------------------------------ fakes

private const val KIB = 1024L
private const val MIB = 1024L * 1024L
private const val FOLDER = "content://folder"

private fun sha256Hex(data: ByteArray): String = MessageDigest.getInstance("SHA-256").digest(data).joinToString("") { "%02x".format(it) }

/** The shared Rust transfer rules in plain Kotlin (same window, ordering and hash rules), so no native library is needed. */
private class FakeCore : TransferCore {
    private class Sender(val size: Long) : SendState {
        val md = MessageDigest.getInstance("SHA-256")
        var sent = 0L
        var acked = 0L
        override fun nextLen(): Int? {
            if (sent >= size || sent - acked >= MIB) return null
            return minOf(32 * KIB, size - sent).toInt()
        }
        override fun sentChunk(data: ByteArray): Long {
            val at = sent
            md.update(data)
            sent += data.size
            return at
        }
        override fun onAck(offset: Long) {
            if (offset > sent) throw IllegalStateException("ack beyond what was sent")
            acked = maxOf(acked, offset)
        }
        override fun skip(prefix: ByteArray) { md.update(prefix); sent += prefix.size; acked += prefix.size }
        override fun isDone() = sent >= size
        override fun finish(): String = md.digest().joinToString("") { "%02x".format(it) }
    }

    private class Receiver(val size: Long) : ReceiveState {
        val md = MessageDigest.getInstance("SHA-256")
        var next = 0L
        var lastAck = 0L
        var ackedEnd = false
        override fun seed(prefix: ByteArray) { md.update(prefix); next += prefix.size; lastAck = next }
        override fun nextOffset() = next
        override fun accept(offset: Long, data: ByteArray) {
            if (offset != next) throw IllegalStateException("out of order")
            if (next + data.size > size) throw IllegalStateException("too much data")
            md.update(data)
            next += data.size
        }
        override fun ackDue(): Long? {
            if (next - lastAck >= 256 * KIB || (next == size && !ackedEnd && next > lastAck)) {
                lastAck = next
                if (next == size) ackedEnd = true
                return next
            }
            return null
        }
        override fun finish(claimed: String) {
            val mine = md.digest().joinToString("") { "%02x".format(it) }
            if (!mine.equals(claimed, ignoreCase = true)) throw IllegalStateException("hash mismatch")
        }
    }

    override fun newSender(size: Long): SendState = Sender(size)
    override fun newReceiver(size: Long): ReceiveState = Receiver(size)
    override fun validateOffer(id: Int, files: List<OfferFileInfo>, fromPhone: Boolean): List<OfferFileInfo> {
        if (files.isEmpty() || files.size > 100) throw IllegalArgumentException("count")
        return files.map { f ->
            if (f.name.isBlank() || f.size < 0 || f.size > 20L * 1024 * MIB) throw IllegalArgumentException("bad file")
            f.copy(name = sanitize(f.name))
        }
    }
    override fun sanitize(name: String) = name.substringAfterLast('/').substringAfterLast('\\').replace(Regex("[<>:\"|?*]"), "_").ifBlank { "file" }
    override fun unique(name: String, existing: List<String>): String {
        val taken = existing.map { it.lowercase() }.toSet()
        if (name.lowercase() !in taken) return name
        val dot = name.lastIndexOf('.')
        val (base, ext) = if (dot > 0) name.substring(0, dot) to name.substring(dot) else name to ""
        var n = 1
        while ("$base ($n)$ext".lowercase() in taken) n++
        return "$base ($n)$ext"
    }
    override fun partialName(name: String, deviceId: String, size: Long, modified: Long?, occurrence: Int) =
        "$name.$deviceId-$size-${modified ?: 0}${if (occurrence > 0) "-$occurrence" else ""}.vexpart"
    override fun isPartial(name: String) = name.endsWith(".vexpart")
}

/** An in-memory phone: picked source files, one receive folder, and its unfinished downloads. */
private class FakeStore : FileStore {
    val sources = ConcurrentHashMap<String, Pair<PickedFile, ByteArray>>()
    val files = ConcurrentHashMap<String, ByteArray>()
    val partials = ConcurrentHashMap<String, ByteArray>()
    @Volatile var free: Long? = null
    @Volatile var writable = true
    @Volatile var failWrites = false

    fun addSource(uri: String, name: String, data: ByteArray, modified: Long? = 1000L): PickedFile {
        val f = PickedFile(uri, name, data.size.toLong(), modified)
        sources[uri] = f to data
        return f
    }

    override fun stat(uri: String) = sources[uri]?.first
    override fun openRead(uri: String): InputStream = ByteArrayInputStream(sources.getValue(uri).second)
    override fun freeBytes(folderUri: String) = free
    override fun folderLabel(folderUri: String) = "Test folder"
    override fun canWrite(folderUri: String) = writable
    override fun listNames(folderUri: String) = files.keys.toList()
    override fun partialSize(folderUri: String, partialName: String) = partials[partialName]?.size?.toLong()
    override fun openPartialRead(folderUri: String, partialName: String): InputStream = ByteArrayInputStream(partials.getValue(partialName))
    override fun openPartialAppend(folderUri: String, partialName: String): OutputStream {
        partials.putIfAbsent(partialName, ByteArray(0))
        return object : OutputStream() {
            override fun write(b: Int) = write(byteArrayOf(b.toByte()), 0, 1)
            override fun write(b: ByteArray, off: Int, len: Int) {
                if (failWrites) throw IOException("disk full")
                partials.compute(partialName) { _, old -> (old ?: ByteArray(0)) + b.copyOfRange(off, off + len) }
            }
        }
    }
    override fun deletePartial(folderUri: String, partialName: String) { partials.remove(partialName) }
    override fun commit(folderUri: String, partialName: String, wantedName: String, unique: (String, List<String>) -> String): String {
        val data = partials.remove(partialName) ?: throw IOException("the unfinished file is missing")
        val name = unique(wantedName, files.keys.toList())
        files[name] = data
        return name
    }
}

/** A link to a PC that records what the phone sends. */
private class FakeLink(override val peerProtocol: Int = 2) : TransferLink {
    val controls = CopyOnWriteArrayList<SessionMessage>()
    private val received = ConcurrentHashMap<Int, ByteArray>()
    val chunkBytes = AtomicLong(0)
    @Volatile var onChunk: (id: Int, idx: Int, offset: Long, len: Int) -> Unit = { _, _, _, _ -> }

    override fun control(message: SessionMessage) { controls.add(message) }
    override fun chunk(id: Int, idx: Int, offset: Long, data: ByteArray) {
        // The manager reuses its buffer, so a real link seals (copies) at once; the fake must copy too.
        val copy = data.copyOf()
        received.compute(idx) { _, old -> (old ?: ByteArray(0)) + copy }
        chunkBytes.addAndGet(copy.size.toLong())
        onChunk(id, idx, offset, copy.size)
    }
    fun bytesOf(idx: Int): ByteArray = received[idx] ?: ByteArray(0)
    inline fun <reified T : SessionMessage> all(): List<T> = controls.filterIsInstance<T>()
}

private class FakeRepo : TransferRepository {
    val rows = ConcurrentHashMap<Long, TransferRecord>()
    private val ids = AtomicLong(0)
    @Volatile var failedUnfinishedCalls = 0
    override val transfers: Flow<List<TransferRecord>> = flowOf(emptyList())
    override suspend fun insert(record: TransferRecord): Long {
        val id = ids.incrementAndGet()
        rows[id] = record.copy(id = id)
        return id
    }
    override suspend fun finish(id: Long, status: TransferStatus, bytesDone: Long, finishedAtMillis: Long, error: String?) {
        rows.computeIfPresent(id) { _, r -> r.copy(status = status, bytesDone = bytesDone, finishedAtMillis = finishedAtMillis, error = error) }
    }
    override suspend fun markStarted(id: Long) {
        rows.computeIfPresent(id) { _, r -> r.copy(status = TransferStatus.InProgress) }
    }
    override suspend fun failUnfinished(nowMillis: Long, reason: String): Int { failedUnfinishedCalls++; return 0 }
    override suspend fun get(id: Long) = rows[id]
    override suspend fun clearHistory() { rows.clear() }
    fun only(): TransferRecord? = rows.values.singleOrNull()
    fun byName(name: String): TransferRecord? = rows.values.firstOrNull { it.fileName == name }
}

private class FakeSettings(folder: String? = FOLDER) : SettingsRepository {
    val state = MutableStateFlow(AppSettings(receiveFolderUri = folder))
    override val settings: Flow<AppSettings> = state
    override suspend fun setThemeMode(mode: ThemeMode) { state.value = state.value.copy(themeMode = mode) }
    override suspend fun setDeviceName(name: String?) { state.value = state.value.copy(deviceName = name) }
    override suspend fun setOnboardingDone(done: Boolean) { state.value = state.value.copy(onboardingDone = done) }
    override suspend fun setReceiveFolder(uri: String?) { state.value = state.value.copy(receiveFolderUri = uri) }
}

private fun awaitTrue(what: String, timeoutMs: Long = 8_000, cond: () -> Boolean) {
    val end = System.currentTimeMillis() + timeoutMs
    while (true) {
        if (runCatching(cond).getOrDefault(false)) return
        if (System.currentTimeMillis() > end) fail("Timed out waiting for: $what")
        Thread.sleep(10)
    }
}

private fun <T : Any> awaitNotNull(what: String, f: () -> T?): T {
    var found: T? = null
    awaitTrue(what) { found = f(); found != null }
    return found!!
}

// ------------------------------------------------------------------------------------------------ tests

class TransferManagerTest {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val repo = FakeRepo()
    private val settings = FakeSettings()
    private val store = FakeStore()
    private val link = FakeLink()
    private var manager = newManager()

    private fun newManager(offerWaitMs: Long = 120_000L, acceptWaitMs: Long = 150_000L, resultWaitMs: Long = 120_000L) =
        TransferManager(scope, repo, settings, store, FakeCore(), acceptWaitMs = acceptWaitMs, resultWaitMs = resultWaitMs, offerWaitMs = offerWaitMs)
            .also { it.attach("pc", "Test PC", link) }

    @After fun tearDown() { scope.cancel() }

    private fun data(n: Int, seed: Int = 7) = ByteArray(n) { ((it * 31 + seed) % 251).toByte() }

    // ---- sending (phone to PC)

    private fun startSend(name: String, bytes: ByteArray, modified: Long? = 1000L): Pair<Int, PickedFile> {
        val picked = store.addSource("content://src/$name", name, bytes, modified)
        assertNull(manager.send("pc", listOf(picked)))
        val offer = awaitNotNull("the offer") { link.all<SessionMessage.Offer>().lastOrNull() }
        return offer.id to picked
    }

    @Test fun sendingAFileWaitsForTheAcceptanceThenStreamsAndFinishesWhenThePcConfirmsTheHash() {
        val bytes = data(100_000)
        val (id, _) = startSend("a.bin", bytes)
        assertEquals(0L, link.chunkBytes.get()) // nothing moves before the PC's user accepts
        assertEquals(1, manager.active.value.size)
        manager.onMessage("pc", SessionMessage.Accept(id, listOf(AcceptFileInfo(0, 0L))))
        val done = awaitNotNull("FileDone") { link.all<SessionMessage.FileDone>().firstOrNull() }
        assertEquals(sha256Hex(bytes), done.sha256)
        assertArrayEquals(bytes, link.bytesOf(0))
        manager.onMessage("pc", SessionMessage.FileResult(id, 0, true, null))
        awaitTrue("record completed") { repo.only()?.status == TransferStatus.Completed }
        assertEquals(bytes.size.toLong(), repo.only()!!.bytesDone)
        assertEquals(TransferDirection.Sent, repo.only()!!.direction)
        awaitTrue("active list empty") { manager.active.value.isEmpty() }
    }

    @Test fun anEmptyFileIsSentWithItsHash() {
        val (id, _) = startSend("empty.txt", ByteArray(0))
        manager.onMessage("pc", SessionMessage.Accept(id, listOf(AcceptFileInfo(0, 0L))))
        val done = awaitNotNull("FileDone") { link.all<SessionMessage.FileDone>().firstOrNull() }
        assertEquals(sha256Hex(ByteArray(0)), done.sha256)
        manager.onMessage("pc", SessionMessage.FileResult(id, 0, true, null))
        awaitTrue("completed") { repo.only()?.status == TransferStatus.Completed }
    }

    @Test fun neverHasMoreThanOneMebibyteUnacknowledged() {
        val bytes = data((3 * MIB).toInt())
        val (id, _) = startSend("big.bin", bytes)
        manager.onMessage("pc", SessionMessage.Accept(id, listOf(AcceptFileInfo(0, 0L))))
        awaitTrue("the window to fill") { link.chunkBytes.get() >= MIB }
        Thread.sleep(300)
        assertEquals("the sender must stop at the window", MIB, link.chunkBytes.get())
        // Now behave like a PC that confirms everything as it arrives.
        link.onChunk = { cid, idx, off, len -> manager.onMessage("pc", SessionMessage.Ack(cid, idx, off + len)) }
        manager.onMessage("pc", SessionMessage.Ack(id, 0, MIB))
        val done = awaitNotNull("FileDone") { link.all<SessionMessage.FileDone>().firstOrNull() }
        assertEquals(sha256Hex(bytes), done.sha256)
        assertArrayEquals(bytes, link.bytesOf(0))
    }

    @Test fun severalFilesAreSentInOrderAndAnyFailureIsReported() {
        val a = data(40_000, 1)
        val b = data(70_000, 2)
        val pa = store.addSource("content://src/a", "a.bin", a)
        val pb = store.addSource("content://src/b", "b.bin", b)
        assertNull(manager.send("pc", listOf(pa, pb)))
        val offer = awaitNotNull("offer") { link.all<SessionMessage.Offer>().firstOrNull() }
        assertEquals(listOf("a.bin", "b.bin"), offer.files.map { it.name })
        manager.onMessage("pc", SessionMessage.Accept(offer.id, listOf(AcceptFileInfo(0, 0L), AcceptFileInfo(1, 0L))))
        awaitNotNull("first FileDone") { link.all<SessionMessage.FileDone>().firstOrNull { it.idx == 0 } }
        manager.onMessage("pc", SessionMessage.FileResult(offer.id, 0, true, null))
        awaitNotNull("second FileDone") { link.all<SessionMessage.FileDone>().firstOrNull { it.idx == 1 } }
        manager.onMessage("pc", SessionMessage.FileResult(offer.id, 1, false, "The PC could not save the file."))
        awaitTrue("both rows finished") { repo.rows.values.size == 2 && repo.rows.values.none { it.status == TransferStatus.Queued || it.status == TransferStatus.InProgress } }
        assertEquals(TransferStatus.Completed, repo.byName("a.bin")!!.status)
        assertEquals(TransferStatus.Failed, repo.byName("b.bin")!!.status)
        assertEquals("The PC could not save the file.", repo.byName("b.bin")!!.error)
        assertTrue(manager.message.value!!.contains("1 of 2"))
    }

    @Test fun aResumedSendSkipsTheBytesThePcAlreadyHasButStillHashesTheWholeFile() {
        val bytes = data(200_000)
        val (id, _) = startSend("r.bin", bytes)
        manager.onMessage("pc", SessionMessage.Accept(id, listOf(AcceptFileInfo(0, 60_000L))))
        val done = awaitNotNull("FileDone") { link.all<SessionMessage.FileDone>().firstOrNull() }
        assertEquals("the hash covers the skipped bytes too", sha256Hex(bytes), done.sha256)
        assertArrayEquals(bytes.copyOfRange(60_000, bytes.size), link.bytesOf(0))
    }

    @Test fun anAnswerThatDoesNotMatchTheOfferEndsTheTransfer() {
        val (id, _) = startSend("x.bin", data(1000))
        manager.onMessage("pc", SessionMessage.Accept(id, listOf(AcceptFileInfo(0, 5_000L)))) // resume beyond the file size
        awaitTrue("failed") { repo.only()?.status == TransferStatus.Failed }
        assertEquals(0L, link.chunkBytes.get())
        assertTrue(link.all<SessionMessage.Cancel>().isNotEmpty())
    }

    @Test fun whenThePcDeclinesNothingIsSentAndTheReasonIsShown() {
        val (id, _) = startSend("d.bin", data(5000))
        manager.onMessage("pc", SessionMessage.Decline(id, "Not now"))
        awaitTrue("failed") { repo.only()?.status == TransferStatus.Failed }
        assertEquals("Not now", repo.only()!!.error)
        assertEquals("Not now", manager.message.value)
        assertEquals(0L, link.chunkBytes.get())
    }

    @Test fun cancellingBeforeAcceptanceTellsThePcAndIsRecordedAsCancelled() {
        val (id, _) = startSend("c.bin", data(5000))
        manager.cancel("pc:$id")
        awaitTrue("cancelled") { repo.only()?.status == TransferStatus.Cancelled }
        assertTrue(link.all<SessionMessage.Cancel>().any { it.id == id })
        assertTrue(manager.active.value.isEmpty())
    }

    @Test fun whenThePcCancelsMidTransferTheSenderStops() {
        val (id, _) = startSend("m.bin", data((3 * MIB).toInt()))
        manager.onMessage("pc", SessionMessage.Accept(id, listOf(AcceptFileInfo(0, 0L))))
        awaitTrue("window full") { link.chunkBytes.get() >= MIB }
        manager.onMessage("pc", SessionMessage.Cancel(id, USER_CANCEL))
        awaitTrue("cancelled") { repo.only()?.status == TransferStatus.Cancelled }
        assertTrue(repo.only()!!.error!!.contains("Cancelled on the PC"))
        assertTrue(manager.active.value.isEmpty())
        // the PC already knows: nothing is sent back to it
        assertTrue(link.all<SessionMessage.Cancel>().none { it.id == id })
    }

    @Test fun whenThePcStopsAnUploadBecauseOfAProblemItIsRecordedAsFailedWithThatReason() {
        val (id, _) = startSend("p.bin", data((3 * MIB).toInt()))
        manager.onMessage("pc", SessionMessage.Accept(id, listOf(AcceptFileInfo(0, 0L))))
        awaitTrue("window full") { link.chunkBytes.get() >= MIB }
        manager.onMessage("pc", SessionMessage.Cancel(id, "Not enough space on this PC"))
        awaitTrue("failed") { repo.only()?.status == TransferStatus.Failed }
        assertTrue(repo.only()!!.error!!.contains("Not enough space on this PC"))
        assertTrue(manager.active.value.isEmpty())
    }

    @Test fun aBlankCancelReasonFromThePcCountsAsADeliberateCancel() {
        val (id, _) = startSend("b.bin", data((3 * MIB).toInt()))
        manager.onMessage("pc", SessionMessage.Accept(id, listOf(AcceptFileInfo(0, 0L))))
        awaitTrue("window full") { link.chunkBytes.get() >= MIB }
        manager.onMessage("pc", SessionMessage.Cancel(id, "   "))
        awaitTrue("cancelled") { repo.only()?.status == TransferStatus.Cancelled }
    }

    @Test fun losingTheLinkFailsTheSendWithAClearMessage() {
        val (id, _) = startSend("l.bin", data((3 * MIB).toInt()))
        manager.onMessage("pc", SessionMessage.Accept(id, listOf(AcceptFileInfo(0, 0L))))
        awaitTrue("window full") { link.chunkBytes.get() >= MIB }
        manager.detach("pc", link)
        awaitTrue("failed") { repo.only()?.status == TransferStatus.Failed }
        assertTrue(repo.only()!!.error!!.contains("connection to the PC was lost"))
        assertTrue(manager.active.value.isEmpty())
    }

    @Test fun aPcThatNeverAnswersTimesOut() {
        manager = newManager(acceptWaitMs = 150)
        startSend("t.bin", data(100))
        awaitTrue("timed out") { repo.only()?.status == TransferStatus.Failed }
        assertTrue(repo.only()!!.error!!.contains("did not answer"))
    }

    @Test fun aFileThatChangedAfterItWasChosenIsNotSent() {
        val picked = store.addSource("content://src/ch", "ch.bin", data(1000))
        store.sources["content://src/ch"] = picked.copy(size = 999) to data(999) // the file is a different size now
        val offeredAs = picked
        assertNull(manager.send("pc", listOf(offeredAs)))
        val offer = awaitNotNull("offer") { link.all<SessionMessage.Offer>().firstOrNull() }
        manager.onMessage("pc", SessionMessage.Accept(offer.id, listOf(AcceptFileInfo(0, 0L))))
        awaitTrue("failed") { repo.only()?.status == TransferStatus.Failed }
        assertTrue(repo.only()!!.error!!.contains("changed after it was selected"))
        assertEquals(0L, link.chunkBytes.get())
    }

    @Test fun sendingIsRefusedWithAnExplanationWhenItCannotWork() {
        val one = store.addSource("content://src/o", "o.bin", data(10))
        assertEquals("This PC is not connected.", manager.send("nobody", listOf(one)))
        assertEquals("No files were chosen.", manager.send("pc", emptyList()))
        val many = (0..100).map { store.addSource("content://src/m$it", "m$it", data(1)) }
        assertTrue(manager.send("pc", many)!!.contains("at most 100"))
        val old = FakeLink(peerProtocol = 1)
        manager.attach("oldpc", "Old PC", old)
        assertTrue(manager.send("oldpc", listOf(one))!!.contains("too old"))
        assertTrue(old.controls.isEmpty())
        // three at once is the limit
        repeat(3) { assertNull(manager.send("pc", listOf(one))) }
        assertTrue(manager.send("pc", listOf(one))!!.contains("Too many transfers"))
    }

    @Test fun aFailedSendCanBeRetriedFromTheHistory() {
        val bytes = data(3000)
        val (id, picked) = startSend("retry.bin", bytes)
        manager.onMessage("pc", SessionMessage.Decline(id, "No"))
        awaitTrue("failed") { repo.only()?.status == TransferStatus.Failed }
        val recordId = repo.only()!!.id
        assertNull(runBlocking { manager.retry(recordId) })
        awaitTrue("a second offer") { link.all<SessionMessage.Offer>().size == 2 }
        assertEquals(picked.name, link.all<SessionMessage.Offer>().last().files.single().name)
        store.sources.clear()
        assertTrue(runBlocking { manager.retry(recordId) }!!.contains("no longer available"))
        assertEquals("That transfer is no longer in the history.", runBlocking { manager.retry(9999) })
    }

    // ---- receiving (PC to phone)

    private fun offer(id: Int, vararg files: Triple<String, Long, Long?>) =
        SessionMessage.Offer(id, files.mapIndexed { i, f -> OfferFileInfo(i, f.first, f.second, f.third) })

    /** Feeds [bytes] to the phone as the PC would (32 KiB chunks), starting at [from]. */
    private fun feed(id: Int, idx: Int, bytes: ByteArray, from: Int = 0) {
        var o = from
        while (o < bytes.size) {
            val n = minOf(32 * 1024, bytes.size - o)
            manager.onIncoming("pc", IncomingMessage.Chunk(id, idx, o.toLong(), bytes.copyOfRange(o, o + n)))
            o += n
        }
    }

    private fun accept(id: Int): String? = runBlocking { manager.accept("pc:$id") }

    @Test fun receivingAFileSavesItOnlyAfterTheHashMatches() {
        val bytes = data(300_000)
        manager.onMessage("pc", offer(2, Triple("photo.jpg", bytes.size.toLong(), 5L)))
        val o = manager.offers.value.single()
        assertEquals("pc:2", o.key)
        assertTrue("nothing is written before the user accepts", store.partials.isEmpty() && store.files.isEmpty())
        assertNull(accept(2))
        assertEquals(0L, link.all<SessionMessage.Accept>().single().files.single().resumeFrom)
        feed(2, 0, bytes)
        assertTrue("still unverified: only a partial file exists", store.files.isEmpty() && store.partials.size == 1)
        assertTrue(link.all<SessionMessage.Ack>().isNotEmpty())
        manager.onMessage("pc", SessionMessage.FileDone(2, 0, sha256Hex(bytes)))
        assertEquals(true, link.all<SessionMessage.FileResult>().single().ok)
        assertArrayEquals(bytes, store.files["photo.jpg"])
        assertTrue(store.partials.isEmpty())
        awaitTrue("completed") { repo.only()?.status == TransferStatus.Completed }
        assertEquals(TransferDirection.Received, repo.only()!!.direction)
        assertTrue(manager.offers.value.isEmpty() && manager.active.value.isEmpty())
    }

    @Test fun aWrongHashSavesNothingAndDeletesThePartial() {
        val bytes = data(50_000)
        manager.onMessage("pc", offer(2, Triple("bad.bin", bytes.size.toLong(), 5L)))
        assertNull(accept(2))
        feed(2, 0, bytes)
        manager.onMessage("pc", SessionMessage.FileDone(2, 0, "0".repeat(64)))
        val result = link.all<SessionMessage.FileResult>().single()
        assertFalse(result.ok)
        assertTrue(store.files.isEmpty())
        assertTrue("a corrupt partial must not be kept", store.partials.isEmpty())
        awaitTrue("failed") { repo.only()?.status == TransferStatus.Failed }
        assertTrue(repo.only()!!.error!!.contains("checksum"))
    }

    @Test fun anExistingFileIsNeverOverwritten() {
        val old = data(10, 9)
        store.files["same.txt"] = old
        val bytes = data(20_000)
        manager.onMessage("pc", offer(2, Triple("same.txt", bytes.size.toLong(), 5L)))
        assertNull(accept(2))
        feed(2, 0, bytes)
        manager.onMessage("pc", SessionMessage.FileDone(2, 0, sha256Hex(bytes)))
        assertArrayEquals(old, store.files["same.txt"])
        assertArrayEquals(bytes, store.files["same (1).txt"])
    }

    @Test fun anUnfinishedDownloadContinuesAndStillVerifiesTheWholeFile() {
        val bytes = data(200_000)
        val partial = FakeCore().partialName("big.bin", "pc", bytes.size.toLong(), 123L, 0)
        store.partials[partial] = bytes.copyOfRange(0, 80_000)
        manager.onMessage("pc", offer(2, Triple("big.bin", bytes.size.toLong(), 123L)))
        assertNull(accept(2))
        assertEquals(80_000L, link.all<SessionMessage.Accept>().single().files.single().resumeFrom)
        feed(2, 0, bytes, from = 80_000)
        manager.onMessage("pc", SessionMessage.FileDone(2, 0, sha256Hex(bytes)))
        assertEquals(true, link.all<SessionMessage.FileResult>().single().ok)
        assertArrayEquals(bytes, store.files["big.bin"])
    }

    @Test fun aPartialIsNotReusedWhenTheSourceHasNoModifiedTime() {
        val bytes = data(100_000)
        val partial = FakeCore().partialName("nm.bin", "pc", bytes.size.toLong(), null, 0)
        store.partials[partial] = bytes.copyOfRange(0, 10_000)
        manager.onMessage("pc", offer(2, Triple("nm.bin", bytes.size.toLong(), null)))
        assertNull(accept(2))
        assertEquals(0L, link.all<SessionMessage.Accept>().single().files.single().resumeFrom)
    }

    @Test fun anUnusablePartialIsDeletedInsteadOfBeingResumed() {
        val size = 1000L
        val partial = FakeCore().partialName("odd.bin", "pc", size, 5L, 0)
        store.partials[partial] = ByteArray(5000) // longer than the file: cannot be a prefix
        manager.onMessage("pc", offer(2, Triple("odd.bin", size, 5L)))
        assertNull(accept(2))
        assertEquals(0L, link.all<SessionMessage.Accept>().single().files.single().resumeFrom)
        assertFalse(store.partials.containsKey(partial))
    }

    @Test fun acceptingWithoutAFolderIsRefusedAndThePcIsTold() {
        settings.state.value = AppSettings(receiveFolderUri = null)
        manager.onMessage("pc", offer(2, Triple("n.bin", 10L, 5L)))
        val why = accept(2)!!
        assertTrue(why.contains("Choose a folder"))
        assertEquals(why, link.all<SessionMessage.Decline>().single().reason)
        assertTrue(manager.offers.value.isEmpty())
    }

    @Test fun notEnoughSpaceDeclinesBeforeAnyDataMoves() {
        store.free = 1_000L
        manager.onMessage("pc", offer(2, Triple("huge.bin", 500 * MIB, 5L)))
        assertTrue(accept(2)!!.contains("Not enough free space"))
        assertTrue(link.all<SessionMessage.Decline>().isNotEmpty())
        assertTrue(store.partials.isEmpty())
        assertTrue(manager.active.value.isEmpty())
    }

    @Test fun invalidOffersAreDeclinedAndNeverListed() {
        manager.onMessage("pc", SessionMessage.Offer(2, emptyList()))
        manager.onMessage("pc", offer(4, Triple("", 10L, null)))
        manager.onMessage("pc", offer(6, Triple("neg.bin", -5L, null)))
        assertEquals(3, link.all<SessionMessage.Decline>().size)
        assertTrue(manager.offers.value.isEmpty())
    }

    @Test fun hostileNamesAreCleanedBeforeTheUserSeesThem() {
        manager.onMessage("pc", offer(2, Triple("..\\..\\Windows\\evil.exe", 10L, null)))
        assertEquals("evil.exe", manager.offers.value.single().files.single().name)
    }

    @Test fun onlyThreeTransfersAtOnceAndAnOfferIsNotAcceptedTwice() {
        for (id in listOf(2, 4, 6)) manager.onMessage("pc", offer(id, Triple("f$id", 10L, null)))
        assertEquals(3, manager.offers.value.size)
        manager.onMessage("pc", offer(8, Triple("f8", 10L, null)))
        assertEquals(3, manager.offers.value.size)
        assertTrue(link.all<SessionMessage.Decline>().single().reason.contains("Too many"))
        manager.onMessage("pc", offer(2, Triple("again", 10L, null)))
        assertEquals(2, link.all<SessionMessage.Decline>().size)
    }

    @Test fun anOfferNobodyAnswersIsDeclinedAfterTheTimeout() {
        manager = newManager(offerWaitMs = 100)
        manager.onMessage("pc", offer(2, Triple("slow.bin", 10L, null)))
        assertEquals(1, manager.offers.value.size)
        awaitTrue("declined") { link.all<SessionMessage.Decline>().isNotEmpty() }
        assertTrue(link.all<SessionMessage.Decline>().single().reason.contains("in time"))
        awaitTrue("offer gone") { manager.offers.value.isEmpty() }
    }

    @Test fun decliningAnOfferTellsThePc() {
        manager.onMessage("pc", offer(2, Triple("no.bin", 10L, null)))
        manager.decline("pc:2")
        assertTrue(manager.offers.value.isEmpty())
        assertEquals(2, link.all<SessionMessage.Decline>().single().id)
    }

    @Test fun cancellingWhileReceivingDeletesThePartialAndTellsThePc() {
        val bytes = data(300_000)
        manager.onMessage("pc", offer(2, Triple("c.bin", bytes.size.toLong(), 5L)))
        assertNull(accept(2))
        feed(2, 0, bytes.copyOfRange(0, 100_000))
        assertEquals(1, store.partials.size)
        manager.cancel("pc:2")
        assertTrue(store.partials.isEmpty())
        assertTrue(link.all<SessionMessage.Cancel>().any { it.id == 2 })
        awaitTrue("cancelled") { repo.only()?.status == TransferStatus.Cancelled }
    }

    @Test fun whenThePcCancelsTheUnfinishedFileIsRemoved() {
        val bytes = data(100_000)
        manager.onMessage("pc", offer(2, Triple("pc.bin", bytes.size.toLong(), 5L)))
        assertNull(accept(2))
        feed(2, 0, bytes.copyOfRange(0, 40_000))
        manager.onMessage("pc", SessionMessage.Cancel(2, USER_CANCEL))
        assertTrue(store.partials.isEmpty())
        awaitTrue("cancelled") { repo.only()?.status == TransferStatus.Cancelled }
    }

    @Test fun whenThePcStopsADownloadBecauseOfAProblemItIsRecordedAsFailedAndTheFileIsRemoved() {
        val bytes = data(100_000)
        manager.onMessage("pc", offer(2, Triple("pc2.bin", bytes.size.toLong(), 5L)))
        assertNull(accept(2))
        feed(2, 0, bytes.copyOfRange(0, 40_000))
        manager.onMessage("pc", SessionMessage.Cancel(2, "The PC ran out of memory"))
        assertTrue(store.partials.isEmpty())
        awaitTrue("failed") { repo.only()?.status == TransferStatus.Failed }
        assertTrue(repo.only()!!.error!!.contains("The PC ran out of memory"))
    }

    @Test fun losingTheLinkWhileReceivingKeepsThePartialForNextTime() {
        val bytes = data(300_000)
        manager.onMessage("pc", offer(2, Triple("keep.bin", bytes.size.toLong(), 5L)))
        assertNull(accept(2))
        feed(2, 0, bytes.copyOfRange(0, 100_000))
        manager.detach("pc", link)
        assertEquals("the unfinished download is kept so it can continue", 1, store.partials.size)
        assertEquals(100_000, store.partials.values.single().size)
        awaitTrue("failed") { repo.only()?.status == TransferStatus.Failed }
        assertTrue(repo.only()!!.error!!.contains("connection to the PC was lost"))
        assertTrue(manager.offers.value.isEmpty())
    }

    @Test fun dataInTheWrongOrderEndsTheTransferAndTellsThePc() {
        manager.onMessage("pc", offer(2, Triple("o.bin", 100_000L, 5L)))
        assertNull(accept(2))
        manager.onIncoming("pc", IncomingMessage.Chunk(2, 0, 4096L, ByteArray(100))) // skips the first 4096 bytes
        awaitTrue("failed") { repo.only()?.status == TransferStatus.Failed }
        assertTrue(link.all<SessionMessage.Cancel>().isNotEmpty())
        assertTrue(repo.only()!!.error!!.contains("order"))
    }

    @Test fun dataForAFileThatWasNotAcceptedIsIgnored() {
        manager.onIncoming("pc", IncomingMessage.Chunk(2, 0, 0L, ByteArray(100)))
        manager.onMessage("pc", SessionMessage.FileDone(2, 0, "0".repeat(64)))
        assertTrue(store.partials.isEmpty() && store.files.isEmpty())
        assertTrue(link.controls.isEmpty())
    }

    @Test fun aFullDiskFailsTheTransferWithAHelpfulMessageAndKeepsWhatWasWritten() {
        val bytes = data(100_000)
        manager.onMessage("pc", offer(2, Triple("full.bin", bytes.size.toLong(), 5L)))
        assertNull(accept(2))
        feed(2, 0, bytes.copyOfRange(0, 32 * 1024))
        store.failWrites = true
        feed(2, 0, bytes, from = 32 * 1024)
        awaitTrue("failed") { repo.only()?.status == TransferStatus.Failed }
        assertTrue(repo.only()!!.error!!.contains("storage may be full"))
        assertTrue(link.all<SessionMessage.Cancel>().isNotEmpty())
    }

    @Test fun twoFilesInOneOfferAreReceivedInOrderAndOneBadFileDoesNotLoseTheOther() {
        val a = data(30_000, 1)
        val b = data(30_000, 2)
        manager.onMessage("pc", offer(2, Triple("a.bin", a.size.toLong(), 5L), Triple("b.bin", b.size.toLong(), 6L)))
        assertNull(accept(2))
        feed(2, 0, a)
        manager.onMessage("pc", SessionMessage.FileDone(2, 0, sha256Hex(a)))
        feed(2, 1, b)
        manager.onMessage("pc", SessionMessage.FileDone(2, 1, "f".repeat(64)))
        assertArrayEquals(a, store.files["a.bin"])
        assertFalse(store.files.containsKey("b.bin"))
        awaitTrue("both rows finished") { repo.rows.values.size == 2 && repo.rows.values.none { it.status == TransferStatus.Queued || it.status == TransferStatus.InProgress } }
        assertEquals(TransferStatus.Completed, repo.byName("a.bin")!!.status)
        assertEquals(TransferStatus.Failed, repo.byName("b.bin")!!.status)
        assertTrue(manager.message.value!!.contains("1 of 2"))
    }

    @Test fun unfinishedRowsFromAnEarlierRunAreFailedAtStartup() {
        runBlocking { manager.recoverAfterRestart() }
        assertEquals(1, repo.failedUnfinishedCalls)
        assertNotNull(manager)
    }
}
