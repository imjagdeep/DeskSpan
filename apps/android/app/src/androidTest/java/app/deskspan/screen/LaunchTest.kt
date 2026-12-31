package app.deskspan.screen

import android.content.Intent
import android.net.Uri
import androidx.lifecycle.Lifecycle
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Test
import org.junit.runner.RunWith
import org.webrtc.PeerConnectionFactory

/** On a device or emulator: what a unit test can't see. */
@RunWith(AndroidJUnit4::class)
class LaunchTest {
    @Test fun opens() {
        ActivityScenario.launch(MainActivity::class.java).use { assertEquals(Lifecycle.State.RESUMED, it.state) }
    }

    /** Nothing listens on port 1: the app must say so and stay open. */
    @Test fun followsALinkToNowhere() {
        val link = Intent(Intent.ACTION_VIEW, Uri.parse("deskspan://127.0.0.1:1/#t=00"), ApplicationProvider.getApplicationContext(), MainActivity::class.java)
        ActivityScenario.launch<MainActivity>(link).use {
            Thread.sleep(2000)
            assertEquals(Lifecycle.State.RESUMED, it.state)
        }
    }

    @Test fun webrtcLoads() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        PeerConnectionFactory.initialize(PeerConnectionFactory.InitializationOptions.builder(context).createInitializationOptions())
        val factory = PeerConnectionFactory.builder().createPeerConnectionFactory()
        assertNotNull(factory)
        factory.dispose()
    }
}
