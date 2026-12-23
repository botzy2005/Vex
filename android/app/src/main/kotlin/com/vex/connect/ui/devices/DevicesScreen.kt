package com.vex.connect.ui.devices

import android.os.Build
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.PhoneAndroid
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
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
import com.vex.connect.core.domain.model.LinkPhase
import com.vex.connect.ui.AppViewModelFactory
import com.vex.connect.ui.DeviceRowState
import com.vex.connect.ui.DevicesUiState
import com.vex.connect.ui.DevicesViewModel

private sealed interface Dialog {
    data class Rename(val row: DeviceRowState) : Dialog
    data class Remove(val row: DeviceRowState) : Dialog
}

/** "Just now", "5 min ago", "3 h ago", or "2 d ago". */
fun lastSeenText(lastSeenMillis: Long?, nowMillis: Long): String {
    if (lastSeenMillis == null) return "Never connected"
    val s = ((nowMillis - lastSeenMillis) / 1000).coerceAtLeast(0)
    return when {
        s < 60 -> "Seen just now"
        s < 3600 -> "Seen ${s / 60} min ago"
        s < 86_400 -> "Seen ${s / 3600} h ago"
        else -> "Seen ${s / 86_400} d ago"
    }
}

/**
 * Keys of the Devices list. Paired PCs and PCs found on the network are different rows of the SAME lazy list, and a paired
 * PC that is also announcing itself legitimately appears in both with the same device id, so each row kind has its own
 * namespace. (Using the bare id for both made Compose throw "Key ... was already used" when Devices opened.)
 */
fun pairedKey(deviceId: String) = "paired:$deviceId"
fun nearbyKey(deviceId: String) = "nearby:$deviceId"
fun noticeKey(noticeId: Long) = "notice:$noticeId"

/** Every key the list will use for this state, in order. Used by the tests to prove they are unique. */
fun devicesListKeys(state: DevicesUiState): List<String> =
    listOfNotNull(state.notice?.let { noticeKey(it.id) }) +
        state.rows.map { pairedKey(it.device.id) } +
        state.nearby.map { nearbyKey(it.pc.id) }

@Composable
fun DevicesScreen(factory: AppViewModelFactory, contentPadding: PaddingValues, onPair: () -> Unit) {
    val vm: DevicesViewModel = viewModel(factory = factory)
    val state by vm.state.collectAsStateWithLifecycle()
    DevicesContent(
        state = state,
        contentPadding = contentPadding,
        onPair = onPair,
        onRename = vm::rename,
        onToggle = { row -> if (row.link.held) vm.reconnect(row.device.id) else vm.disconnect(row.device.id) },
        onRemove = { vm.remove(it.device.id) },
        onDismissNotice = vm::dismissNotice,
    )
}

/** The Devices screen without its ViewModel, so it can be shown (and tested) with any state. */
@Composable
fun DevicesContent(
    state: DevicesUiState,
    contentPadding: PaddingValues,
    onPair: () -> Unit,
    onRename: (id: String, name: String) -> Boolean,
    onToggle: (DeviceRowState) -> Unit,
    onRemove: (DeviceRowState) -> Unit,
    onDismissNotice: (Long) -> Unit,
) {
    var dialog by remember { mutableStateOf<Dialog?>(null) }

    LazyColumn(
        contentPadding = PaddingValues(
            start = Spacing.screen,
            end = Spacing.screen,
            top = contentPadding.calculateTopPadding(),
            bottom = contentPadding.calculateBottomPadding() + Spacing.xl,
        ),
        verticalArrangement = Arrangement.spacedBy(Spacing.md),
    ) {
        item { ScreenHeader("Devices", subtitle = "The PCs this phone trusts") }
        state.notice?.let { n ->
            item(key = noticeKey(n.id)) {
                VexCard {
                    Text(n.text, style = MaterialTheme.typography.bodyMedium)
                    VexTextButton("Dismiss", { onDismissNotice(n.id) })
                }
            }
        }
        item { SectionLabel("This phone") }
        item {
            VexCard {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Spacing.md)) {
                    Icon(Icons.Rounded.PhoneAndroid, contentDescription = null, tint = VexTheme.extras.textDim)
                    Column(Modifier.weight(1f)) {
                        Text(state.phoneName ?: Build.MODEL, style = MaterialTheme.typography.titleMedium)
                        Text(
                            "Android ${Build.VERSION.RELEASE} · ${Build.MANUFACTURER.replaceFirstChar { it.uppercase() }} ${Build.MODEL}",
                            style = MaterialTheme.typography.bodySmall,
                            color = VexTheme.extras.textDim,
                        )
                    }
                    StatusPill(if (state.rows.isEmpty()) "Not paired" else "Paired", if (state.rows.isEmpty()) Tone.Warn else Tone.Ok)
                }
            }
        }
        item { SectionLabel("Paired PCs") }
        if (state.rows.isEmpty()) {
            item {
                EmptyState(
                    icon = Icons.Rounded.Computer,
                    title = "No PCs paired",
                    body = "Turn on VEX Connect in VEX on your PC (Settings, Phone), then scan the QR code it shows.",
                )
            }
        } else {
            items(state.rows, key = { pairedKey(it.device.id) }) { row ->
                DeviceCard(
                    row = row,
                    onRename = { dialog = Dialog.Rename(row) },
                    onToggle = { onToggle(row) },
                    onRemove = { dialog = Dialog.Remove(row) },
                )
            }
        }
        item { VexButton("Pair a PC", onPair, Modifier.fillMaxWidth(), leading = Icons.Rounded.QrCodeScanner, quiet = state.rows.isNotEmpty()) }
        item { SectionLabel("Found on this network") }
        if (state.nearby.isEmpty()) {
            item {
                Text(
                    "No VEX PCs announced on this Wi-Fi. They appear here while VEX Connect is on.",
                    style = MaterialTheme.typography.bodySmall,
                    color = VexTheme.extras.textDim,
                )
            }
        } else {
            items(state.nearby, key = { nearbyKey(it.pc.id) }) { n ->
                VexCard {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Spacing.md)) {
                        Icon(Icons.Rounded.Computer, contentDescription = null, tint = VexTheme.extras.textDim)
                        Column(Modifier.weight(1f)) {
                            Text(n.label, style = MaterialTheme.typography.titleSmall)
                            Text(
                                if (n.paired) "Already paired" else "Not paired. Scan its QR code to pair.",
                                style = MaterialTheme.typography.bodySmall,
                                color = VexTheme.extras.textDim,
                            )
                        }
                    }
                }
            }
        }
    }

    when (val d = dialog) {
        is Dialog.Rename -> RenameDialog(d.row.device.name, onDismiss = { dialog = null }) { name ->
            if (onRename(d.row.device.id, name)) dialog = null
        }
        is Dialog.Remove -> AlertDialog(
            onDismissRequest = { dialog = null },
            title = { Text("Remove ${d.row.device.name}?") },
            text = { Text("This phone will forget the PC, and the PC is told to forget this phone if it is connected. You will need to pair again to reconnect.") },
            confirmButton = { VexTextButton("Remove", { onRemove(d.row); dialog = null }) },
            dismissButton = { VexTextButton("Cancel", { dialog = null }) },
        )
        null -> {}
    }
}

