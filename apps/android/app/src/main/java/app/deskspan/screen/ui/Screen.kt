// The computer's screen with its floating controls, and the calm dark card for
// everything around it: waiting, the code, lost, and why it ended.

package app.deskspan.screen.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import app.deskspan.screen.End
import app.deskspan.screen.Phase
import app.deskspan.screen.ScreenView
import app.deskspan.screen.Session
import kotlinx.coroutines.delay
import org.webrtc.VideoTrack

/** The colours around the picture, dark in both themes. */
private object Calm {
    val backdrop = Color(0xFF0F1115)
    val card = Color(0xFF181B22)
    val line = Color.White.copy(alpha = 0.08f)

    /** Android can't blur what is behind a view, so a little denser than on the other screens. */
    val glass = Color(0xD90F1115)
    val text = Color(0xFFF3F4F6)
    val slate = Color(0xFF94A3B8)
    val good = Color(0xFF22C55E)
    val warn = Color(0xFFF59E0B)
    val stop = Color(0xFFFF7A80)
}

/** What the card says and offers. */
data class Notice(val title: String, val text: String, val close: String, val go: String? = null, val busy: Boolean = false)

fun notice(phase: Phase, host: String): Notice? = when (phase) {
    Phase.Idle, Phase.Live -> null
    Phase.Connecting -> Notice("Connecting…", "", "Cancel", busy = true)
    is Phase.Code -> Notice("Enter the code", phase.message ?: "In DeskSpan on your computer, choose Another Computer to see it.", "Cancel")
    Phase.Waiting -> Notice("Waiting for $host…", "Click Allow on your computer.", "Cancel", busy = true)
    is Phase.Starting -> Notice("Connected to $host", phase.note ?: "Starting the picture…", "Cancel", busy = true)
    Phase.Lost -> Notice("Lost connection to $host", "Reconnecting by itself…", "Close", "Reconnect", busy = true)
    is Phase.Ended -> when (val why = phase.why) {
        End.Denied -> Notice("Not allowed", "$host said no. You can ask again.", "Close", "Try Again")
        End.Late -> Notice("Nobody answered", "Click Allow on $host when it asks.", "Close", "Try Again")
        End.Unreachable -> Notice("Can't find $host", "Check that DeskSpan is open there and that both are on the same Wi-Fi, or use a USB cable.", "Close", "Try Again")
        End.BadAddress -> Notice("That address isn't right", "Scan the QR code on the computer instead.", "Close")
        is End.NoPicture -> Notice(
            "The picture didn't start", why.note ?: "Look at DeskSpan on your computer: it may need permission to show the screen.", "Close", "Try Again",
        )
        is End.Bye -> Notice("Disconnected", why.reason, "Close", "Reconnect")
    }
}

@Composable
fun StatusPage(session: Session) {
    val n = notice(session.phase, session.host) ?: return
    val lost = session.phase == Phase.Lost
    // A drop of a second or two only holds the picture still.
    var shown by remember(lost) { mutableStateOf(!lost) }
    LaunchedEffect(lost) {
        delay(2000)
        shown = true
    }
    AnimatedVisibility(shown, enter = fadeIn(), exit = fadeOut()) {
        Box(
            // Takes the touches: nothing behind it reacts.
            Modifier.fillMaxSize().background(if (lost) Color.Black.copy(alpha = 0.65f) else Calm.backdrop)
                .clickable(remember { MutableInteractionSource() }, null) {}.safeDrawingPadding().verticalScroll(rememberScrollState()).padding(20.dp),
            contentAlignment = Alignment.Center,
        ) {
            Column(
                Modifier.widthIn(max = 370.dp).fillMaxWidth().clip(RoundedCornerShape(24.dp)).background(Calm.card)
                    .border(1.dp, Calm.line, RoundedCornerShape(24.dp)).padding(26.dp, 32.dp, 26.dp, 18.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                if (n.busy) {
                    CircularProgressIndicator(Modifier.size(28.dp), color = Calm.text, trackColor = Calm.line, strokeWidth = 2.5.dp)
                    Spacer(Modifier.height(20.dp))
                }
                Words(n.title, Calm.text, 20, FontWeight.SemiBold, center = true)
                if (n.text.isNotEmpty()) {
                    Spacer(Modifier.height(8.dp))
                    Words(n.text, Calm.slate, center = true)
                }
                Spacer(Modifier.height(22.dp))
                if (session.phase is Phase.Code) CodeField(session)
                n.go?.let { Wide(it, filled = true) { session.again() } }
                Wide(n.close, filled = false) { session.leave() }
            }
        }
    }
}

@Composable
private fun Wide(text: String, filled: Boolean, onClick: () -> Unit) = Box(
    Modifier.fillMaxWidth().clip(CircleShape).background(if (filled) Calm.text else Color.Transparent)
        .clickable(role = Role.Button, onClick = onClick).heightIn(min = 48.dp),
    contentAlignment = Alignment.Center,
) { Words(text, if (filled) Calm.backdrop else Calm.slate, weight = FontWeight.SemiBold) }

@Composable
private fun CodeField(session: Session) {
    val code = rememberTextFieldState()
    val focus = remember { FocusRequester() }
    CompositionLocalProvider(LocalDesk provides DarkColors) {
        Field(
            code, "000000", Modifier.widthIn(max = 220.dp).focusRequester(focus).semantics { contentDescription = "The six digits" },
            KeyboardOptions(keyboardType = KeyboardType.NumberPassword),
            filter = { if (!asCharSequence().all { it in '0'..'9' } || length > 6) revertAllChanges() },
            style = TextStyle(fontSize = 30.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center),
        )
    }
    Spacer(Modifier.height(8.dp))
    LaunchedEffect(Unit) {
        focus.requestFocus()
        snapshotFlow { code.text.toString() }.collect {
            if (it.length == 6) {
                session.submit(it)
                code.clearText()
            }
        }
    }
}

/** The computer's screen. [track] is null while it is lost: the last picture stays. */
@Composable
fun ScreenPage(session: Session, track: VideoTrack?) {
    val live = session.phase == Phase.Live
    val passes = session.control && session.touch
    var bar by remember { mutableStateOf(true) }
    // Counts every wish to see the controls: each starts the three seconds again.
    var asked by remember { mutableIntStateOf(0) }
    var details by remember { mutableStateOf(false) }
    fun show() {
        bar = true
        asked++
    }
    LaunchedEffect(live) { if (live) show() else details = false }
    LaunchedEffect(asked, live, details) {
        if (!live || details) return@LaunchedEffect
        delay(3000)
        bar = false
    }
    Box(Modifier.fillMaxSize().background(Color.Black)) {
        AndroidView(
            factory = { ScreenView(it, session.egl.eglBaseContext, session::input, ::show) },
            update = {
                it.passes = passes
                it.show(track)
            },
            onRelease = { it.release() },
            modifier = Modifier.fillMaxSize(),
        )
        // While touches go to the computer, a tap can't bring the controls up.
        if (live && passes && !bar) {
            Box(
                Modifier.align(Alignment.TopCenter).size(88.dp, 26.dp).clickable(role = Role.Button, onClickLabel = "Show the controls", onClick = ::show)
                    .semantics { contentDescription = "Show the controls" }.padding(top = 5.dp),
                contentAlignment = Alignment.TopCenter,
            ) { Box(Modifier.size(36.dp, 4.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.38f))) }
        }
        AnimatedVisibility(live && bar, Modifier.align(Alignment.TopCenter).safeDrawingPadding(), enter = fadeIn(), exit = fadeOut()) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(10.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Controls(session, onDetails = { details = !details }, onUse = ::show)
                if (details) Details(session)
            }
        }
    }
}

