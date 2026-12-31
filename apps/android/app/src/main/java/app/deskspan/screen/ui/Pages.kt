// The app's three pages. Pieces and colours: packages/ui/SPEC.md.

package app.deskspan.screen.ui

import android.net.nsd.NsdServiceInfo
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import app.deskspan.screen.Address
import app.deskspan.screen.Finder
import app.deskspan.screen.Paired
import app.deskspan.screen.Phase
import app.deskspan.screen.ScreenView
import app.deskspan.screen.Session
import app.deskspan.screen.Telemetry
import app.deskspan.screen.shownName
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.webrtc.VideoTrack
import java.util.Locale

val LocalDesk = staticCompositionLocalOf { LightColors }

@Composable
fun HomePage(session: Session, finder: Finder, name: String) {
    val c = LocalDesk.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val typed = rememberTextFieldState()
    var problem by remember { mutableStateOf<String?>(null) }
    var resolving by remember { mutableStateOf<String?>(null) }
    var forgetting by remember { mutableStateOf<Paired?>(null) }

    fun go(text: String) {
        val link = Address.parse(text)
        problem = if (link == null) "That isn't a DeskSpan address. It looks like 192.168.1.5:47800." else null
        if (link != null) session.connect(link.address, link.token)
    }

    fun open(found: NsdServiceInfo) {
        val name = found.serviceName
        resolving = name
        scope.launch {
            val a = finder.resolve(found)
            resolving = null
            if (a == null) {
                problem = "$name didn't answer. Check that DeskSpan is still sharing there."
            } else {
                val known = session.paired.firstOrNull { it.address == a } ?: session.paired.firstOrNull { it.service == name }
                session.connect(a, known = known, service = name)
            }
        }
    }

    fun scan() {
        val options = GmsBarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build()
        GmsBarcodeScanning.getClient(context, options).startScan()
            .addOnSuccessListener { it.rawValue?.let(::go) }
            .addOnFailureListener { problem = "The scanner didn't open. Type the address instead." }
    }

    Box(Modifier.fillMaxSize().safeDrawingPadding().verticalScroll(rememberScrollState()), contentAlignment = Alignment.TopCenter) {
        Column(Modifier.widthIn(max = 620.dp).padding(20.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Words("DeskSpan", size = 32, weight = FontWeight.ExtraBold)
            finder.cable?.let { cable ->
                Row(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(RadiusCard)).background(c.lime)
                        .clickable(role = Role.Button) { session.connect(cable, known = session.paired.firstOrNull()) }.padding(18.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Words("Computer on the USB cable", c.onLime, 17, FontWeight.SemiBold)
                        Words("Fastest and steadiest", c.onLime, 14)
                    }
                    Text(
                        "USB-TUNNEL", color = c.onLime, fontSize = 12.sp, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.border(BorderStroke(1.dp, c.onLime.copy(alpha = 0.3f)), RoundedCornerShape(6.dp)).padding(8.dp, 4.dp),
                    )
                }
            }
            Card("Ready to be a screen") {
                Words("On your computer, open DeskSpan and choose “$name”. Or choose the computer here.", c.text2, 15)
            }
            Card("Computers nearby") {
                if (finder.computers.isEmpty()) Words("Looking… Open DeskSpan on a computer on the same Wi-Fi. No Wi-Fi? Connect the computer to this device's hotspot.", c.text2, 15)
                finder.computers.forEach { s ->
                    Line(shownName(s.serviceName), if (resolving == s.serviceName) "Connecting…" else null) { open(s) }
                }
            }
            if (session.paired.isNotEmpty()) {
                Card("Paired computers") {
                    session.paired.forEach { p ->
                        Line(p.host, if (p.address.isCable) "By USB cable" else p.address.text, onHold = { forgetting = p }) { session.connect(p.address, known = p) }
                        if (forgetting == p) {
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Pill("Forget ${p.host}", filled = true) {
                                    session.forget(p)
                                    forgetting = null
                                }
                                Pill("Keep") { forgetting = null }
                            }
                        }
                    }
                }
            }
            Card("Another way") {
                Pill("Scan the QR code", filled = true) { scan() }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Field(
                        typed, "Address, like 192.168.1.5", Modifier.weight(1f),
                        KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go), onGo = { go(typed.text.toString()) },
                    )
                    Pill("Connect", enabled = typed.text.isNotBlank()) { go(typed.text.toString()) }
                }
                problem?.let { Words(it, c.red, 15) }
            }
        }
    }
}

