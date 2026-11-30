package com.vex.connect.ui.transfers

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext

/** Keeps read access to a picked file across app restarts when the provider allows it (so a failed send can be retried). */
private fun keepRead(context: Context, uri: Uri) {
    runCatching { context.contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION) }
}

/** Android's file picker, several files at once. No storage permission is needed: the system hands over the chosen files. */
@Composable
fun rememberFilesPicker(onPicked: (List<String>) -> Unit): () -> Unit {
    val context = LocalContext.current
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) {
            uris.forEach { keepRead(context, it) }
            onPicked(uris.map { it.toString() })
        }
    }
    return { launcher.launch(arrayOf("*/*")) }
}

/**
 * Android's folder picker. The permission to write there is kept (it would otherwise end when the app closes), so received
 * files can be saved later without asking again.
 */
@Composable
fun rememberFolderPicker(onPicked: (String) -> Unit): () -> Unit {
    val context = LocalContext.current
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) {
            runCatching {
                context.contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
                )
            }
            onPicked(uri.toString())
        }
    }
    return { launcher.launch(null) }
}
