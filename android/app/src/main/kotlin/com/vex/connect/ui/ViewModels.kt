package com.vex.connect.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.vex.connect.AppContainer
import com.vex.connect.core.domain.model.AppSettings
import com.vex.connect.core.domain.model.PairedDevice
import com.vex.connect.core.domain.model.ThemeMode
import com.vex.connect.core.domain.model.TransferRecord
import com.vex.connect.core.domain.model.ActiveTransfer
import com.vex.connect.core.domain.model.IncomingOffer
import com.vex.connect.core.domain.model.LinkPhase
import com.vex.connect.core.domain.util.isUnfinished
import com.vex.connect.core.link.transfer.FileStore
import com.vex.connect.core.link.transfer.TransferManager
import kotlinx.coroutines.Dispatchers
import com.vex.connect.core.domain.model.ConnectionState
import com.vex.connect.core.domain.model.DeviceLink
import com.vex.connect.core.domain.model.LinkNotice
import com.vex.connect.core.domain.model.NearbyPc
import com.vex.connect.core.domain.model.PairingUi
import com.vex.connect.core.domain.repository.DeviceRepository
import com.vex.connect.core.domain.util.NearbyLabel
import com.vex.connect.core.domain.util.labelNearby
import com.vex.connect.core.domain.util.overallConnection
import com.vex.connect.core.link.LinkManager
import com.vex.connect.core.link.NsdDiscovery
import com.vex.connect.core.link.PairingRunner
import com.vex.connect.core.domain.repository.SettingsRepository
import com.vex.connect.core.domain.repository.TransferRepository
import com.vex.connect.core.domain.util.TransferFilter
import com.vex.connect.core.domain.util.sanitizeDeviceName
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

private val SHARE = SharingStarted.WhileSubscribed(5_000)

/** Settings as the whole app needs them; null until the saved values have been read. */
class RootViewModel(private val settingsRepo: SettingsRepository) : ViewModel() {
    val settings: StateFlow<AppSettings?> = settingsRepo.settings.stateIn(viewModelScope, SHARE, null)
    suspend fun finishOnboarding() = settingsRepo.setOnboardingDone(true)
}

data class HomeUiState(
    val connection: ConnectionState = ConnectionState.NotPaired,
    /** PCs files can be sent to right now. */
    val pcs: List<PcChoice> = emptyList(),
    /** What is waiting for an answer or moving, and the last few that ended. */
    val offers: List<IncomingOffer> = emptyList(),
    val active: List<ActiveTransfer> = emptyList(),
    val recent: List<TransferRecord> = emptyList(),
)

/** How many finished transfers Home shows. */
const val HOME_RECENT = 3

class HomeViewModel(devices: DeviceRepository, transfers: TransferRepository, links: LinkManager, manager: TransferManager) : ViewModel() {
    val state: StateFlow<HomeUiState> = combine(devices.devices, transfers.transfers, links.links, manager.offers, manager.active) { d, t, l, offers, active ->
        HomeUiState(
            connection = overallConnection(d, l),
            pcs = connectedChoices(d, l),
            offers = offers,
            active = active,
            recent = t.filter { !isUnfinished(it.status) }.take(HOME_RECENT),
        )
    }.stateIn(viewModelScope, SHARE, HomeUiState())
}

data class DeviceRowState(val device: PairedDevice, val link: DeviceLink, val fingerprint: String)

data class DevicesUiState(
    val rows: List<DeviceRowState> = emptyList(),
    val nearby: List<NearbyLabel> = emptyList(),
    val phoneName: String? = null,
    val notice: LinkNotice? = null,
)

/** Pure, so the empty cases (no PCs, nothing found, discovery unavailable) are unit-tested without Android. */
fun buildDevicesState(
    devices: List<PairedDevice>,
    links: Map<String, DeviceLink>,
    nearby: List<NearbyPc>,
    phoneName: String?,
    notice: LinkNotice?,
    fingerprintOf: (PairedDevice) -> String,
) = DevicesUiState(
    // One row per device id: two entries with the same id are the same device (ids are derived from the public key).
    rows = devices.distinctBy { it.id }.map { DeviceRowState(it, links[it.id] ?: DeviceLink(), fingerprintOf(it)) },
    nearby = labelNearby(nearby.distinctBy { it.id }, devices.map { it.id }.toSet()),
    phoneName = phoneName,
    notice = notice,
)

class DevicesViewModel(
    devices: DeviceRepository,
    settings: SettingsRepository,
    private val links: LinkManager,
    discovery: NsdDiscovery,
) : ViewModel() {
    val state: StateFlow<DevicesUiState> = combine(
        devices.devices,
        links.links,
        discovery.found,
        settings.settings,
        links.notice,
    ) { d, l, nearby, s, notice ->
        buildDevicesState(d, l, nearby, s.deviceName, notice, links::fingerprintOf)
    }.stateIn(viewModelScope, SHARE, DevicesUiState())

    fun rename(id: String, raw: String): Boolean {
        val cleaned = sanitizeDeviceName(raw) ?: return false
        viewModelScope.launch { links.rename(id, cleaned) }
        return true
    }

    fun disconnect(id: String) = links.disconnect(id)
    fun reconnect(id: String) = links.reconnect(id)
    fun remove(id: String) {
        viewModelScope.launch { links.remove(id) }
    }

    fun dismissNotice(id: Long) = links.dismissNotice(id)
}

