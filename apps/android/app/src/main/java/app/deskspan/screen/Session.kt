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
import org.webrtc.AudioTrack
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
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.roundToLong

sealed interface Phase {
    data object Idle : Phase
    data object Connecting : Phase
    data class Code(val message: String?) : Phase

    /** Allow is showing on the computer. */
    data object Waiting : Phase

    /** Let in; the picture is on its way. The note says what holds it up. */
    data class Starting(val note: String?) : Phase
    data object Live : Phase

    /** It was live; getting it back by itself. */
    data object Lost : Phase
    data class Ended(val why: End) : Phase
}

sealed interface End {
    data object Denied : End
    data object Late : End
    data object Unreachable : End
    data object BadAddress : End
    data class NoPicture(val note: String?) : End
    data class Bye(val reason: String) : End
}

/** How long each step may take, in milliseconds, so none can stay for ever. */
private object Limit {
    const val CONNECT = 10_000L

    /** The computer itself gives up after 120 s. */
    const val ALLOW = 130_000L
    const val OFFER = 20_000L

    /** An extra display and, the first time, the video encoder. */
    const val PICTURE = 30_000L

    /** A new offer after the picture failed. */
    const val AGAIN = 8_000L
}

private const val SOON = 300L
private const val CANT = "This device couldn't start the picture."

/** Behind enough to notice. */
fun lagging(t: Telemetry) = (t.rttMs ?: 0.0) > 80 || (t.delayMs ?: 0.0) > 150

/** Everything here runs on the main thread; WebRTC's and OkHttp's callbacks hop over with [ui]. */
class Session(private val context: Context, private val scope: CoroutineScope, private val name: String) {
    var phase by mutableStateOf<Phase>(Phase.Idle)
        private set
    var video by mutableStateOf<VideoTrack?>(null)
        private set
    var stats by mutableStateOf(Telemetry())
        private set

    /** Behind enough to notice, for a few seconds. */
    var slow by mutableStateOf(false)
        private set
    var control by mutableStateOf(false)
        private set

    /** Touches go to the computer (if it allows control). */
    var touch by mutableStateOf(true)
    var hasSound by mutableStateOf(false)
        private set
    var sound by mutableStateOf(true)
        private set
    var host by mutableStateOf("")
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
    private var audio: AudioTrack? = null

    /** Finds the computer again when its address changed. */
    var locate: (suspend (service: String) -> Address?)? = null
    private var service: String? = null
    private var welcomed = false

    /** It let us in once: after a drop, try again by itself. */
    private var keepTrying = false
    private var pause = SOON
    private var tries = 0

    /** The picture was on: show "lost" until it is again. */
    private var wasLive = false
    private var pictureless = 0
    private var note: String? = null
    private var slowFor = 0
    private var pairedId: String? = null
    private var clock: Job? = null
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

    // one phase at a time, one clock

    /** The only place the phase changes. */
    private fun set(p: Phase, limit: Long? = null, then: () -> Unit = {}) {
        clock?.cancel()
        phase = p
        clock = limit?.let {
            scope.launch {
                delay(it)
                // Its own clock is done; what follows may start the next one.
                clock = null
                then()
            }
        }
    }

    /** On the way back after a drop the page stays the same. */
    private fun progress(p: Phase, limit: Long, then: () -> Unit) = set(if (wasLive) Phase.Lost else p, limit, then)

    // connecting

    fun connect(to: Address, token: String? = null, known: Paired? = null, service: String? = null) {
        close()
        address = to
        val saved = known ?: paired.firstOrNull { it.address == to }
        auth = token?.let(Auth::Token) ?: saved?.let { Auth.Device(it.id, it.key) } ?: Auth.Ask // new here: no code
        host = saved?.host ?: service ?: "your computer"
        this.service = service ?: saved?.service
        pairedId = saved?.id
        open()
    }

    /** The six digits typed by the user. */
    fun submit(code: String) {
        auth = Auth.Code(code)
        if (socket == null) {
            open()
        } else {
            progress(Phase.Connecting, Limit.CONNECT, ::dropped)
            hello()
        }
    }

    /** Try Again and Reconnect. */
    fun again() {
        val to = address ?: return
        if (phase == Phase.Lost) {
            hangUp()
            open()
        } else {
            connect(to, known = paired.firstOrNull { it.id == pairedId }, service = service)
        }
    }

    /** Back on screen: don't sit out the pause. */
    fun wake() {
        if (phase == Phase.Lost && socket == null) open()
    }

    fun switchSound() {
        sound = !sound
        audio?.setEnabled(sound)
    }

    fun forget(p: Paired) {
        paired = paired.filter { it.id != p.id }
        store.save(paired)
    }

    fun leave() {
        close()
        set(Phase.Idle)
    }

