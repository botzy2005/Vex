package com.vex.connect

import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import com.vex.connect.ui.VexApp

class MainActivity : ComponentActivity() {
    // Links to paired PCs are kept only while the app is on screen (no background service in this stage).
    override fun onStart() {
        super.onStart()
        (application as VexConnectApp).container.links.setVisible(true)
    }

    override fun onStop() {
        (application as VexConnectApp).container.links.setVisible(false)
        super.onStop()
    }

    /** Files shared from another app arrive as ACTION_SEND / ACTION_SEND_MULTIPLE. Nothing is sent until the user picks a PC. */
    private fun handleShare(intent: Intent?) {
        val uris = sharedUris(intent)
        if (uris.isNotEmpty()) (application as VexConnectApp).container.setShared(uris.map { it.toString() })
    }

    @Suppress("DEPRECATION")
    private fun sharedUris(intent: Intent?): List<Uri> {
        intent ?: return emptyList()
        return when (intent.action) {
            Intent.ACTION_SEND -> listOfNotNull(
                if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java) else intent.getParcelableExtra(Intent.EXTRA_STREAM),
            )
            Intent.ACTION_SEND_MULTIPLE ->
                (if (Build.VERSION.SDK_INT >= 33) intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java) else intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM))
                    .orEmpty()
            else -> emptyList()
        }.filter { it.scheme == "content" }.take(100)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleShare(intent)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        installSplashScreen()
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null) handleShare(intent)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
        )
        val container = (application as VexConnectApp).container
        setContent {
            VexApp(
                container = container,
                onSystemBars = { dark ->
                    // Light themes need dark status-bar icons; this follows the theme the user picked in Settings.
                    enableEdgeToEdge(
                        statusBarStyle = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT) { dark },
                        navigationBarStyle = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT) { dark },
                    )
                },
            )
        }
    }
}
