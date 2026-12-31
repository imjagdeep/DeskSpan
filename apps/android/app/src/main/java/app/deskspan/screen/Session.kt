// One connection to a computer: pairing and signalling over a WebSocket, then
// the picture, sound and input over WebRTC (decoded by MediaCodec).

package app.deskspan.screen

import android.content.Context
import android.media.AudioAttributes
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONObject
import org.webrtc.DataChannel
import org.webrtc.DefaultVideoDecoderFactory
import org.webrtc.EglBase
import org.webrtc.IceCandidate
import org.webrtc.MediaConstraints
import org.webrtc.MediaStream
import org.webrtc.PeerConnection
import org.webrtc.PeerConnectionFactory
import org.webrtc.RTCStatsReport
import org.webrtc.RtpReceiver
import org.webrtc.SdpObserver
import org.webrtc.SessionDescription
import org.webrtc.VideoTrack
import org.webrtc.audio.JavaAudioDeviceModule
import java.nio.ByteBuffer
import java.util.concurrent.TimeUnit
import kotlin.math.roundToLong

sealed interface Phase {
    data object Idle : Phase
    data class Connecting(val text: String) : Phase
    data class Code(val message: String?) : Phase

    /** Allow is showing on the computer. */
    data object Waiting : Phase

    /** Connected; the picture is off or on its way. */
    data class Connected(val text: String) : Phase
    data object Live : Phase
    data class Ended(val why: String) : Phase
}

/** Everything here runs on the main thread; WebRTC's and OkHttp's callbacks hop over with [ui]. */
class Session(private val context: Context, private val scope: CoroutineScope, private val name: String) {
    var phase by mutableStateOf<Phase>(Phase.Idle)
        private set
    var video by mutableStateOf<VideoTrack?>(null)
        private set
    var stats by mutableStateOf(Telemetry())
        private set
    var control by mutableStateOf(false)
        private set
    var address by mutableStateOf<Address?>(null)
        private set
    private val store = Store(context)
    var paired by mutableStateOf(store.load())
        private set

    val egl: EglBase by lazy { EglBase.create() }
    var screen = ScreenInfo(1024, 768, 2.0)
        set(new) {
            if (new == field) return
            field = new
            if (welcomed) send(Outbound.screen(new))
        }

    private val http = OkHttpClient.Builder().connectTimeout(5, TimeUnit.SECONDS).pingInterval(10, TimeUnit.SECONDS).build()
    private var socket: WebSocket? = null
    private var peer: PeerConnection? = null
    private var input: DataChannel? = null
    private var auth: Auth? = null
    private var host = ""
    private var service: String? = null
    private var welcomed = false

    /** It let us in once: after a drop, try again by itself. */
    private var keepTrying = false
    private var retry = 1000L
    private var ticking: Job? = null

