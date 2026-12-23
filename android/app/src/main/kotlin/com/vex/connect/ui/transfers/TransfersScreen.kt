package com.vex.connect.ui.transfers

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.FolderOpen
import androidx.compose.material.icons.rounded.SwapVert
import androidx.compose.material.icons.rounded.UploadFile
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.vex.connect.core.designsystem.components.Divider
import com.vex.connect.core.designsystem.components.EmptyState
import com.vex.connect.core.designsystem.components.ScreenHeader
import com.vex.connect.core.designsystem.components.SectionLabel
import com.vex.connect.core.designsystem.components.StatusPill
import com.vex.connect.core.designsystem.components.Tone
import com.vex.connect.core.designsystem.components.VexButton
import com.vex.connect.core.designsystem.components.VexCard
import com.vex.connect.core.designsystem.components.VexTextButton
import com.vex.connect.core.designsystem.theme.Spacing
import com.vex.connect.core.designsystem.theme.VexTheme
import com.vex.connect.core.domain.model.ActiveTransfer
import com.vex.connect.core.domain.model.IncomingOffer
import com.vex.connect.core.domain.model.TransferDirection
import com.vex.connect.core.domain.model.TransferRecord
import com.vex.connect.core.domain.model.TransferStatus
import com.vex.connect.core.domain.util.TransferFilter
import com.vex.connect.core.domain.util.canRetry
import com.vex.connect.core.domain.util.formatBytes
import com.vex.connect.ui.AppViewModelFactory
import com.vex.connect.ui.PcChoice
import com.vex.connect.ui.TransfersUiState
import com.vex.connect.ui.TransfersViewModel

/**
 * Keys of the Transfers list. Running transfers, waiting offers and history rows share one lazy list, so each kind has its
 * own namespace (the Devices screen once crashed because two row kinds used the same bare id as their key).
 */
fun activeKey(key: String) = "active:$key"
fun offerKey(key: String) = "offer:$key"
fun recordKey(id: Long) = "record:$id"

/** Every item key the list will use for this state. Used by the tests to prove they are unique. */
fun transfersListKeys(state: TransfersUiState): List<String> =
    state.offers.map { offerKey(it.key) } + state.active.map { activeKey(it.key) } + state.items.map { recordKey(it.id) }

@Composable
fun TransfersScreen(factory: AppViewModelFactory, contentPadding: PaddingValues) {
    val vm: TransfersViewModel = viewModel(factory = factory)
    val state by vm.state.collectAsStateWithLifecycle()
    val sharedCount by vm.sharedCount.collectAsStateWithLifecycle()
    TransfersContent(
        state = state,
        sharedCount = sharedCount,
        contentPadding = contentPadding,
        onFilter = vm::setFilter,
        onClear = vm::clearHistory,
        onSend = vm::send,
        onSendShared = vm::sendShared,
        onDropShared = vm::dropShared,
        onCancel = vm::cancel,
        onAccept = vm::accept,
        onDecline = vm::decline,
        onRetry = vm::retry,
        onDismissMessage = vm::dismissMessage,
        onFolder = vm::setFolder,
        onFolderAndAccept = vm::setFolderAndAccept,
    )
}