@Composable
private fun DeviceCard(row: DeviceRowState, onRename: () -> Unit, onToggle: () -> Unit, onRemove: () -> Unit) {
    var menu by remember { mutableStateOf(false) }
    val (pill, tone) = when (row.link.phase) {
        LinkPhase.Connected -> "Connected" to Tone.Ok
        LinkPhase.Connecting -> "Connecting" to Tone.Accent
        LinkPhase.Offline -> "Offline" to Tone.Neutral
    }
    VexCard {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Spacing.md)) {
            Icon(Icons.Rounded.Computer, contentDescription = null, tint = VexTheme.extras.textDim)
            Column(Modifier.weight(1f)) {
                Text(row.device.name, style = MaterialTheme.typography.titleMedium)
                Text(
                    lastSeenText(row.device.lastSeenMillis, System.currentTimeMillis()),
                    style = MaterialTheme.typography.bodySmall,
                    color = VexTheme.extras.textDim,
                )
            }
            StatusPill(pill, tone)
            Box {
                IconButton(onClick = { menu = true }) { Icon(Icons.Rounded.MoreVert, contentDescription = "Options for ${row.device.name}", tint = VexTheme.extras.textDim) }
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    DropdownMenuItem(text = { Text("Rename") }, onClick = { menu = false; onRename() })
                    if (!row.link.held) DropdownMenuItem(text = { Text("Disconnect") }, onClick = { menu = false; onToggle() })
                    DropdownMenuItem(text = { Text("Remove", color = MaterialTheme.colorScheme.error) }, onClick = { menu = false; onRemove() })
                }
            }
        }
        val detail = row.link.detail
        if (row.link.phase != LinkPhase.Connected && detail != null) {
            Text(
                detail,
                style = MaterialTheme.typography.bodySmall,
                color = VexTheme.extras.textDim,
                modifier = Modifier.padding(top = Spacing.sm),
            )
        }
        if (row.fingerprint.isNotEmpty()) {
            Text(
                "Fingerprint ${row.fingerprint}",
                style = MaterialTheme.typography.bodySmall,
                color = VexTheme.extras.textDim,
                modifier = Modifier.padding(top = Spacing.xs),
            )
        }
        if (row.link.held) VexButton("Reconnect", onToggle, Modifier.fillMaxWidth().padding(top = Spacing.md))
    }
}

@Composable
private fun RenameDialog(current: String, onDismiss: () -> Unit, onSave: (String) -> Unit) {
    var text by remember { mutableStateOf(current) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Rename PC") },
        text = {
            OutlinedTextField(value = text, onValueChange = { text = it.take(40) }, singleLine = true, label = { Text("Name") })
        },
        confirmButton = { VexTextButton("Save", { onSave(text) }, enabled = text.isNotBlank()) },
        dismissButton = { VexTextButton("Cancel", onDismiss) },
    )
}