    private val factory: PeerConnectionFactory by lazy {
        PeerConnectionFactory.initialize(PeerConnectionFactory.InitializationOptions.builder(context).createInitializationOptions())
        val sound = JavaAudioDeviceModule.builder(context)
            .setAudioAttributes(
                AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MOVIE).build(),
            )
            .setUseHardwareAcousticEchoCanceler(false)
            .setUseHardwareNoiseSuppressor(false)
            .createAudioDeviceModule()
        PeerConnectionFactory.builder()
            // Ignore no networks: the USB cable's end is this device's loopback.
            .setOptions(PeerConnectionFactory.Options().apply { networkIgnoreMask = 0 })
            .setAudioDeviceModule(sound)
            .setVideoDecoderFactory(DefaultVideoDecoderFactory(egl.eglBaseContext))
            .createPeerConnectionFactory()
    }

    private fun ui(what: () -> Unit) {
        scope.launch { what() }
    }

    // connecting

    fun connect(to: Address, token: String? = null, known: Paired? = null, service: String? = null) {
        close()
        address = to
        val saved = known ?: paired.firstOrNull { it.address == to }
        auth = token?.let(Auth::Token) ?: saved?.let { Auth.Device(it.id, it.key) } ?: Auth.Ask // new here: no code
        host = saved?.host ?: service ?: to.text
        this.service = service ?: saved?.service
        open()
    }

    /** The six digits typed by the user. */
    fun submit(code: String) {
        auth = Auth.Code(code)
        phase = Phase.Connecting("Checking the code…")
        if (socket == null) open() else hello()
    }

    fun forget(p: Paired) {
        paired = paired.filter { it.id != p.id }
        store.save(paired)
    }

    fun leave() {
        close()
        phase = Phase.Idle
    }

    private fun open() {
        val to = address ?: return
        if (auth == null) {
            phase = Phase.Code(null)
            return
        }
        phase = Phase.Connecting("Connecting to $host…")
        welcomed = false
        val request = try {
            // OkHttp wants http for the address of a WebSocket too.
            Request.Builder().url(to.socket.replaceFirst("ws:", "http:")).build()
        } catch (_: IllegalArgumentException) {
            phase = Phase.Ended("That address isn't right.")
            return
        }
        socket = http.newWebSocket(
            request,
            object : WebSocketListener() {
                override fun onMessage(webSocket: WebSocket, text: String) = ui {
                    if (socket === webSocket) Inbound.parse(text)?.let(::handle)
                }
                override fun onClosing(webSocket: WebSocket, code: Int, reason: String) = ui { if (socket === webSocket) dropped() }
                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                    Log.i(TAG, "connection: $t")
                    ui { if (socket === webSocket) dropped() }
                }
            },
        )
        hello()
    }

    private fun hello() {
        auth?.let { send(Outbound.hello(name, screen, it)) }
    }

    private fun send(m: JSONObject) {
        socket?.send(m.toString())
    }

    /** The computer went away without saying goodbye. */
    private fun dropped() {
        socket?.cancel()
        socket = null
        welcomed = false
        closePeer()
        if (!keepTrying) {
            phase = Phase.Ended("Can't reach $host. Check that DeskSpan is sharing there and that this device is on the same network.")
            return
        }
        phase = Phase.Connecting("Connection lost. Trying again…")
        val wait = retry
        val to = address
        retry = (retry * 2).coerceAtMost(15_000)
        scope.launch {
            delay(wait)
            if (socket == null && address == to && phase is Phase.Connecting) open()
        }
    }

    private fun handle(m: Inbound) {
        when (m) {
            Inbound.NeedCode -> {
                // The link was used, or the computer forgot this device: ask there.
                (auth as? Auth.Device)?.let { a -> paired.firstOrNull { it.id == a.id }?.let(::forget) }
                if (auth == Auth.Ask) {
                    auth = null
                    phase = Phase.Code(null)
                } else {
                    auth = Auth.Ask
                    hello()
                }
            }
            is Inbound.WrongCode -> phase = Phase.Code(
                if (m.left > 0) "That code didn't match. ${m.left} ${if (m.left == 1) "try" else "tries"} left." else "The computer made a new code. Type the new one.",
            )
            Inbound.Wait -> phase = Phase.Waiting
            Inbound.Denied -> finish("The computer said no.")
            is Inbound.Welcome -> welcome(m)
            is Inbound.Offer -> answer(m.sdp)
            is Inbound.Control -> control = m.on
            is Inbound.Notice -> if (phase != Phase.Live) phase = Phase.Connected(m.text)
            is Inbound.Bye -> finish(m.reason)
        }
    }

    private fun welcome(m: Inbound.Welcome) {
        welcomed = true
        keepTrying = true
        retry = 1000
        host = m.host
        control = m.control
        val at = address ?: return
        val old = paired.firstOrNull { it.id == m.id }
        val now = when {
            m.key != null -> Paired(m.id, m.key, m.host, at, service)
            // The cable's address is the same for every computer.
            old != null -> old.copy(host = m.host, address = if (at.isCable) old.address else at, service = service ?: old.service)
            else -> null
        }
        if (now != null) {
            auth = Auth.Device(now.id, now.key)
            paired = listOf(now) + paired.filter { it.id != now.id }
            store.save(paired)
        }
        phase = Phase.Connected("Starting the picture…")
        send(Outbound.screenStart())
    }

    private fun finish(why: String) {
        close()
        phase = Phase.Ended(why)
    }

    private fun close() {
        socket?.close(1000, null)
        socket = null
        closePeer()
        welcomed = false
        keepTrying = false
        control = false
        retry = 1000
    }

    // the picture

    private fun answer(sdp: String) {
        closePeer()
        // Same network only: no STUN or TURN servers.
        val config = PeerConnection.RTCConfiguration(emptyList()).apply {
            sdpSemantics = PeerConnection.SdpSemantics.UNIFIED_PLAN
            tcpCandidatePolicy = PeerConnection.TcpCandidatePolicy.ENABLED
            continualGatheringPolicy = PeerConnection.ContinualGatheringPolicy.GATHER_CONTINUALLY
        }
        val watcher = Watcher()
        val p = factory.createPeerConnection(config, watcher)
        if (p == null) {
            phase = Phase.Connected("This device couldn't start the picture.")
            return
        }
        watcher.of = p
        peer = p
        val step = { what: String, next: (SessionDescription?) -> Unit -> Step(what, p, next) }
        p.setRemoteDescription(
            step("offer") {
                p.createAnswer(
                    step("answer") { a ->
                        p.setLocalDescription(step("answer") { a?.let { send(Outbound.answer(it.description)) } }, a)
                    },
                    MediaConstraints(),
                )
            },
            SessionDescription(SessionDescription.Type.OFFER, sdp),
        )
    }

    /** One step of the offer/answer exchange; a failure ends the try. */
    private inner class Step(val what: String, val p: PeerConnection, val next: (SessionDescription?) -> Unit) : SdpObserver {
        override fun onCreateSuccess(d: SessionDescription) = ui { if (peer === p) next(d) }
        override fun onSetSuccess() = ui { if (peer === p) next(null) }
        override fun onCreateFailure(e: String?) = failed(e)
        override fun onSetFailure(e: String?) = failed(e)
        private fun failed(e: String?) {
            Log.e(TAG, "$what: $e")
            ui { if (peer === p) phase = Phase.Connected("This device couldn't start the picture.") }
        }
    }

    private inner class Watcher : PeerConnection.Observer {
        @Volatile var of: PeerConnection? = null
        private fun mine(what: () -> Unit) = ui { if (of != null && peer === of) what() }

        override fun onIceCandidate(c: IceCandidate) = mine { send(Outbound.ice(c.sdp, c.sdpMid, c.sdpMLineIndex)) }
        override fun onAddTrack(receiver: RtpReceiver, streams: Array<out MediaStream>) {
            val track = receiver.track() as? VideoTrack ?: return
            mine { live(track) }
        }
        override fun onDataChannel(channel: DataChannel) {
            if (channel.label() == "input") mine { input = channel }
        }
        override fun onConnectionChange(state: PeerConnection.PeerConnectionState) {
            // The computer notices too and sends a new offer.
            if (state == PeerConnection.PeerConnectionState.FAILED) mine { phase = Phase.Connected("The picture stopped. Reconnecting…") }
        }
        override fun onSignalingChange(state: PeerConnection.SignalingState) = Unit
        override fun onIceConnectionChange(state: PeerConnection.IceConnectionState) = Unit
        override fun onIceConnectionReceivingChange(receiving: Boolean) = Unit
        override fun onIceGatheringChange(state: PeerConnection.IceGatheringState) = Unit
        override fun onIceCandidatesRemoved(candidates: Array<out IceCandidate>) = Unit
        override fun onAddStream(stream: MediaStream) = Unit
        override fun onRemoveStream(stream: MediaStream) = Unit
        override fun onRenegotiationNeeded() = Unit
    }

    private fun closePeer() {
        ticking?.cancel()
        ticking = null
        video = null
        input = null
        stats = Telemetry()
        val p = peer
        peer = null
        // Not now: the view still draws the track until the next frame.
        if (p != null) scope.launch { p.dispose() }
    }

    private fun live(track: VideoTrack) {
        video = track
        phase = Phase.Live
        ticking = scope.launch {
            var before: Sample? = null
            while (isActive) {
                delay(1000)
                val p = peer ?: return@launch
                p.getStats { report ->
                    ui {
                        if (peer !== p) return@ui
                        val (figures, sample) = measure(report, before) ?: return@ui
                        before = sample
                        stats = figures
                        send(Outbound.stats(figures))
                    }
                }
            }
        }
    }

    // input

    fun input(event: JSONObject) {
        val c = input ?: return
        if (!control || c.state() != DataChannel.State.OPEN) return
        c.send(DataChannel.Buffer(ByteBuffer.wrap(event.toString().toByteArray()), false))
    }
}

