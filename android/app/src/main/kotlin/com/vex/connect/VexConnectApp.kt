package com.vex.connect

import android.app.Application
import android.content.Context
import android.os.Build
import com.vex.connect.core.data.DataStoreSettingsRepository
import com.vex.connect.core.data.RoomDeviceRepository
import com.vex.connect.core.data.RoomTransferRepository
import com.vex.connect.core.data.VexDatabase
import com.vex.connect.core.domain.repository.DeviceRepository
import com.vex.connect.core.domain.repository.SettingsRepository
import com.vex.connect.core.domain.repository.TransferRepository
import com.vex.connect.core.link.IdentityStore
import com.vex.connect.core.link.LinkManager
import com.vex.connect.core.link.NsdDiscovery
import com.vex.connect.core.link.PairingRunner
import com.vex.connect.core.link.transfer.FileStore
import com.vex.connect.core.link.transfer.NativeTransferCore
import com.vex.connect.core.link.transfer.SafFileStore
import com.vex.connect.core.link.transfer.TransferManager
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import com.vex.connect.diagnostics.CrashRecorder
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/** Hand-written dependency container, created once. No DI framework is needed at this size. */
class AppContainer(context: Context, val crashes: CrashRecorder) {
    private val appContext = context.applicationContext
    private val database by lazy { VexDatabase.create(appContext) }
    // An error in background work is recorded for Settings, Diagnostics, instead of ending the app. The other
    // coroutines keep running (SupervisorJob); anything that needs the failed piece retries on its own.
    private val appScope = CoroutineScope(
        SupervisorJob() + Dispatchers.Default + CoroutineExceptionHandler { _, e -> crashes.record(e, fatal = false) },
    )

    val settings: SettingsRepository by lazy { DataStoreSettingsRepository(appContext) }
    val devices: DeviceRepository by lazy { RoomDeviceRepository(database.deviceDao()) }
    val transfers: TransferRepository by lazy { RoomTransferRepository(database.transferDao()) }

    /** This phone's identity. If the Keystore lost the old one, PCs that trusted it can no longer recognise this phone. */
    private val identity by lazy {
        IdentityStore(appContext).loadOrCreate().also { loaded ->
            if (loaded.created) appScope.launch { devices.clearAll() }
        }
    }
    private val identitySecret: () -> ByteArray = { identity.secret }
    private val phoneName: suspend () -> String = { settings.settings.first().deviceName ?: Build.MODEL }

    val discovery: NsdDiscovery by lazy { NsdDiscovery(appContext, onError = { crashes.record(it, fatal = false) }) }
    val files: FileStore by lazy { SafFileStore(appContext) }
    val transferManager: TransferManager by lazy { TransferManager(appScope, transfers, settings, files, NativeTransferCore()) }
    val links: LinkManager by lazy { LinkManager(appScope, devices, identitySecret, discovery, phoneName, transferManager) }

    private val _shared = MutableStateFlow<List<String>>(emptyList())

    /** Files other apps shared with VEX Connect (through the Android share sheet), waiting for the user to pick a PC. */
    val shared: StateFlow<List<String>> = _shared

    fun setShared(uris: List<String>) {
        _shared.value = uris
    }

    /** Called once when the app process starts. */
    fun start() {
        // Transfers that were running when the app was closed can never finish: they are listed as failed.
        appScope.launch { transferManager.recoverAfterRestart() }
    }
    val pairing: PairingRunner by lazy { PairingRunner(appScope, identitySecret, phoneName, devices) }
}

class VexConnectApp : Application() {
    lateinit var container: AppContainer
        private set

    override fun onCreate() {
        super.onCreate()
        val crashes = CrashRecorder(this).also { it.install() }
        container = AppContainer(this, crashes).also { it.start() }
    }
}