    private fun open() {
        val to = address ?: return
        if (auth == null) {
            set(Phase.Code(null))
            return
        }
        note = null
        progress(Phase.Connecting, Limit.CONNECT, ::dropped)
        welcomed = false
        val request = try {
            // OkHttp wants http for the address of a WebSocket too.
            Request.Builder().url(to.socket.replaceFirst("ws:", "http:")).build()
        } catch (_: IllegalArgumentException) {
            set(Phase.Ended(End.BadAddress))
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

    /** The computer went away without saying goodbye, or doesn't answer. */
    private fun dropped() {
        // It hangs up on a slow typist; the code still works.
        if (phase is Phase.Code) {
            socket = null
            return
        }
        hangUp()
        if (!keepTrying) {
            finish(End.Unreachable)
            return
        }
        val wait = pause
        pause = (pause * 2).coerceAtMost(15_000)
        tries++
        progress(Phase.Connecting, wait, ::reopen)
    }

    private fun reopen() {
        // It may have a new address by now: ask the network by its name.
        val name = service
        val find = locate
        val before = address
        if (tries <= 2 || name == null || find == null || before?.isCable != false) {
            open()
            return
        }
        progress(Phase.Connecting, Limit.CONNECT, ::open)
        scope.launch {
            val found = find(name)
            if (socket != null || address != before || !keepTrying) return@launch
            if (found != null) address = found
            open()
        }
    }

    private fun handle(m: Inbound) {
        when (m) {
            Inbound.NeedCode -> {
                // The link was used, or the computer forgot this device: ask there.
                (auth as? Auth.Device)?.let { a -> paired.firstOrNull { it.id == a.id }?.let(::forget) }
                if (auth == Auth.Ask) {
                    auth = null
                    set(Phase.Code(null))
                } else {
                    auth = Auth.Ask
                    progress(Phase.Connecting, Limit.CONNECT, ::dropped)
                    hello()
                }
            }
            is Inbound.WrongCode -> set(
                Phase.Code(if (m.left > 0) "That code didn't match. Try again." else "That code didn't match. The computer now shows a new one."),
            )
            is Inbound.Wait -> {
                m.host?.let { host = it }
                wasLive = false
                set(Phase.Waiting, Limit.ALLOW) { finish(End.Late) }
            }
            is Inbound.Denied -> finish(if (m.late) End.Late else End.Denied)
            is Inbound.Welcome -> welcome(m)
            is Inbound.Offer -> answer(m.sdp)
            is Inbound.Control -> control = m.on
            is Inbound.Notice -> {
                note = m.text
                // Same clock: only the words change.
                if (phase is Phase.Starting) phase = Phase.Starting(m.text)
            }
            is Inbound.Bye -> finish(End.Bye(m.reason))
        }
    }

    private fun welcome(m: Inbound.Welcome) {
        welcomed = true
        keepTrying = true
        pairedId = m.id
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
        progress(Phase.Starting(null), Limit.OFFER, ::pictureLate)
        send(Outbound.screenStart())
    }

    private fun pictureLate() {
        pictureless++
        if (pictureless < 2) dropped() else finish(End.NoPicture(note))
    }

    private fun finish(why: End) {
        close()
        set(Phase.Ended(why))
    }

    private fun hangUp() {
        val s = socket
        socket = null
        // A computer that is gone never answers a polite goodbye.
        if (s?.close(1000, null) == false || wasLive) s?.cancel()
        welcomed = false
        closePeer()
    }

    private fun close() {
        wasLive = false
        hangUp()
        keepTrying = false
        control = false
        pause = SOON
        tries = 0
        pictureless = 0
        note = null
    }

    // the picture

    private fun answer(sdp: String) {
        closePeer()
        progress(Phase.Starting(note), Limit.PICTURE, ::pictureLate)
        // Same network only: no STUN or TURN servers.
        val config = PeerConnection.RTCConfiguration(emptyList()).apply {
            sdpSemantics = PeerConnection.SdpSemantics.UNIFIED_PLAN
            tcpCandidatePolicy = PeerConnection.TcpCandidatePolicy.ENABLED
            continualGatheringPolicy = PeerConnection.ContinualGatheringPolicy.GATHER_CONTINUALLY
        }
        val watcher = Watcher()
        val p = factory.createPeerConnection(config, watcher)
        if (p == null) {
            finish(End.NoPicture(CANT))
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
            ui { if (peer === p) finish(End.NoPicture(CANT)) }
        }
    }

    private inner class Watcher : PeerConnection.Observer {
        @Volatile var of: PeerConnection? = null
        private fun mine(what: () -> Unit) = ui { if (of != null && peer === of) what() }

        override fun onIceCandidate(c: IceCandidate) = mine { send(Outbound.ice(c.sdp, c.sdpMid, c.sdpMLineIndex)) }
        override fun onAddTrack(receiver: RtpReceiver, streams: Array<out MediaStream>) {
            when (val track = receiver.track()) {
                is VideoTrack -> mine { arrived(track) }
                is AudioTrack -> mine {
                    track.setEnabled(sound)
                    audio = track
                    hasSound = true
                }
            }
        }
        override fun onDataChannel(channel: DataChannel) {
            if (channel.label() == "input") mine { input = channel }
        }
        override fun onConnectionChange(state: PeerConnection.PeerConnectionState) {
            if (state == PeerConnection.PeerConnectionState.FAILED) mine(::pictureFailed)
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
        // The page keeps the last picture on screen.
        video = null
        audio = null
        hasSound = false
        input = null
        stats = Telemetry()
        slow = false
        slowFor = 0
        val p = peer
        peer = null
        // Not now: the view still draws the track until the next frame.
        if (p != null) scope.launch { p.dispose() }
    }

    private fun live() {
        wasLive = true
        pictureless = 0
        pause = SOON
        tries = 0
        set(Phase.Live)
    }

    /** The computer notices too and sends a new offer; if not, start over. */
    private fun pictureFailed() {
        closePeer()
        progress(Phase.Starting(null), Limit.AGAIN, ::dropped)
    }

    private fun arrived(track: VideoTrack) {
        video = track
        // "Live" is when a picture is really there, not when one was promised.
        val seen = AtomicBoolean()
        track.addSink { if (seen.compareAndSet(false, true)) ui { if (video === track) live() } }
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
                        // Three seconds in a row, so one hiccup doesn't raise it.
                        slowFor = if (lagging(figures)) slowFor + 1 else 0
                        slow = slowFor >= 3
                        send(Outbound.stats(figures))
                    }
                }
            }
        }
    }

    // input

    fun input(event: JSONObject) {
        val c = input ?: return
        if (!control || !touch || c.state() != DataChannel.State.OPEN) return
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