class PairViewModel(private val runner: PairingRunner) : ViewModel() {
    val state: StateFlow<PairingUi> = runner.state

    fun start(text: String) {
        // The camera reports the same code on many frames; only the first one starts pairing.
        if (runner.state.value is PairingUi.Idle) runner.start(text)
    }
    fun answer(accept: Boolean) = runner.answer(accept)
    fun cancel() = runner.cancel()

    override fun onCleared() {
        // Leaving the screen abandons an unfinished pairing. A finished one is already saved; this only resets the screen.
        runner.cancel()
    }
}

/** A connected PC a transfer can be sent to. */
data class PcChoice(val id: String, val name: String)

data class TransfersUiState(
    val filter: TransferFilter = TransferFilter.All,
    /** Finished transfers (and history), already filtered. Rows that are still running are shown as [active] instead. */
    val items: List<TransferRecord> = emptyList(),
    /** True when there is no history at all (as opposed to the filter hiding everything). */
    val historyEmpty: Boolean = true,
    val active: List<ActiveTransfer> = emptyList(),
    val offers: List<IncomingOffer> = emptyList(),
    /** PCs that are connected right now (files can only be sent to these). */
    val connected: List<PcChoice> = emptyList(),
    /** Readable name of the folder received files go to, or null when none was chosen yet. */
    val folderLabel: String? = null,
    val folderChosen: Boolean = false,
    val message: String? = null,
)

/** Pure, so it is unit-tested without Android. */
fun buildTransfersState(filter: TransferFilter, all: List<TransferRecord>): TransfersUiState {
    // A row that is still unfinished belongs to a transfer shown in the "running" list, not in the history.
    val finished = all.filter { !isUnfinished(it.status) }
    return TransfersUiState(filter = filter, items = filter.apply(finished), historyEmpty = finished.isEmpty())
}

const val RECONNECTING = "Reconnecting to the PC…"

/** How long a send waits for the link to come back after the file picker closed. */
const val RECONNECT_WAIT_MS = 10_000L

/** True once the PC's link is up, false if it is not up within [timeoutMs]. */
suspend fun awaitConnected(links: StateFlow<Map<String, DeviceLink>>, deviceId: String, timeoutMs: Long): Boolean =
    withTimeoutOrNull(timeoutMs) { links.first { it[deviceId]?.phase == LinkPhase.Connected } } != null

/** The PCs a file can be sent to: paired, and with a live link. */
fun connectedChoices(devices: List<PairedDevice>, links: Map<String, DeviceLink>): List<PcChoice> =
    devices.distinctBy { it.id }.filter { links[it.id]?.phase == LinkPhase.Connected }.map { PcChoice(it.id, it.name) }