@Composable
private fun Controls(session: Session, onDetails: () -> Unit, onUse: () -> Unit) = Row(
    Modifier.clip(CircleShape).background(Calm.glass).border(1.dp, Calm.line, CircleShape).padding(4.dp),
    horizontalArrangement = Arrangement.spacedBy(2.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    val slow = session.slow
    Row(
        Modifier.clip(CircleShape).clickable(role = Role.Button, onClick = onDetails).semantics { contentDescription = if (slow) "Slow connection" else "Connected" }
            .heightIn(min = 48.dp).widthIn(min = 48.dp).padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(10.dp).clip(CircleShape).background(if (slow) Calm.warn else Calm.good))
        if (slow) Words("Slow", Calm.warn, 13, FontWeight.SemiBold)
    }
    if (session.hasSound) {
        Tool(if (session.sound) SOUND else MUTED, if (session.sound) "Turn sound off" else "Turn sound on", if (session.sound) Calm.text else Calm.slate) {
            session.switchSound()
            onUse()
        }
    }
    if (session.control) {
        Tool(if (session.touch) TOUCH else "$TOUCH M4 4l16 16", if (session.touch) "Stop controlling the computer" else "Control the computer", if (session.touch) Calm.text else Calm.slate) {
            session.touch = !session.touch
            onUse()
        }
    }
    Tool("M6 6l12 12M18 6L6 18", "Disconnect", Calm.stop) { session.leave() }
}

@Composable
private fun Details(session: Session) = Column(
    Modifier.widthIn(max = 300.dp).clip(RoundedCornerShape(20.dp)).background(Calm.glass).border(1.dp, Calm.line, RoundedCornerShape(20.dp)).padding(16.dp),
    verticalArrangement = Arrangement.spacedBy(4.dp),
    horizontalAlignment = Alignment.CenterHorizontally,
) {
    val cable = session.address?.isCable == true
    Words("Connected to ${session.host}", Calm.text, 15, FontWeight.SemiBold, center = true)
    Words(
        when {
            session.slow && cable -> "Slow connection. Try another cable."
            session.slow -> "Slow Wi-Fi. Move closer to the router, or use a USB cable."
            cable -> "By USB. Working smoothly."
            else -> "Over Wi-Fi. Working smoothly."
        },
        Calm.slate, 13, center = true,
    )
}

private const val SPEAKER = "M4 9.5v5h3.2L12 18.5v-13L7.2 9.5z"
private const val SOUND = "$SPEAKER M15.5 9a4.2 4.2 0 0 1 0 6M18 6.5a7.8 7.8 0 0 1 0 11"
private const val MUTED = "$SPEAKER M16 9.5l5 5m0-5l-5 5"
private const val TOUCH = "M9 12.5V5.8a1.7 1.7 0 0 1 3.4 0v5m0 0a1.6 1.6 0 0 1 3.2 0v.9a1.5 1.5 0 0 1 3 .2v3.3a5.3 5.3 0 0 1-5.3 5.3h-.8" +
    "a5.3 5.3 0 0 1-4.2-2l-3.1-3.9a1.5 1.5 0 0 1 2.2-2L9 14.2"

/** An icon on a 24 × 24 grid, the same lines as on the browser's page. */
@Composable
private fun Tool(lines: String, label: String, color: Color, onClick: () -> Unit) {
    val path = remember(lines) { PathParser().parsePathString(lines).toPath() }
    Box(
        Modifier.size(48.dp).clip(CircleShape).clickable(role = Role.Button, onClick = onClick).semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Canvas(Modifier.size(22.dp)) {
            scale(size.width / 24f, pivot = Offset.Zero) {
                drawPath(path, color, style = Stroke(1.8f, cap = StrokeCap.Round, join = StrokeJoin.Round))
            }
        }
    }
}
