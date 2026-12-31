// Draws the picture and turns touches, pens, mice and keys into the "input"
// messages (packages/protocol/ts, `InputEvent`).

package app.deskspan.screen

import android.annotation.SuppressLint
import android.content.Context
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.ViewConfiguration
import android.widget.FrameLayout
import org.json.JSONObject
import org.webrtc.EglBase
import org.webrtc.RendererCommon
import org.webrtc.SurfaceViewRenderer
import org.webrtc.VideoTrack
import kotlin.math.PI
import kotlin.math.atan
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.tan

@SuppressLint("ViewConstructor") // Only made in code.
class ScreenView(context: Context, egl: EglBase.Context, private val send: (JSONObject) -> Unit, private val showBar: () -> Unit) :
    FrameLayout(context), RendererCommon.RendererEvents {
    private val picture = SurfaceViewRenderer(context)
    private var track: VideoTrack? = null

    @Volatile private var picW = 0

    @Volatile private var picH = 0
    private val keys = mutableSetOf<String>()
    private val wheel = ViewConfiguration.get(context).scaledVerticalScrollFactor

    init {
        picture.init(egl, this)
        picture.setScalingType(RendererCommon.ScalingType.SCALE_ASPECT_FIT)
        picture.setEnableHardwareScaler(true)
        addView(picture, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        isFocusable = true
        isFocusableInTouchMode = true
        contentDescription = "The computer's screen"
    }

    /** Touches go to the computer; otherwise a tap shows the controls. */
    var passes = false

    /** Null keeps the last picture. The old track was closed by its session: nothing to take off it. */
    fun show(new: VideoTrack?) {
        if (new === track) return
        track = new
        new?.addSink(picture)
    }

    fun release() {
        // Its session may have closed the track already; then it stopped drawing by itself.
        track = null
        releaseKeys()
        picture.release()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        requestFocus()
    }

    override fun onFirstFrameRendered() = Unit
    override fun onFrameResolutionChanged(w: Int, h: Int, rotation: Int) {
        picW = w
        picH = h
    }

    // touch, pen, mouse

    private fun pointer(e: MotionEvent, i: Int, kind: String, x: Float = e.getX(i), y: Float = e.getY(i), pressure: Float = e.getPressure(i)) {
        val spot = Spot.of(x, y, width, height, picW, picH)
        if (kind == "d" && !spot.inside) return
        val m = JSONObject().put("k", "p").put("e", kind).put("id", e.getPointerId(i)).put("x", spot.x).put("y", spot.y)
        when (e.getToolType(i)) {
            MotionEvent.TOOL_TYPE_STYLUS, MotionEvent.TOOL_TYPE_ERASER -> {
                // Lean and direction → degrees left/right and up/down, as browsers count them.
                val lean = tan(e.getAxisValue(MotionEvent.AXIS_TILT, i).toDouble().coerceAtMost(PI / 2 - 0.05))
                val way = e.getOrientation(i).toDouble()
                m.put("pt", "p").put("pr", pressure.coerceIn(0f, 1f).toDouble())
                    .put("tx", degrees(atan(sin(way) * lean))).put("ty", degrees(atan(-cos(way) * lean)))
                    .put("b", if (kind == "u") 0 else 1)
            }
            MotionEvent.TOOL_TYPE_MOUSE ->
                // Android's bits for left, right and middle are a browser's too.
                m.put("pt", "m").put("pr", 0.5).put("tx", 0).put("ty", 0).put("b", e.buttonState and 7)
            else -> m.put("pt", "t").put("pr", 0.5).put("tx", 0).put("ty", 0).put("b", if (kind == "u") 0 else 1)
        }
        send(m)
    }

    private fun degrees(r: Double) = (r * 180 / PI).roundToInt()

    @SuppressLint("ClickableViewAccessibility") // The picture is not a button.
    override fun onTouchEvent(e: MotionEvent): Boolean {
        if (!passes) {
            if (e.actionMasked == MotionEvent.ACTION_DOWN) showBar()
            return true
        }
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                requestUnbufferedDispatch(e)
                // Three fingers: the controls, and no half-finished click.
                if (e.pointerCount >= 3) {
                    for (i in 0 until e.pointerCount) pointer(e, i, "c")
                    showBar()
                } else {
                    pointer(e, e.actionIndex, "d")
                }
            }
            MotionEvent.ACTION_MOVE -> for (i in 0 until e.pointerCount) {
                // Every point the pen drew, not just the last one.
                for (h in 0 until e.historySize) pointer(e, i, "m", e.getHistoricalX(i, h), e.getHistoricalY(i, h), e.getHistoricalPressure(i, h))
                pointer(e, i, "m")
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> pointer(e, e.actionIndex, "u")
            MotionEvent.ACTION_CANCEL -> for (i in 0 until e.pointerCount) pointer(e, i, "c")
        }
        return true
    }

    override fun onGenericMotionEvent(e: MotionEvent): Boolean {
        if (!e.isFromSource(InputDevice.SOURCE_CLASS_POINTER)) return super.onGenericMotionEvent(e)
        when (e.actionMasked) {
            MotionEvent.ACTION_HOVER_MOVE -> {
                if (e.y < 10 || !passes) showBar()
                val spot = Spot.of(e.x, e.y, width, height, picW, picH)
                send(JSONObject().put("k", "p").put("e", "m").put("id", 0).put("pt", "m").put("x", spot.x).put("y", spot.y).put("pr", 0).put("tx", 0).put("ty", 0).put("b", 0))
            }
            MotionEvent.ACTION_SCROLL -> {
                val spot = Spot.of(e.x, e.y, width, height, picW, picH)
                val density = resources.displayMetrics.density
                // Android's wheel counts up as positive, a browser's down.
                send(
                    JSONObject().put("k", "w").put("x", spot.x).put("y", spot.y)
                        .put("dx", (e.getAxisValue(MotionEvent.AXIS_HSCROLL) * wheel / density).toDouble())
                        .put("dy", (-e.getAxisValue(MotionEvent.AXIS_VSCROLL) * wheel / density).toDouble()),
                )
            }
            else -> return super.onGenericMotionEvent(e)
        }
        return true
    }

    // a connected keyboard

    override fun onKeyDown(code: Int, e: KeyEvent): Boolean {
        val name = KeyCodes.name(code) ?: return super.onKeyDown(code, e)
        keys.add(name)
        key(name, "d")
        return true
    }

    override fun onKeyUp(code: Int, e: KeyEvent): Boolean {
        val name = KeyCodes.name(code) ?: return super.onKeyUp(code, e)
        if (keys.remove(name)) key(name, "u")
        return true
    }

    /** Switching away mid-press: nothing stays held on the computer. */
    override fun onWindowFocusChanged(has: Boolean) {
        super.onWindowFocusChanged(has)
        if (!has) releaseKeys()
    }

    private fun key(name: String, kind: String) = send(JSONObject().put("k", "k").put("e", kind).put("code", name).put("mac", false))

    private fun releaseKeys() {
        keys.forEach { key(it, "u") }
        keys.clear()
    }
}

