// The messages of packages/protocol (ts/index.ts, src/lib.rs). Tested against
// fixtures/messages.json.

package app.deskspan.screen

import org.json.JSONException
import org.json.JSONObject
import java.net.URI
import java.net.URISyntaxException

data class ScreenInfo(val w: Int, val h: Int, val dpr: Double)

sealed interface Auth {
    data class Token(val token: String) : Auth
    data class Code(val code: String) : Auth
    data class Device(val id: String, val key: String) : Auth

    /** No code: the computer asks the person there. */
    data object Ask : Auth
}

data class Telemetry(
    val fps: Double? = null,
    val rttMs: Double? = null,
    val delayMs: Double? = null,
    val kbps: Double? = null,
    val dropped: Long? = null,
    val lost: Long? = null,
    val width: Int? = null,
    val height: Int? = null,
    val codec: String? = null,
    val decoder: String? = null,
)

/** To the computer. */
object Outbound {
    private fun message(t: String) = JSONObject().put("t", t)
    private fun JSONObject.screen(s: ScreenInfo) = put("w", s.w).put("h", s.h).put("dpr", s.dpr)

    fun hello(name: String, screen: ScreenInfo, auth: Auth): JSONObject = message("hello")
        .put("name", name)
        .put("screen", JSONObject().screen(screen))
        .put("viewer", false)
        .put(
            "auth",
            when (auth) {
                is Auth.Token -> JSONObject().put("kind", "token").put("token", auth.token)
                is Auth.Code -> JSONObject().put("kind", "code").put("code", auth.code)
                is Auth.Device -> JSONObject().put("kind", "device").put("id", auth.id).put("key", auth.key)
                Auth.Ask -> JSONObject().put("kind", "ask")
            },
        )

    fun answer(sdp: String): JSONObject = message("answer").put("sdp", sdp)

    fun ice(candidate: String, mid: String?, line: Int): JSONObject =
        message("ice").put("c", JSONObject().put("candidate", candidate).put("sdpMid", mid ?: "").put("sdpMLineIndex", line))

    fun screen(s: ScreenInfo): JSONObject = message("screen").screen(s)
    fun screenStart(): JSONObject = message("screen-start")
    fun screenStop(): JSONObject = message("screen-stop")

    /** putOpt leaves out what isn't known. */
    fun stats(s: Telemetry): JSONObject = message("stats")
        .putOpt("fps", s.fps).putOpt("rtt_ms", s.rttMs).putOpt("delay_ms", s.delayMs).putOpt("kbps", s.kbps)
        .putOpt("dropped", s.dropped).putOpt("lost", s.lost).putOpt("width", s.width).putOpt("height", s.height)
        .putOpt("codec", s.codec).putOpt("decoder", s.decoder)
}

/** From the computer. */
sealed interface Inbound {
    data object NeedCode : Inbound
    data class WrongCode(val left: Int) : Inbound

    /** Allow is showing there ([host]: what that computer calls itself). */
    data class Wait(val host: String?) : Inbound

    /** [late]: nobody answered. */
    data class Denied(val late: Boolean) : Inbound
    data class Welcome(val id: String, val key: String?, val host: String, val control: Boolean) : Inbound
    data class Offer(val sdp: String) : Inbound
    data class Control(val on: Boolean) : Inbound
    data class Notice(val text: String) : Inbound
    data class Bye(val reason: String) : Inbound

    companion object {
        /** Null for anything we don't know: a newer computer may say more. */
        fun parse(text: String): Inbound? = try {
            val o = JSONObject(text)
            when (o.optString("t")) {
                "need-code" -> NeedCode
                "wrong-code" -> WrongCode(o.getInt("left"))
                "wait" -> Wait(if (o.isNull("host")) null else o.getString("host"))
                "denied" -> Denied(o.optBoolean("late"))
                "welcome" -> Welcome(
                    o.getString("id"),
                    if (o.isNull("key")) null else o.getString("key"),
                    o.getString("host"),
                    o.getBoolean("control"),
                )
                "offer" -> Offer(o.getString("sdp"))
                "control" -> Control(o.getBoolean("on"))
                "notice" -> Notice(o.getString("text"))
                "bye" -> Bye(o.getString("reason"))
                else -> null
            }
        } catch (_: JSONException) {
            null
        }
    }
}

/** "http://192.168.1.5:47800/#t=…", "192.168.1.5" or "mac.local:47800". */
data class Address(val host: String, val port: Int) {
    val text get() = "$host:$port"
    val socket get() = "ws://${if (':' in host) "[$host]" else host}:$port/ws"

    /** adb makes the computer's port ours, on this device itself. */
    val isCable get() = host == "127.0.0.1"

    data class Link(val address: Address, val token: String?)

    companion object {
        const val DEFAULT_PORT = 47800

        fun parse(raw: String): Link? {
            val text = raw.trim()
            if (text.isEmpty()) return null
            val uri = try {
                URI(if ("://" in text) text else "http://$text")
            } catch (_: URISyntaxException) {
                return null
            }
            val host = uri.host?.trim('[', ']')
            if (uri.scheme !in setOf("http", "deskspan") || host.isNullOrEmpty()) return null
            val port = if (uri.port == -1) DEFAULT_PORT else uri.port
            if (port !in 1..65535) return null
            return Link(Address(host, port), uri.fragment?.takeIf { it.startsWith("t=") }?.drop(2))
        }
    }
}

/** A point on the view → 0..1 of the picture inside it, and whether it was on the picture. */
data class Spot(val x: Double, val y: Double, val inside: Boolean) {
    companion object {
        fun of(px: Float, py: Float, viewW: Int, viewH: Int, picW: Int, picH: Int): Spot {
            if (viewW <= 0 || viewH <= 0 || picW <= 0 || picH <= 0) return Spot(0.0, 0.0, false)
            val scale = minOf(viewW.toDouble() / picW, viewH.toDouble() / picH)
            val x = (px - viewW / 2.0) / (picW * scale) + 0.5
            val y = (py - viewH / 2.0) / (picH * scale) + 0.5
            return Spot(x.coerceIn(0.0, 1.0), y.coerceIn(0.0, 1.0), x in 0.0..1.0 && y in 0.0..1.0)
        }
    }
}