/** A computer nearby picked this device. */
@Composable
fun InviteQuestion(host: String, answer: (Boolean) -> Unit) = Dialog(onDismissRequest = { answer(false) }) {
    val c = LocalDesk.current
    Column(
        Modifier.widthIn(max = 440.dp).clip(RoundedCornerShape(RadiusCard)).background(c.group).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Words("$host wants to use this device as a screen", size = 20, weight = FontWeight.Bold, center = true)
        Words("Only connect to a computer you know.", c.text2, center = true)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Pill("Connect", filled = true) { answer(true) }
            Pill("Not now") { answer(false) }
        }
    }
}

/** Everything between choosing a computer and the picture. */
@Composable
fun StatusPage(session: Session) {
    val c = LocalDesk.current
    Box(Modifier.fillMaxSize().safeDrawingPadding().padding(20.dp), contentAlignment = Alignment.Center) {
        Column(
            Modifier.widthIn(max = 440.dp).clip(RoundedCornerShape(RadiusCard)).background(c.group).padding(28.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            when (val p = session.phase) {
                is Phase.Connecting -> Busy(p.text)
                is Phase.Connected -> Busy(p.text)
                Phase.Waiting -> {
                    Words("Click Allow on the computer", size = 21, weight = FontWeight.Bold, center = true)
                    Words("DeskSpan there is asking whether this device may connect.", c.text2, center = true)
                }
                is Phase.Code -> {
                    Words("Type the code from the computer", size = 21, weight = FontWeight.Bold, center = true)
                    Words(p.message ?: "It's under the QR code, on the Share screen page.", c.text2, center = true)
                    CodeField(session)
                }
                is Phase.Ended -> {
                    Words(p.why, center = true)
                    session.address?.let { a -> Pill("Try again", filled = true) { session.connect(a) } }
                }
                Phase.Idle, Phase.Live -> Unit
            }
            Pill("Back") { session.leave() }
        }
    }
}

@Composable
private fun Busy(text: String) {
    CircularProgressIndicator(color = LocalDesk.current.text2)
    Words(text, center = true)
}

@Composable
private fun CodeField(session: Session) {
    val code = rememberTextFieldState()
    val focus = remember { FocusRequester() }
    Field(
        code, "000000", Modifier.widthIn(max = 220.dp).focusRequester(focus), KeyboardOptions(keyboardType = KeyboardType.NumberPassword),
        filter = { if (!asCharSequence().all { it in '0'..'9' } || length > 6) revertAllChanges() },
        style = TextStyle(fontSize = 32.sp, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold, textAlign = TextAlign.Center),
    )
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

/** The computer's screen, with the controls that three fingers bring back. */
@Composable
fun ScreenPage(session: Session, track: VideoTrack) {
    var bar by remember { mutableStateOf(true) }
    var asked by remember { mutableIntStateOf(0) }
    var keep by rememberSaveable { mutableStateOf(false) }
    val cable = session.address?.isCable == true
    LaunchedEffect(asked) {
        delay(4000)
        bar = false
    }
    Box(Modifier.fillMaxSize().background(Color.Black)) {
        AndroidView(
            factory = {
                ScreenView(it, session.egl.eglBaseContext, session::input) {
                    bar = true
                    asked++
                }
            },
            update = { it.show(track) },
            onRelease = { it.release() },
            modifier = Modifier.fillMaxSize(),
        )
        if (bar) {
            Row(
                Modifier.align(Alignment.TopCenter).padding(12.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.72f)).padding(8.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Figures(session.stats, cable)
                GlassPill(if (keep) "Hide figures" else "Keep figures") { keep = !keep }
                GlassPill("Disconnect") { session.leave() }
            }
        } else if (keep) {
            Box(Modifier.align(Alignment.TopCenter).padding(8.dp)) { Figures(session.stats, cable) }
        }
    }
}

@Composable
private fun Figures(s: Telemetry, cable: Boolean) {
    val text = listOfNotNull(
        if (cable) "USB" else "WIFI",
        s.fps?.let { "%.0f fps".format(Locale.ROOT, it) },
        s.rttMs?.let { "%.1f ms".format(Locale.ROOT, it) },
        s.kbps?.let { "%.1f Mbit/s".format(Locale.ROOT, it / 1000) },
        s.dropped?.let { "$it dropped" },
    ).joinToString("  ")
    Text(
        text, color = Color.White, fontSize = 12.sp, fontFamily = FontFamily.Monospace, maxLines = 1,
        modifier = Modifier.clip(CircleShape).background(Color.Black.copy(alpha = 0.6f)).padding(10.dp, 5.dp),
    )
}

// pieces

@Composable
private fun Words(text: String, color: Color = LocalDesk.current.text, size: Int = 16, weight: FontWeight = FontWeight.Normal, center: Boolean = false) =
    Text(text, color = color, fontSize = size.sp, lineHeight = (size * 1.35).sp, fontWeight = weight, textAlign = if (center) TextAlign.Center else null)

@Composable
private fun Card(title: String, content: @Composable ColumnScope.() -> Unit) = Column(
    Modifier.fillMaxWidth().clip(RoundedCornerShape(RadiusCard)).background(LocalDesk.current.group).padding(18.dp),
    verticalArrangement = Arrangement.spacedBy(12.dp),
) {
    Words(title, size = 17, weight = FontWeight.SemiBold)
    content()
}

@Composable
private fun Line(title: String, detail: String?, onHold: (() -> Unit)? = null, onClick: () -> Unit) = Row(
    Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius))
        .combinedClickable(role = Role.Button, onLongClickLabel = onHold?.let { "Forget" }, onLongClick = onHold, onClick = onClick)
        .heightIn(min = 48.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    val c = LocalDesk.current
    Column(Modifier.weight(1f)) {
        Words(title)
        if (detail != null) Text(detail, color = c.text2, fontSize = 13.sp, fontFamily = FontFamily.Monospace)
    }
    Words("›", c.text3, 22)
}

@Composable
private fun Pill(text: String, filled: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    val c = LocalDesk.current
    Box(
        Modifier.alpha(if (enabled) 1f else 0.45f).clip(CircleShape).background(if (filled) c.accent else c.well)
            .clickable(enabled, role = Role.Button, onClick = onClick).heightIn(min = 48.dp).padding(horizontal = 18.dp),
        contentAlignment = Alignment.Center,
    ) { Words(text, if (filled) c.accentText else c.text, weight = FontWeight.SemiBold) }
}

@Composable
private fun GlassPill(text: String, onClick: () -> Unit) = Box(
    Modifier.clip(CircleShape).background(Color.White.copy(alpha = 0.16f)).clickable(role = Role.Button, onClick = onClick)
        .heightIn(min = 48.dp).padding(horizontal = 14.dp),
    contentAlignment = Alignment.Center,
) { Words(text, Color.White, 14, FontWeight.SemiBold) }

@Composable
private fun Field(
    state: TextFieldState,
    hint: String,
    modifier: Modifier = Modifier,
    options: KeyboardOptions = KeyboardOptions.Default,
    filter: InputTransformation? = null,
    onGo: () -> Unit = {},
    style: TextStyle = TextStyle(fontSize = 16.sp),
) {
    val c = LocalDesk.current
    BasicTextField(
        state, modifier, inputTransformation = filter, keyboardOptions = options, onKeyboardAction = { onGo() }, lineLimits = TextFieldLineLimits.SingleLine,
        textStyle = style.copy(color = c.text), cursorBrush = SolidColor(c.text),
        decorator = { inner ->
            Box(Modifier.clip(RoundedCornerShape(Radius)).background(c.well).heightIn(min = 48.dp).padding(horizontal = 14.dp), contentAlignment = Alignment.CenterStart) {
                if (state.text.isEmpty()) Text(hint, style = style, color = c.text3, maxLines = 1, modifier = Modifier.fillMaxWidth())
                inner()
            }
        },
    )
}