class TransfersViewModel(
    private val repo: TransferRepository,
    private val manager: TransferManager,
    private val links: LinkManager,
    private val devices: DeviceRepository,
    private val settings: SettingsRepository,
    private val files: FileStore,
    private val shared: StateFlow<List<String>>,
    private val setShared: (List<String>) -> Unit,
) : ViewModel() {
    private val filter = MutableStateFlow(TransferFilter.All)

    /** How many files other apps shared with VEX Connect and are waiting for a PC to be chosen. */
    val sharedCount: StateFlow<Int> = shared.map { it.size }.stateIn(viewModelScope, SHARE, 0)

    /** Sends the shared files to the chosen PC, then forgets them. */
    fun sendShared(deviceId: String) {
        val uris = shared.value
        setShared(emptyList())
        if (uris.isNotEmpty()) send(deviceId, uris)
    }

    fun dropShared() = setShared(emptyList())

    private val live = combine(manager.active, manager.offers, manager.message) { a, o, m -> Triple(a, o, m) }
    private val where = combine(devices.devices, links.links, settings.settings) { d, l, s -> Triple(d, l, s) }

    val state: StateFlow<TransfersUiState> =
        combine(filter, repo.transfers, live, where) { f, all, (active, offers, message), (devs, linkMap, s) ->
            val folder = s.receiveFolderUri
            buildTransfersState(f, all).copy(
                active = active,
                offers = offers,
                connected = connectedChoices(devs, linkMap),
                folderLabel = folder?.let { files.folderLabel(it) },
                folderChosen = folder != null,
                message = message,
            )
        }.stateIn(viewModelScope, SHARE, TransfersUiState())

    fun setFilter(f: TransferFilter) {
        filter.value = f
    }

    fun clearHistory() {
        viewModelScope.launch { repo.clearHistory() }
    }

    /**
     * Sends the picked files to a PC. Every way this can fail ends in a message on the Transfers screen: nothing is dropped
     * silently. [deviceId] is the PC chosen when the button was tapped (null if there was none).
     */
    fun send(deviceId: String?, uris: List<String>) {
        viewModelScope.launch(Dispatchers.IO) {
            try {
                if (deviceId == null) {
                    notify("No PC was chosen for these files. Connect to a PC, then choose the files again.")
                    return@launch
                }
                // Returning from Android's file picker can find the link to the PC still reconnecting: wait for it.
                if (links.links.value[deviceId]?.phase != LinkPhase.Connected) {
                    notify(RECONNECTING)
                    if (!awaitConnected(links.links, deviceId, RECONNECT_WAIT_MS)) {
                        notify("Could not reach the PC. Open VEX on the PC, make sure both are on the same Wi-Fi, then choose the files again.")
                        return@launch
                    }
                    if (manager.message.value == RECONNECTING) manager.clearMessage()
                }
                val picked = uris.mapNotNull { files.stat(it) }
                val problem = when {
                    picked.isEmpty() -> "None of the chosen files could be read. The app that provides them may not allow access."
                    else -> manager.send(deviceId, picked)
                }
                if (problem != null) notify(problem)
                else if (picked.size < uris.size) notify("${uris.size - picked.size} of the chosen files could not be read and were skipped.")
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                runCatching { android.util.Log.e("VexConnect", "Starting the transfer failed", e) }
                notify("Could not start the transfer (${e.javaClass.simpleName}${e.message?.let { ": $it" } ?: ""}). Try again.")
            }
        }
    }

    private fun notify(text: String) = manager.postMessage(text)

    fun cancel(key: String) = manager.cancel(key)
    fun decline(key: String) = manager.decline(key)

    fun accept(key: String) {
        viewModelScope.launch(Dispatchers.IO) { manager.accept(key)?.let(::notify) }
    }

    fun retry(recordId: Long) {
        viewModelScope.launch(Dispatchers.IO) { manager.retry(recordId)?.let(::notify) }
    }

    fun dismissMessage() = manager.clearMessage()

    /** The user picked a folder in Android's folder picker (the screen already asked Android to keep the permission). */
    fun setFolder(uri: String) {
        viewModelScope.launch { settings.setReceiveFolder(uri) }
    }

    /** Chooses the folder, then accepts the waiting offer (the "Choose folder and accept" button). */
    fun setFolderAndAccept(uri: String, key: String) {
        viewModelScope.launch(Dispatchers.IO) {
            settings.setReceiveFolder(uri)
            manager.accept(key)?.let(::notify)
        }
    }
}

class SettingsViewModel(private val repo: SettingsRepository) : ViewModel() {
    val settings: StateFlow<AppSettings> = repo.settings.stateIn(viewModelScope, SHARE, AppSettings())
    private val _nameError = MutableStateFlow<String?>(null)
    val nameError: StateFlow<String?> = _nameError.asStateFlow()

    fun setTheme(mode: ThemeMode) {
        viewModelScope.launch { repo.setThemeMode(mode) }
    }

    /** Returns true when the name was accepted (the dialog can close). */
    fun saveName(raw: String): Boolean {
        val cleaned = sanitizeDeviceName(raw)
        if (cleaned == null) {
            _nameError.value = "Enter a name"
            return false
        }
        _nameError.value = null
        viewModelScope.launch { repo.setDeviceName(cleaned) }
        return true
    }

    fun resetName() {
        _nameError.value = null
        viewModelScope.launch { repo.setDeviceName(null) }
    }

    fun clearNameError() {
        _nameError.value = null
    }

    fun showIntroAgain() {
        viewModelScope.launch { repo.setOnboardingDone(false) }
    }
}

class AppViewModelFactory(private val c: AppContainer) : ViewModelProvider.Factory {
    @Suppress("UNCHECKED_CAST")
    override fun <T : ViewModel> create(modelClass: Class<T>): T {
        val vm: ViewModel = when {
            modelClass.isAssignableFrom(RootViewModel::class.java) -> RootViewModel(c.settings)
            modelClass.isAssignableFrom(HomeViewModel::class.java) -> HomeViewModel(c.devices, c.transfers, c.links, c.transferManager)
            modelClass.isAssignableFrom(DevicesViewModel::class.java) -> DevicesViewModel(c.devices, c.settings, c.links, c.discovery)
            modelClass.isAssignableFrom(PairViewModel::class.java) -> PairViewModel(c.pairing)
            modelClass.isAssignableFrom(TransfersViewModel::class.java) -> TransfersViewModel(c.transfers, c.transferManager, c.links, c.devices, c.settings, c.files, c.shared, c::setShared)
            modelClass.isAssignableFrom(SettingsViewModel::class.java) -> SettingsViewModel(c.settings)
            else -> throw IllegalArgumentException("Unknown ViewModel: ${modelClass.name}")
        }
        return vm as T
    }
}
