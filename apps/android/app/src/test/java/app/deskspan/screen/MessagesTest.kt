package app.deskspan.screen

import app.deskspan.screen.ui.notice
import android.view.KeyEvent
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The same examples the computer, the browser page and the iPhone app are tested on. */
class MessagesTest {
    private val examples = JSONObject(checkNotNull(javaClass.getResource("/messages.json")).readText())

    @Test fun understandsEveryMessageFromTheComputer() {
        val all = examples.getJSONObject("toScreen")
        for (name in all.keys()) assertNotNull(name, Inbound.parse(all.getJSONObject(name).toString()))
        assertEquals(Inbound.Welcome("a", null, "pc", true), Inbound.parse("""{"t":"welcome","id":"a","host":"pc","control":true}"""))
        assertNull(Inbound.parse("""{"t":"format-disk"}"""))
        assertNull(Inbound.parse("not json"))
    }

    @Test fun sendsWhatTheComputerIsTestedOn() {
        val pad = ScreenInfo(1180, 820, 2.0)
        val sent = mapOf(
            "hello-code" to Outbound.hello("Kitchen iPad", pad, Auth.Code("042137")),
            "hello-device" to Outbound.hello("Kitchen iPad", pad, Auth.Device("a1b2c3d4", "0f1e2d3c")),
            "answer" to Outbound.answer("v=0\r\n"),
            "ice" to Outbound.ice("candidate:1 1 udp 1 192.168.1.20 50000 typ host", "0", 0),
            "screen" to Outbound.screen(ScreenInfo(820, 1180, 2.0)),
            "screen-start" to Outbound.screenStart(),
            "screen-stop" to Outbound.screenStop(),
            "stats" to Outbound.stats(Telemetry(59.9, 2.4, 11.8, 9200.0, 3, 0, 2360, 1640, "H264", "VideoToolbox")),
            "stats-partial" to Outbound.stats(Telemetry(fps = 30.0)),
        )
        val all = examples.getJSONObject("toComputer")
        for ((name, m) in sent) assertEquals(name, plain(all.getJSONObject(name)), plain(JSONObject(m.toString())))
    }

    @Test fun computersFindAndInvite() {
        val asks = examples.getJSONObject("nearby")
        val answers = examples.getJSONObject("nearbyAnswer")
        assertEquals(BeaconMessage.Who, BeaconMessage.parse(asks.getJSONObject("who").toString()))
        assertEquals(BeaconMessage.Ask("Studio Mac", 47800, "00112233445566778899aabbccddeeff"), BeaconMessage.parse(asks.getJSONObject("invite").toString()))
        assertNull(BeaconMessage.parse("""{"t":"invite","host":"x","port":99999,"token":"a"}"""))
        assertNull(BeaconMessage.parse("hello"))
        assertEquals(plain(answers.getJSONObject("coming")), plain(BeaconMessage.coming()))
        assertEquals(plain(answers.getJSONObject("no")), plain(BeaconMessage.no()))
        assertEquals(answers.getJSONObject("screen").keys().asSequence().toSet(), BeaconMessage.screen("a").keys().asSequence().toSet())
        assertEquals("ask", Outbound.hello("a", ScreenInfo(1, 1, 1.0), Auth.Ask).getJSONObject("auth").getString("kind"))
        assertEquals("192.168.1.5", BeaconMessage.nearby(java.net.InetAddress.getByName("192.168.1.5")))
        assertNull(BeaconMessage.nearby(java.net.InetAddress.getByName("8.8.8.8")))
        assertEquals("Studio Mac", shownName("Studio Mac (2)"))
    }

    /** Comparable: maps, and every number as a double. */
    private fun plain(v: Any?): Any? = when (v) {
        is JSONObject -> v.keys().asSequence().associateWith { plain(v.get(it)) }
        is Number -> v.toDouble()
        else -> v
    }

    @Test fun addresses() {
        assertEquals(Address.Link(Address("192.168.1.5", 47801), "00ff"), Address.parse(" http://192.168.1.5:47801/#t=00ff "))
        assertEquals(Address.Link(Address("192.168.1.5", 47801), null), Address.parse("deskspan://192.168.1.5:47801/"))
        assertEquals(Address("mac.local", 47800), Address.parse("mac.local")?.address)
        for (bad in listOf("", "two words", "https://example.com", "1.2.3.4:99999")) assertNull(bad, Address.parse(bad))
    }

    @Test fun spotsOnALetterboxedPicture() {
        val middle = Spot.of(500f, 500f, 1000, 1000, 1920, 1080)
        assertEquals(0.5, middle.x, 1e-9)
        assertTrue(middle.inside)
        assertFalse(Spot.of(500f, 10f, 1000, 1000, 1920, 1080).inside)
        assertFalse(Spot.of(0f, 0f, 1000, 1000, 0, 0).inside)
    }

    @Test fun keyNames() {
        val codes = listOf(KeyEvent.KEYCODE_A, KeyEvent.KEYCODE_Z, KeyEvent.KEYCODE_0, KeyEvent.KEYCODE_F12, KeyEvent.KEYCODE_FORWARD_DEL)
        assertEquals(listOf("KeyA", "KeyZ", "Digit0", "F12", "Delete"), codes.map(KeyCodes::name))
        assertNull(KeyCodes.name(KeyEvent.KEYCODE_VOLUME_UP))
    }

    @Test fun knowsWhoAsksAndWhyNot() {
        assertEquals(Inbound.Wait("Studio Mac"), Inbound.parse("""{"t":"wait","host":"Studio Mac"}"""))
        // A computer with an older DeskSpan doesn't say who it is.
        assertEquals(Inbound.Wait(null), Inbound.parse("""{"t":"wait"}"""))
        assertEquals(Inbound.Denied(false), Inbound.parse("""{"t":"denied"}"""))
        assertEquals(Inbound.Denied(true), Inbound.parse("""{"t":"denied","late":true}"""))
    }

    @Test fun everyCardHasAWayOut() {
        val ends = listOf(End.Denied, End.Late, End.Unreachable, End.BadAddress, End.NoPicture(null), End.Bye("Stopped there."))
        val all = listOf(Phase.Connecting, Phase.Code(null), Phase.Waiting, Phase.Starting(null), Phase.Lost) + ends.map { Phase.Ended(it) }
        for (p in all) {
            val n = requireNotNull(notice(p, "Studio Mac")) { "$p" }
            assertTrue("$p", n.title.isNotEmpty() && n.close.isNotEmpty())
        }
        assertEquals("Waiting for Studio Mac…", notice(Phase.Waiting, "Studio Mac")?.title)
        assertEquals("Try Again", notice(Phase.Ended(End.Denied), "Studio Mac")?.go)
    }

    @Test fun callsItSlowOnlyWhenItCanBeNoticed() {
        assertFalse(lagging(Telemetry(rttMs = 5.0, delayMs = 49.0)))
        assertTrue(lagging(Telemetry(rttMs = 120.0, delayMs = 60.0)))
        assertFalse(lagging(Telemetry()))
    }
}
