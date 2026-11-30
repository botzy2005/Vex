package com.vex.connect.core.domain.repository

import com.vex.connect.core.domain.model.AppSettings
import com.vex.connect.core.domain.model.PairedDevice
import com.vex.connect.core.domain.model.ThemeMode
import com.vex.connect.core.domain.model.TransferRecord
import com.vex.connect.core.domain.model.TransferStatus
import kotlinx.coroutines.flow.Flow

interface SettingsRepository {
    val settings: Flow<AppSettings>
    suspend fun setThemeMode(mode: ThemeMode)
    /** Stores a cleaned-up name, or clears it (use the phone's model name) when null. */
    suspend fun setDeviceName(name: String?)
    suspend fun setOnboardingDone(done: Boolean)
    /** The folder received files are saved to (a content URI from the folder picker), or null to clear it. */
    suspend fun setReceiveFolder(uri: String?)
}

interface DeviceRepository {
    val devices: Flow<List<PairedDevice>>
    suspend fun snapshot(): List<PairedDevice>
    suspend fun get(id: String): PairedDevice?
    /** Adds the device, or replaces the one with the same id (pairing again after a removal). */
    suspend fun upsert(device: PairedDevice)
    suspend fun rename(id: String, name: String)
    suspend fun remove(id: String)
    suspend fun clearAll()
    /** Records a successful contact: when, and where the PC answered. */
    suspend fun touch(id: String, seenMillis: Long, address: String, port: Int)
}

interface TransferRepository {
    /** Newest first. */
    val transfers: Flow<List<TransferRecord>>
    suspend fun insert(record: TransferRecord): Long
    /** Records how a file ended. */
    suspend fun finish(id: Long, status: TransferStatus, bytesDone: Long, finishedAtMillis: Long, error: String?)
    /** Moves a file that has started (it had been queued) into progress. */
    suspend fun markStarted(id: Long)
    /** Rows left unfinished by a previous run of the app are failed: nothing is running them any more. Returns how many. */
    suspend fun failUnfinished(nowMillis: Long, reason: String): Int
    suspend fun get(id: Long): TransferRecord?
    /** Removes the history of finished transfers. Transfers still running are kept. */
    suspend fun clearHistory()
}
