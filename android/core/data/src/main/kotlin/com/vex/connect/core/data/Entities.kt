package com.vex.connect.core.data

import androidx.room.ColumnInfo
import androidx.room.Entity
import androidx.room.PrimaryKey
import com.vex.connect.core.domain.model.DeviceKind
import com.vex.connect.core.domain.model.PairedDevice
import com.vex.connect.core.domain.model.TransferDirection
import com.vex.connect.core.domain.model.TransferRecord
import com.vex.connect.core.domain.model.TransferStatus

@Entity(tableName = "paired_devices")
data class DeviceEntity(
    @PrimaryKey val id: String,
    val name: String,
    /** [DeviceKind] name. Stored as text so adding a value later needs no migration. */
    val kind: String,
    @ColumnInfo(name = "paired_at") val pairedAt: Long,
    @ColumnInfo(name = "last_seen") val lastSeen: Long?,
    @ColumnInfo(name = "public_key") val publicKey: String = "",
    @ColumnInfo(name = "tls_fingerprint") val tlsFingerprint: String = "",
    @ColumnInfo(name = "last_address") val lastAddress: String? = null,
    @ColumnInfo(name = "last_port") val lastPort: Int? = null,
)

@Entity(tableName = "transfers")
data class TransferEntity(
    @PrimaryKey(autoGenerate = true) val id: Long = 0,
    @ColumnInfo(name = "device_name") val deviceName: String,
    @ColumnInfo(name = "file_name") val fileName: String,
    @ColumnInfo(name = "size_bytes") val sizeBytes: Long,
    val direction: String,
    val status: String,
    @ColumnInfo(name = "started_at") val startedAt: Long,
    @ColumnInfo(name = "finished_at") val finishedAt: Long?,
    // Added in database version 3 (Stage 3). The defaults match MIGRATION_2_3 exactly.
    @ColumnInfo(name = "device_id", defaultValue = "''") val deviceId: String = "",
    @ColumnInfo(name = "group_id", defaultValue = "0") val groupId: Long = 0,
    @ColumnInfo(name = "bytes_done", defaultValue = "0") val bytesDone: Long = 0,
    val error: String? = null,
    @ColumnInfo(name = "source_uri") val sourceUri: String? = null,
)

/** Unknown stored text (for example from a newer app version) falls back to a safe value instead of crashing. */
private inline fun <reified T : Enum<T>> String.toEnumOr(default: T): T =
    enumValues<T>().firstOrNull { it.name == this } ?: default

fun DeviceEntity.toDomain() = PairedDevice(
    id = id,
    name = name,
    kind = kind.toEnumOr(DeviceKind.Windows),
    pairedAtMillis = pairedAt,
    lastSeenMillis = lastSeen,
    publicKeyHex = publicKey,
    tlsFingerprintHex = tlsFingerprint,
    lastAddress = lastAddress,
    lastPort = lastPort,
)

fun PairedDevice.toEntity() = DeviceEntity(
    id = id,
    name = name,
    kind = kind.name,
    pairedAt = pairedAtMillis,
    lastSeen = lastSeenMillis,
    publicKey = publicKeyHex,
    tlsFingerprint = tlsFingerprintHex,
    lastAddress = lastAddress,
    lastPort = lastPort,
)

fun TransferEntity.toDomain() = TransferRecord(
    id = id,
    deviceName = deviceName,
    fileName = fileName,
    sizeBytes = sizeBytes,
    direction = direction.toEnumOr(TransferDirection.Received),
    status = status.toEnumOr(TransferStatus.Failed),
    startedAtMillis = startedAt,
    finishedAtMillis = finishedAt,
    deviceId = deviceId,
    groupId = groupId,
    bytesDone = bytesDone,
    error = error,
    sourceUri = sourceUri,
)

fun TransferRecord.toEntity() = TransferEntity(
    id = id,
    deviceName = deviceName,
    fileName = fileName,
    sizeBytes = sizeBytes,
    direction = direction.name,
    status = status.name,
    startedAt = startedAtMillis,
    finishedAt = finishedAtMillis,
    deviceId = deviceId,
    groupId = groupId,
    bytesDone = bytesDone,
    error = error,
    sourceUri = sourceUri,
)
