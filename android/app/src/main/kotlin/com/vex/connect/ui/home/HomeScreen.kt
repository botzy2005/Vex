package com.vex.connect.ui.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material.icons.rounded.UploadFile
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.vex.connect.core.designsystem.components.SectionLabel
import com.vex.connect.core.designsystem.components.StatusPill
import com.vex.connect.core.designsystem.components.StepRow
import com.vex.connect.core.designsystem.components.VexButton
import com.vex.connect.core.designsystem.components.VexCard
import com.vex.connect.core.designsystem.components.VexMark
import com.vex.connect.core.designsystem.components.VexTextButton
import com.vex.connect.core.designsystem.theme.Spacing
import com.vex.connect.core.designsystem.theme.VexTheme
import com.vex.connect.ui.AppViewModelFactory
import com.vex.connect.ui.HomeUiState
import com.vex.connect.ui.HomeViewModel
import com.vex.connect.ui.PcChoice
import com.vex.connect.ui.TransfersViewModel
import com.vex.connect.ui.presentConnection
import com.vex.connect.ui.transfers.HistoryRow
import com.vex.connect.ui.transfers.activeDetail
import com.vex.connect.ui.transfers.activeTitle
import com.vex.connect.ui.transfers.rememberFilesPicker
import com.vex.connect.core.domain.model.ConnectionState

@Composable
fun HomeScreen(factory: AppViewModelFactory, contentPadding: PaddingValues, onPair: () -> Unit, onTransfers: () -> Unit) {
    val vm: HomeViewModel = viewModel(factory = factory)
    val sender: TransfersViewModel = viewModel(factory = factory)
    val state by vm.state.collectAsStateWithLifecycle()
    // Fixed when the button is tapped, as on the Transfers screen: the link may still be coming back when the picker returns.
    var pickTarget by rememberSaveable { mutableStateOf<String?>(null) }
    val pickFiles = rememberFilesPicker { uris ->
        sender.send(pickTarget, uris)
        pickTarget = null
        onTransfers()
    }
    HomeContent(
        state = state,
        contentPadding = contentPadding,
        onPair = onPair,
        onTransfers = onTransfers,
        onSend = { pc -> pickTarget = pc.id; pickFiles() },
        onRetry = { sender.retry(it); onTransfers() },
    )
}

/** Home without its ViewModel, so it can be shown (and tested) with any state. */
@Composable
fun HomeContent(
    state: HomeUiState,
    contentPadding: PaddingValues,
    onPair: () -> Unit,
    onTransfers: () -> Unit,
    onSend: (PcChoice) -> Unit,
    onRetry: (Long) -> Unit,
) {
    val connection = presentConnection(state.connection)
    val notPaired = state.connection is ConnectionState.NotPaired

    LazyColumn(
        contentPadding = PaddingValues(
            start = Spacing.screen,
            end = Spacing.screen,
            top = contentPadding.calculateTopPadding() + Spacing.sm,
            bottom = contentPadding.calculateBottomPadding() + Spacing.xl,
        ),
        verticalArrangement = Arrangement.spacedBy(Spacing.md),
    ) {
        item(key = "top") {
            Row(Modifier.fillMaxWidth().padding(top = Spacing.sm), verticalAlignment = Alignment.CenterVertically) {
                VexMark(size = 26.dp)
                Text("VEX Connect", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f).padding(start = Spacing.md))
                StatusPill(connection.pill, connection.tone, pulsing = connection.pulsing)
            }
        }
        item(key = "state") {
            Column(Modifier.fillMaxWidth().padding(top = Spacing.xxl, bottom = Spacing.sm)) {
                Text(connection.title, style = MaterialTheme.typography.displaySmall)
                Text(
                    when (state.connection) {
                        is ConnectionState.NotPaired -> "Pair this phone with VEX on your PC. Both need to be on the same Wi-Fi network."
                        is ConnectionState.Connected -> "Linked over your own network. You can also share files to VEX Connect from any app."
                        is ConnectionState.Connecting -> "Looking for your PC on this network."
                        is ConnectionState.Offline -> "Open VEX on your PC, turn VEX Connect on, and make sure both are on the same Wi-Fi."
                    },
                    style = MaterialTheme.typography.bodyLarge,
                    color = VexTheme.extras.textDim,
                    modifier = Modifier.padding(top = Spacing.sm),
                )
                if (notPaired) {
                    VexButton("Pair a PC", onPair, Modifier.fillMaxWidth().padding(top = Spacing.xl), leading = Icons.Rounded.QrCodeScanner)
                } else if (state.pcs.isNotEmpty()) {
                    state.pcs.forEachIndexed { i, pc ->
                        VexButton(
                            if (state.pcs.size == 1) "Send files" else "Send files to ${pc.name}",
                            { onSend(pc) },
                            Modifier.fillMaxWidth().padding(top = if (i == 0) Spacing.xl else Spacing.sm),
                            leading = Icons.Rounded.UploadFile,
                        )
                    }
                }
            }
        }
        items(state.offers, key = { "offer:${it.key}" }) { o ->
            VexCard(onClick = onTransfers) {
                Text("${o.deviceName} wants to send ${o.files.size} file${if (o.files.size == 1) "" else "s"}", style = MaterialTheme.typography.titleMedium)
                Text("Tap to look and answer", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(top = Spacing.xs))
            }
        }
        items(state.active, key = { "active:${it.key}" }) { t ->
            VexCard(onClick = onTransfers) {
                Text(activeTitle(t), style = MaterialTheme.typography.titleSmall)
                LinearProgressIndicator(progress = { t.percent / 100f }, modifier = Modifier.fillMaxWidth().padding(vertical = Spacing.sm))
                Text(activeDetail(t), style = MaterialTheme.typography.bodySmall, color = VexTheme.extras.textDim)
            }
        }
        if (state.recent.isNotEmpty()) {
            item(key = "recent") {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Bottom) {
                    SectionLabel("Recent", Modifier.weight(1f))
                    VexTextButton("See all", onTransfers)
                }
            }
            items(state.recent, key = { "record:${it.id}" }) { r -> HistoryRow(r, onRetry = { onRetry(r.id) }) }
        }
        if (notPaired) item(key = "how") { SectionLabel("How pairing works") }
        if (notPaired) item(key = "steps") {
            VexCard {
                Column(verticalArrangement = Arrangement.spacedBy(Spacing.lg)) {
                    StepRow(1, "Open VEX on your PC", "Open VEX Connect and choose Pair a new phone. VEX shows a QR code that expires after a couple of minutes.")
                    StepRow(2, "Scan the code with this phone", "The code carries only temporary pairing information, never a permanent secret.")
                    StepRow(3, "Confirm on both screens", "You compare a 6-digit code on the PC and the phone before either trusts the other.")
                }
            }
        }
    }
}
