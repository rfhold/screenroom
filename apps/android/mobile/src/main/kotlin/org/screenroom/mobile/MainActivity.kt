package org.screenroom.mobile

import android.os.Bundle
import android.graphics.Color
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.compose.BackHandler
import androidx.activity.enableEdgeToEdge
import org.screenroom.ui.launchOptions
import org.screenroom.ui.HomeScreen
import org.screenroom.ui.ScreenroomTheme
import org.screenroom.ui.initializeAppTelemetry

class MainActivity : ComponentActivity() {
    private var navigateBack: () -> Boolean = { false }
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
        )
        val options = launchOptions(BuildConfig.DEBUG, intent::getStringExtra)
        setContent {
            ScreenroomTheme {
                BackHandler { if (!navigateBack()) finish() }
                HomeScreen(endpoint = options.endpoint, settingsNamespace = options.namespace,
                    debug = BuildConfig.DEBUG, registerBack = { navigateBack = it },
                    onServerReady = { if (!BuildConfig.DEBUG) initializeAppTelemetry("android", BuildConfig.TELEMETRY_ENVIRONMENT) })
            }
        }
    }
}
