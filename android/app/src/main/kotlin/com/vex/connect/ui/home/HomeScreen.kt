package com.vex.connect.ui.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.vex.connect.core.designsystem.components.Divider
import com.vex.connect.core.designsystem.components.SectionLabel
import com.vex.connect.core.designsystem.components.SettingRow
import com.vex.connect.core.designsystem.components.StatusPill
import com.vex.connect.core.designsystem.components.StepRow
import com.vex.connect.core.designsystem.components.VexButton
import com.vex.connect.core.designsystem.components.VexCard
import com.vex.connect.core.designsystem.components.VexMark
import com.vex.connect.core.designsystem.theme.Spacing
import com.vex.connect.core.designsystem.theme.VexTheme
import com.vex.connect.ui.AppViewModelFactory
import com.vex.connect.ui.HomeViewModel
import com.vex.connect.ui.presentConnection
import com.vex.connect.core.domain.model.ConnectionState

@Composable
fun HomeScreen(factory: AppViewModelFactory, contentPadding: PaddingValues, onPair: () -> Unit) {
    val vm: HomeViewModel = viewModel(factory = factory)
    val state by vm.state.collectAsStateWithLifecycle()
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
        item {
            Row(Modifier.fillMaxWidth().padding(top = Spacing.sm), verticalAlignment = Alignment.CenterVertically) {
                VexMark(size = 26.dp)
                Text("VEX Connect", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f).padding(start = Spacing.md))
                StatusPill(connection.pill, connection.tone, pulsing = connection.pulsing)
            }
        }
        item {
            Column(Modifier.fillMaxWidth().padding(top = Spacing.xxl, bottom = Spacing.sm)) {
                Text(connection.title, style = MaterialTheme.typography.displaySmall)
                Text(
                    when (state.connection) {
                        is ConnectionState.NotPaired -> "Pair this phone with VEX on your PC. Both need to be on the same Wi-Fi network."
                        is ConnectionState.Connected -> "Linked over your local network. Send files from the Transfers tab, or share them to VEX Connect from any app."
                        is ConnectionState.Connecting -> "Looking for your PC on this network."
                        is ConnectionState.Offline -> "Open VEX on your PC, turn VEX Connect on, and make sure both are on the same Wi-Fi."
                    },
                    style = MaterialTheme.typography.bodyLarge,
                    color = VexTheme.extras.textDim,
                    modifier = Modifier.padding(top = Spacing.sm),
                )
                if (notPaired) {
                    VexButton("Pair a PC", onPair, Modifier.fillMaxWidth().padding(top = Spacing.xl), leading = Icons.Rounded.QrCodeScanner)
                }
            }
        }
        if (!notPaired) item {
            VexCard {
                Count("Paired PCs", state.pairedCount)
                Divider()
                Count("Transfers", state.transferCount)
            }
        }
        if (notPaired) item { SectionLabel("How pairing works") }
        if (notPaired) item {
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

@Composable
private fun Count(label: String, value: Int) {
    SettingRow(title = label, trailing = { Text(value.toString(), style = MaterialTheme.typography.titleMedium, color = VexTheme.extras.textDim) })
}
