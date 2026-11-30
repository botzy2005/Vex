package com.vex.connect.core.data

import androidx.datastore.preferences.core.mutablePreferencesOf
import com.vex.connect.core.domain.model.DeviceKind
import com.vex.connect.core.domain.model.ThemeMode
import com.vex.connect.core.domain.model.TransferDirection
import com.vex.connect.core.domain.model.TransferStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

class MappingTest {
    @Test
    fun deviceEntityMapsAndUnknownKindFallsBack() {
        val known = DeviceEntity("a", "Laptop", "Windows", 5, null).toDomain()
        assertEquals(DeviceKind.Windows, known.kind)
        assertEquals(5L, known.pairedAtMillis)
        assertEquals(DeviceKind.Windows, DeviceEntity("b", "X", "Hologram", 1, 2).toDomain().kind)
    }

    @Test
    fun pairingFieldsSurviveTheRoundTripBetweenEntityAndDomain() {
        val d = com.vex.connect.core.domain.model.PairedDevice(
            id = "id", name = "PC", kind = DeviceKind.Windows, pairedAtMillis = 3, lastSeenMillis = 4,
            publicKeyHex = "aa", tlsFingerprintHex = "bb", lastAddress = "192.168.1.2", lastPort = 47821,
        )
        assertEquals(d, d.toEntity().toDomain())
    }

    @Test
    fun transferEntityMapsAndUnknownValuesAreSafe() {
        val t = TransferEntity(7, "PC", "a.jpg", 10, "Sent", "Completed", 1, 2).toDomain()
        assertEquals(TransferDirection.Sent, t.direction)
        assertEquals(TransferStatus.Completed, t.status)
        val odd = TransferEntity(8, "PC", "b", 1, "Sideways", "Teleported", 1, null).toDomain()
        assertEquals(TransferStatus.Failed, odd.status)
        assertNull(odd.finishedAtMillis)
    }

    @Test
    fun emptyPreferencesGiveDefaults() {
        val s = mutablePreferencesOf().toAppSettings()
        assertEquals(ThemeMode.Dark, s.themeMode)
        assertNull(s.deviceName)
        assertFalse(s.onboardingDone)
    }

    @Test
    fun storedPreferencesAreReadAndDamagedOnesIgnored() {
        val p = mutablePreferencesOf().apply {
            this[SettingKeys.theme] = "Light"
            this[SettingKeys.deviceName] = "  Nord   CE3 "
            this[SettingKeys.onboardingDone] = true
        }
        val s = p.toAppSettings()
        assertEquals(ThemeMode.Light, s.themeMode)
        assertEquals("Nord CE3", s.deviceName)
        assertEquals(true, s.onboardingDone)
        val odd = mutablePreferencesOf().apply { this[SettingKeys.theme] = "Neon" }
        assertEquals(ThemeMode.Dark, odd.toAppSettings().themeMode)
    }
}

class TransferMappingTest {
    @Test fun newColumnsRoundTrip() {
        val record = com.vex.connect.core.domain.model.TransferRecord(
            id = 5, deviceName = "PC", fileName = "a.mp4", sizeBytes = 99, direction = TransferDirection.Sent,
            status = TransferStatus.Failed, startedAtMillis = 10, finishedAtMillis = 20,
            deviceId = "dev", groupId = 7, bytesDone = 40, error = "Connection lost", sourceUri = "content://x/1",
        )
        assertEquals(record, record.toEntity().toDomain())
    }

    @Test fun rowsFromAnOlderVersionGetNeutralValues() {
        // what the migration gives existing rows
        val old = TransferEntity(1, "PC", "a", 1, "Sent", "Completed", 1, 2).toDomain()
        assertEquals("", old.deviceId)
        assertEquals(0L, old.groupId)
        assertNull(old.error)
        assertNull(old.sourceUri)
    }

    @Test fun receiveFolderSettingIsReadAndBlankIsIgnored() {
        val p = mutablePreferencesOf().apply { this[SettingKeys.receiveFolder] = "content://tree/primary%3ADownload" }
        assertEquals("content://tree/primary%3ADownload", p.toAppSettings().receiveFolderUri)
        val blank = mutablePreferencesOf().apply { this[SettingKeys.receiveFolder] = "  " }
        assertNull(blank.toAppSettings().receiveFolderUri)
        assertNull(mutablePreferencesOf().toAppSettings().receiveFolderUri)
    }
}
