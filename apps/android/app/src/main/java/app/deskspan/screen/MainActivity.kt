package app.deskspan.screen

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.lifecycleScope
import app.deskspan.screen.ui.DarkColors
import app.deskspan.screen.ui.HomePage
import app.deskspan.screen.ui.InviteQuestion
import app.deskspan.screen.ui.LightColors
import app.deskspan.screen.ui.LocalDesk
import app.deskspan.screen.ui.ScreenPage
import app.deskspan.screen.ui.StatusPage

class MainActivity : ComponentActivity() {
    private lateinit var session: Session
    private lateinit var finder: Finder
    private lateinit var beacon: Beacon

    private val askForNetwork = registerForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
        if (allowed) look()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val name = Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL
        session = Session(applicationContext, lifecycleScope, name)
        finder = Finder(applicationContext, lifecycleScope)
        beacon = Beacon(applicationContext, lifecycleScope, name)
        session.locate = { service -> finder.computers.firstOrNull { it.serviceName == service }?.let { finder.resolve(it) } }
        measure()
        if (savedInstanceState == null) follow(intent)
        setContent {
            CompositionLocalProvider(LocalDesk provides if (isSystemInDarkTheme()) DarkColors else LightColors) {
                val track = session.video
                // Under the card from the first moment, so the first picture isn't missed.
                val screen = session.phase != Phase.Idle && (track != null || session.phase == Phase.Lost)
                LaunchedEffect(screen) { fullScreen(screen) }
                BackHandler(session.phase != Phase.Idle) { session.leave() }
                Box(Modifier.fillMaxSize().background(LocalDesk.current.bg)) {
                    if (session.phase == Phase.Idle) {
                        HomePage(session, finder, name)
                    } else {
                        if (screen) ScreenPage(session, track)
                        if (session.phase != Phase.Live) StatusPage(session)
                    }
                    beacon.invite?.let { i ->
                        val known = session.paired.any { it.address == i.address }
                        // Paired before and at the same address: no question.
                        if (known && session.phase == Phase.Idle) {
                            LaunchedEffect(i) { answer(true) }
                        } else {
                            InviteQuestion(i.host, ::answer)
                        }
                    }
                }
            }
        }
    }

    override fun onStart() {
        super.onStart()
        session.wake()
        // Android 17 asks before an app may reach the home network.
        if (Build.VERSION.SDK_INT >= 37 && checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) != PackageManager.PERMISSION_GRANTED) {
            askForNetwork.launch(Manifest.permission.ACCESS_LOCAL_NETWORK)
        } else {
            look()
        }
    }

    private fun look() {
        finder.start()
        beacon.start()
    }

    private fun answer(yes: Boolean) {
        val i = beacon.answer(yes) ?: return
        val known = session.paired.firstOrNull { it.address == i.address }
        session.connect(i.address, token = if (known == null) i.token else null, known = known, service = i.host)
    }

    override fun onStop() {
        finder.stop()
        beacon.stop()
        super.onStop()
    }

    override fun onDestroy() {
        session.leave()
        super.onDestroy()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        follow(intent)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        measure()
    }

    /** deskspan://192.168.1.5:47800/#t=… */
    private fun follow(intent: Intent) {
        val link = intent.dataString?.let(Address::parse) ?: return
        session.connect(link.address, link.token)
    }

    /** The whole screen: that's what an extra display fills. */
    @Suppress("DEPRECATION") // getRealMetrics: before Android 11.
    private fun measure() {
        val density = resources.displayMetrics.density
        val (w, h) = if (Build.VERSION.SDK_INT >= 30) {
            windowManager.currentWindowMetrics.bounds.let { it.width() to it.height() }
        } else {
            android.util.DisplayMetrics().also { windowManager.defaultDisplay.getRealMetrics(it) }.let { it.widthPixels to it.heightPixels }
        }
        session.screen = ScreenInfo((w / density).toInt(), (h / density).toInt(), density.toDouble())
    }

    private fun fullScreen(on: Boolean) {
        val bars = WindowCompat.getInsetsController(window, window.decorView)
        if (on) {
            bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            bars.hide(WindowInsetsCompat.Type.systemBars())
            window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        } else {
            bars.show(WindowInsetsCompat.Type.systemBars())
            window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
    }
}