/** Android's keys → the names browsers use (`KeyboardEvent.code`). Volume, Back and Home stay Android's. */
object KeyCodes {
    private val others = mapOf(
        KeyEvent.KEYCODE_ENTER to "Enter", KeyEvent.KEYCODE_ESCAPE to "Escape", KeyEvent.KEYCODE_DEL to "Backspace",
        KeyEvent.KEYCODE_TAB to "Tab", KeyEvent.KEYCODE_SPACE to "Space", KeyEvent.KEYCODE_MINUS to "Minus",
        KeyEvent.KEYCODE_EQUALS to "Equal", KeyEvent.KEYCODE_LEFT_BRACKET to "BracketLeft", KeyEvent.KEYCODE_RIGHT_BRACKET to "BracketRight",
        KeyEvent.KEYCODE_BACKSLASH to "Backslash", KeyEvent.KEYCODE_SEMICOLON to "Semicolon", KeyEvent.KEYCODE_APOSTROPHE to "Quote",
        KeyEvent.KEYCODE_GRAVE to "Backquote", KeyEvent.KEYCODE_COMMA to "Comma", KeyEvent.KEYCODE_PERIOD to "Period",
        KeyEvent.KEYCODE_SLASH to "Slash", KeyEvent.KEYCODE_CAPS_LOCK to "CapsLock", KeyEvent.KEYCODE_INSERT to "Insert",
        KeyEvent.KEYCODE_MOVE_HOME to "Home", KeyEvent.KEYCODE_PAGE_UP to "PageUp", KeyEvent.KEYCODE_FORWARD_DEL to "Delete",
        KeyEvent.KEYCODE_MOVE_END to "End", KeyEvent.KEYCODE_PAGE_DOWN to "PageDown", KeyEvent.KEYCODE_DPAD_RIGHT to "ArrowRight",
        KeyEvent.KEYCODE_DPAD_LEFT to "ArrowLeft", KeyEvent.KEYCODE_DPAD_DOWN to "ArrowDown", KeyEvent.KEYCODE_DPAD_UP to "ArrowUp",
        KeyEvent.KEYCODE_CTRL_LEFT to "ControlLeft", KeyEvent.KEYCODE_SHIFT_LEFT to "ShiftLeft", KeyEvent.KEYCODE_ALT_LEFT to "AltLeft",
        KeyEvent.KEYCODE_META_LEFT to "MetaLeft", KeyEvent.KEYCODE_CTRL_RIGHT to "ControlRight", KeyEvent.KEYCODE_SHIFT_RIGHT to "ShiftRight",
        KeyEvent.KEYCODE_ALT_RIGHT to "AltRight", KeyEvent.KEYCODE_META_RIGHT to "MetaRight",
    )

    fun name(code: Int): String? = when (code) {
        in KeyEvent.KEYCODE_A..KeyEvent.KEYCODE_Z -> "Key${'A' + (code - KeyEvent.KEYCODE_A)}"
        in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9 -> "Digit${code - KeyEvent.KEYCODE_0}"
        in KeyEvent.KEYCODE_F1..KeyEvent.KEYCODE_F12 -> "F${code - KeyEvent.KEYCODE_F1 + 1}"
        else -> others[code]
    }
}