private class Sample(val at: Double, val bytes: Double, val emitted: Double, val buffer: Double, val decoded: Double, val decode: Double)

private fun measure(report: RTCStatsReport, before: Sample?): Pair<Telemetry, Sample>? {
    val all = report.statsMap.values
    val v = all.firstOrNull { it.type == "inbound-rtp" && it.members["kind"] == "video" } ?: return null
    fun n(key: String) = (v.members[key] as? Number)?.toDouble()
    val pair = all.firstOrNull { it.type == "candidate-pair" && it.members["nominated"] == true && it.members["state"] == "succeeded" }
    val rtt = (pair?.members?.get("currentRoundTripTime") as? Number)?.let { it.toDouble() * 1000 }
    val now = Sample(
        v.timestampUs / 1000, n("bytesReceived") ?: 0.0, n("jitterBufferEmittedCount") ?: 0.0,
        n("jitterBufferDelay") ?: 0.0, n("framesDecoded") ?: 0.0, n("totalDecodeTime") ?: 0.0,
    )
    var kbps: Double? = null
    var delay: Double? = null
    if (before != null && now.at > before.at) {
        kbps = ((now.bytes - before.bytes) * 8 / (now.at - before.at)).roundToLong().toDouble()
        var d = (rtt ?: 0.0) / 2
        if (now.emitted > before.emitted) d += (now.buffer - before.buffer) / (now.emitted - before.emitted) * 1000
        if (now.decoded > before.decoded) d += (now.decode - before.decode) / (now.decoded - before.decoded) * 1000
        delay = d.roundToLong().toDouble()
    }
    val mime = (v.members["codecId"] as? String)?.let { report.statsMap[it]?.members?.get("mimeType") as? String }
    return Telemetry(
        fps = n("framesPerSecond"), rttMs = rtt, delayMs = delay, kbps = kbps,
        dropped = n("framesDropped")?.toLong(), lost = n("packetsLost")?.toLong()?.coerceAtLeast(0),
        width = n("frameWidth")?.toInt(), height = n("frameHeight")?.toInt(),
        codec = mime?.removePrefix("video/"), decoder = v.members["decoderImplementation"] as? String,
    ) to now
}
