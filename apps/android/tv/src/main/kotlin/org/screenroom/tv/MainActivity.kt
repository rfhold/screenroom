package org.screenroom.tv

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.activity.compose.setContent
import androidx.activity.compose.BackHandler
import org.screenroom.ui.launchOptions
import org.screenroom.ui.HomeScreen
import org.screenroom.ui.ScreenroomTheme
import org.screenroom.ui.initializeAppTelemetry

class MainActivity : ComponentActivity() {
    private var navigateBack: () -> Boolean = { false }
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val options = launchOptions(BuildConfig.DEBUG, intent::getStringExtra)
        setContent {
            ScreenroomTheme {
                BackHandler { if (!navigateBack()) finish() }
                HomeScreen(television = true, endpoint = options.endpoint,
                    settingsNamespace = options.namespace, debug = BuildConfig.DEBUG, registerBack = { navigateBack = it },
                    onServerReady = { if (!BuildConfig.DEBUG) initializeAppTelemetry("android-tv", BuildConfig.TELEMETRY_ENVIRONMENT) })
            }
        }
    }
}