/** The Transfers screen without its ViewModel, so it can be shown (and tested) with any state. */
@Composable
fun TransfersContent(
    state: TransfersUiState,
    sharedCount: Int,
    contentPadding: PaddingValues,
    onFilter: (TransferFilter) -> Unit,
    onClear: () -> Unit,
    onSend: (deviceId: String?, uris: List<String>) -> Unit,
    onSendShared: (deviceId: String) -> Unit,
    onDropShared: () -> Unit,
    onCancel: (String) -> Unit,
    onAccept: (String) -> Unit,
    onDecline: (String) -> Unit,
    onRetry: (Long) -> Unit,
    onDismissMessage: () -> Unit,
    onFolder: (String) -> Unit,
    onFolderAndAccept: (uri: String, key: String) -> Unit,
) {
    var confirmClear by remember { mutableStateOf(false) }
    var target by remember { mutableStateOf<String?>(null) }
    var pendingOffer by remember { mutableStateOf<String?>(null) }
    // The PC a send goes to: the chosen one if it is still connected, otherwise the first connected PC.
    val sendTo = state.connected.firstOrNull { it.id == target } ?: state.connected.firstOrNull()

    // The PC is fixed when the button is tapped, not when the picker returns: the picker is another screen, and the link to the
    // PC may still be reconnecting when its result arrives. Saved, so it also survives the activity being recreated meanwhile.
    var pickTarget by rememberSaveable { mutableStateOf<String?>(null) }
    val pickFiles = rememberFilesPicker { uris ->
        val id = pickTarget
        pickTarget = null
        onSend(id, uris)
    }
    val pickFolder = rememberFolderPicker { uri ->
        val waiting = pendingOffer
        pendingOffer = null
        if (waiting != null) onFolderAndAccept(uri, waiting) else onFolder(uri)
    }

    LazyColumn(
        contentPadding = PaddingValues(
            start = Spacing.screen,
            end = Spacing.screen,
            top = contentPadding.calculateTopPadding(),
            bottom = contentPadding.calculateBottomPadding() + Spacing.xl,
        ),
        verticalArrangement = Arrangement.spacedBy(Spacing.md),
    ) {
        item(key = "header") { ScreenHeader("Transfers", subtitle = "Files sent to and received from your PC") }

        state.message?.let { m ->
            item(key = "message") {
                VexCard {
                    Text(m, style = MaterialTheme.typography.bodyMedium)
                    VexTextButton("Dismiss", onDismissMessage)
                }
            }
        }

        if (sharedCount > 0) {
            item(key = "shared") {
                VexCard {
                    Text(
                        "$sharedCount file${if (sharedCount == 1) "" else "s"} shared from another app",
                        style = MaterialTheme.typography.titleSmall,
                    )
                    if (state.connected.isEmpty()) {
                        Text(
                            "No PC is connected. Open VEX on your PC; the files stay here until you choose where to send them.",
                            style = MaterialTheme.typography.bodySmall,
                            color = VexTheme.extras.textDim,
                            modifier = Modifier.padding(top = Spacing.xs),
                        )
                    } else {
                        Text("Choose the PC to send to:", style = MaterialTheme.typography.bodySmall, color = VexTheme.extras.textDim, modifier = Modifier.padding(top = Spacing.xs))
                        state.connected.forEach { pc -> VexButton("Send to ${pc.name}", { onSendShared(pc.id) }, Modifier.fillMaxWidth().padding(top = Spacing.sm)) }
                    }
                    VexTextButton("Cancel", onDropShared)
                }
            }
        }

        items(state.offers, key = { offerKey(it.key) }) { offer ->
            OfferCard(
                offer = offer,
                folderChosen = state.folderChosen,
                onAccept = { onAccept(offer.key) },
                onChooseFolder = { pendingOffer = offer.key; pickFolder() },
                onDecline = { onDecline(offer.key) },
            )
        }

        item(key = "send") {
            SendCard(
                connected = state.connected,
                selected = sendTo,
                onSelect = { target = it.id },
                onPick = { pickTarget = sendTo?.id; pickFiles() },
            )
        }

        item(key = "folder") {
            VexCard {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Spacing.md)) {
                    Icon(Icons.Rounded.FolderOpen, contentDescription = null, tint = VexTheme.extras.textDim)
                    Column(Modifier.weight(1f)) {
                        Text("Received files are saved to", style = MaterialTheme.typography.bodySmall, color = VexTheme.extras.textDim)
                        Text(
                            state.folderLabel ?: if (state.folderChosen) "The chosen folder" else "No folder chosen yet",
                            style = MaterialTheme.typography.titleSmall,
                            maxLines = 1,
                        )
                    }
                    VexTextButton(if (state.folderChosen) "Change" else "Choose", { pendingOffer = null; pickFolder() })
                }
            }
        }

        if (state.active.isNotEmpty()) item(key = "label-active") { SectionLabel("In progress") }
        items(state.active, key = { activeKey(it.key) }) { t -> ActiveCard(t, onCancel = { onCancel(t.key) }) }

        item(key = "label-history") { SectionLabel("History") }
        item(key = "filters") {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Spacing.sm)) {
                TransferFilter.entries.forEach { f ->
                    FilterChip(selected = state.filter == f, onClick = { onFilter(f) }, label = { Text(f.name) })
                }
                Row(Modifier.weight(1f), horizontalArrangement = Arrangement.End) {
                    VexTextButton("Clear", onClick = { confirmClear = true }, enabled = !state.historyEmpty)
                }
            }
        }
        if (state.items.isEmpty()) {
            item(key = "empty") {
                EmptyState(
                    icon = Icons.Rounded.SwapVert,
                    title = if (state.historyEmpty) "No transfers yet" else "Nothing matches this filter",
                    body = if (state.historyEmpty) {
                        "Send files to your PC with the button above, or share them from the Gallery or Files app. Files from your PC arrive here and ask for your approval first."
                    } else {
                        "Choose All to see the whole history."
                    },
                )
            }
        } else {
            items(state.items, key = { recordKey(it.id) }) { r -> HistoryRow(r, onRetry = { onRetry(r.id) }) }
        }
    }

    if (confirmClear) {
        AlertDialog(
            onDismissRequest = { confirmClear = false },
            title = { Text("Clear transfer history?") },
            text = { Text("This removes the list on this phone. It does not delete any received files.") },
            confirmButton = { VexTextButton("Clear", onClick = { onClear(); confirmClear = false }) },
            dismissButton = { VexTextButton("Cancel", onClick = { confirmClear = false }) },
        )
    }
}

@Composable
private fun SendCard(connected: List<PcChoice>, selected: PcChoice?, onSelect: (PcChoice) -> Unit, onPick: () -> Unit) {
    VexCard {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Spacing.md)) {
            Icon(Icons.Rounded.UploadFile, contentDescription = null, tint = VexTheme.extras.textDim)
            Column(Modifier.weight(1f)) {
                Text("Send files to a PC", style = MaterialTheme.typography.titleSmall)
                Text(
                    if (connected.isEmpty()) "Connect to a PC first. Open VEX on the PC and check the Devices tab."
                    else "Choose files. The PC asks before it accepts them.",
                    style = MaterialTheme.typography.bodySmall,
                    color = VexTheme.extras.textDim,
                )
            }
        }
        if (connected.size > 1) {
            Row(Modifier.padding(top = Spacing.sm), horizontalArrangement = Arrangement.spacedBy(Spacing.sm)) {
                connected.forEach { pc -> FilterChip(selected = pc.id == selected?.id, onClick = { onSelect(pc) }, label = { Text(pc.name) }) }
            }
        }
        VexButton(
            text = selected?.let { "Choose files for ${it.name}" } ?: "Choose files",
            onClick = onPick,
            enabled = selected != null,
            modifier = Modifier.fillMaxWidth().padding(top = Spacing.md),
        )
    }
}

@Composable
private fun OfferCard(offer: IncomingOffer, folderChosen: Boolean, onAccept: () -> Unit, onChooseFolder: () -> Unit, onDecline: () -> Unit) {
    VexCard {
        Text(
            "${offer.deviceName} wants to send ${offer.files.size} file${if (offer.files.size == 1) "" else "s"} (${formatBytes(offer.totalBytes)})",
            style = MaterialTheme.typography.titleSmall,
        )
        offer.files.take(3).forEach {
            Text("${it.name} · ${formatBytes(it.size)}", style = MaterialTheme.typography.bodySmall, color = VexTheme.extras.textDim, maxLines = 1)
        }
        if (offer.files.size > 3) {
            Text("and ${offer.files.size - 3} more", style = MaterialTheme.typography.bodySmall, color = VexTheme.extras.textDim)
        }
        Row(
            Modifier.fillMaxWidth().padding(top = Spacing.md),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Spacing.sm, Alignment.End),
        ) {
            VexTextButton("Decline", onDecline)
            VexButton(if (folderChosen) "Accept" else "Choose folder and accept", if (folderChosen) onAccept else onChooseFolder)
        }
    }
}

@Composable
private fun ActiveCard(t: ActiveTransfer, onCancel: () -> Unit) {
    VexCard {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Spacing.md)) {
            Icon(
                if (t.direction == TransferDirection.Sent) Icons.Rounded.ArrowUpward else Icons.Rounded.ArrowDownward,
                contentDescription = t.direction.name,
                tint = VexTheme.extras.textDim,
            )
            Column(Modifier.weight(1f)) {
                Text(activeTitle(t), style = MaterialTheme.typography.titleSmall)
                Text(activeFileLabel(t), style = MaterialTheme.typography.bodySmall, color = VexTheme.extras.textDim, maxLines = 1)
            }
            VexTextButton("Cancel", onCancel)
        }
        LinearProgressIndicator(progress = { t.percent / 100f }, modifier = Modifier.fillMaxWidth().padding(top = Spacing.sm))
        Row(Modifier.fillMaxWidth().padding(top = Spacing.xs), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(activeDetail(t), style = MaterialTheme.typography.bodySmall, color = VexTheme.extras.textDim)
            Text(activeSize(t), style = MaterialTheme.typography.bodySmall, color = VexTheme.extras.textDim)
        }
    }
}

/** One finished file: what it was, and either when it ended or what became of it. */
@Composable
fun HistoryRow(r: TransferRecord, onRetry: () -> Unit) {
    Column {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Spacing.md)) {
            Icon(
                if (r.direction == TransferDirection.Sent) Icons.Rounded.ArrowUpward else Icons.Rounded.ArrowDownward,
                contentDescription = r.direction.name,
                tint = VexTheme.extras.textDim,
            )
            Column(Modifier.weight(1f)) {
                Text(r.fileName, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(historyDetail(r), style = MaterialTheme.typography.bodySmall, color = VexTheme.extras.textDim)
            }
            // What went well needs no label; what did not stands out.
            if (r.status == TransferStatus.Completed) {
                Text(whenText(r.finishedAtMillis), style = MaterialTheme.typography.bodySmall, color = VexTheme.extras.textDim)
            } else {
                val (label, tone) = when (r.status) {
                    TransferStatus.Completed -> "Done" to Tone.Ok
                    TransferStatus.Failed -> "Failed" to Tone.Danger
                    TransferStatus.Cancelled -> "Cancelled" to Tone.Neutral
                    TransferStatus.Paused -> "Paused" to Tone.Warn
                    TransferStatus.InProgress -> "Running" to Tone.Accent
                    TransferStatus.Queued -> "Queued" to Tone.Neutral
                }
                StatusPill(label, tone)
            }
        }
        if (canRetry(r)) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) { VexTextButton("Send again", onRetry) }
        }
        Divider(Modifier.padding(top = Spacing.md))
    }
}
