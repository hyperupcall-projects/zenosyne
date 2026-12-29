package dev.kofler.zenosyne.assist

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.drawable.GradientDrawable
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.os.Build
import android.os.SystemClock
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityManager
import android.view.animation.PathInterpolator
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import dev.kofler.zenosyne.Fonts
import dev.kofler.zenosyne.widget.parsePath
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

// As PRESS_SCALE, PRESS and SPRING in core/src/motion/mod.rs.
private const val PRESS_SCALE = 0.9f
private const val PRESS = 220L
private val SPRING = PathInterpolator(0.3f, 1.9f, 0.5f, 1f)

/**
 * The power button's menu as `core/src/tilt_menu.rs` describes it. The app
 * writes it to a file whenever its settings change, so that this can show it
 * before the app has started.
 */
class TiltMenu private constructor(
    val wait: Long,
    val scale: Float,
    val animate: Boolean,
    val buttons: List<Choice>,
) {
    class Choice(
        /** What the app is told when it is chosen. */
        val id: String,
        val name: String,
        val label: String,
        /** The corner and the side of the square its picture is drawn in. */
        val corner: Float,
        val side: Float,
        val layers: List<Layer>,
    )

    /** One shape of a picture, filled unless it has a line's width. */
    class Layer(val path: Path, val width: Float?, val light: Int, val dark: Int)

    companion object {
        private const val FILE = "tilt-menu.json"

        /** The sensor that says how the phone is turned, without its compass if possible. */
        fun sensor(context: Context): Sensor? =
            context.getSystemService(SensorManager::class.java)?.run {
                getDefaultSensor(Sensor.TYPE_GAME_ROTATION_VECTOR)
                    ?: getDefaultSensor(Sensor.TYPE_ROTATION_VECTOR)
            }

        /** The menu, unless it is off or this phone cannot tell how it is tilted. */
        fun load(context: Context): TiltMenu? = try {
            val json = JSONObject(File(context.filesDir, FILE).readText())
            if (json.getBoolean("on") && sensor(context) != null) parse(json) else null
        } catch (_: Exception) {
            // Not written yet, or from a version that wrote something else.
            null
        }

        private fun parse(json: JSONObject): TiltMenu {
            val buttons = json.getJSONArray("buttons").objects().map { button ->
                Choice(
                    id = button.getString("choice"),
                    name = button.getString("name"),
                    label = button.getString("label"),
                    corner = button.getDouble("corner").toFloat(),
                    side = button.getDouble("side").toFloat(),
                    layers = button.getJSONArray("layers").objects().map { layer ->
                        Layer(
                            path = parsePath(layer.getString("path")),
                            width = if (layer.has("width")) layer.getDouble("width").toFloat() else null,
                            light = Color.parseColor(layer.getString("light")),
                            dark = Color.parseColor(layer.getString("dark")),
                        )
                    },
                )
            }
            check(buttons.size == TiltGrid.COLUMNS * TiltGrid.ROWS)
            return TiltMenu(
                wait = json.getLong("wait"),
                scale = json.getDouble("tilt").toFloat(),
                animate = json.getBoolean("animate"),
                buttons = buttons,
            )
        }

        private fun JSONArray.objects(): List<JSONObject> =
            (0 until length()).map { getJSONObject(it) }
    }
}

/**
 * The menu on screen. Tilting the phone toward a button chooses it, as does
 * tapping it. Keeping the phone still opens the app, and tapping around the
 * menu puts it away.
 */
internal class TiltMenuView(
    context: Context,
    private val menu: TiltMenu,
    private val colors: AssistColors,
    private val waitForWindow: Boolean,
    private val onChoose: (String) -> Unit,
    private val onOpen: () -> Unit,
    onDismiss: () -> Unit,
) : FrameLayout(context), SensorEventListener {
    private val sensors = context.getSystemService(SensorManager::class.java)
    private val buttons: List<ChoiceButton>
    private val panel: View
    private val revealAfterLaunch = Runnable(::reveal)
    private var grid: TiltGrid? = null
    private var heard = false
    private var done = false

    init {
        setOnClickListener { onDismiss() }
        buttons = menu.buttons.map { choice ->
            ChoiceButton(context, choice, colors, menu.animate).apply {
                setOnClickListener { finish { onChoose(choice.id) } }
            }
        }
        val metrics = resources.displayMetrics
        panel = buildPanel().apply { visibility = View.INVISIBLE }
        addView(
            panel,
            LayoutParams(
                (metrics.widthPixels - 2 * dp(16f)).coerceAtMost(dp(360f)),
                (metrics.heightPixels - 2 * dp(24f)).coerceAtMost(dp(TALL)),
                Gravity.CENTER,
            ),
        )
    }

    private fun dp(value: Float): Int = context.dp(value)

    private fun buildPanel(): View {
        val padding = dp(10f)
        val gap = dp(4f)
        val panel = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(padding, padding, padding, 0)
            // What is lit grows a little past its place.
            clipChildren = false
            clipToPadding = false
            background = GradientDrawable().apply {
                setColor(this@TiltMenuView.colors.surface)
                cornerRadius = dp(24f).toFloat()
            }
            // Swallow taps so they do not reach what puts the menu away.
            isClickable = true
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                accessibilityPaneTitle = "Zenosyne menu"
            }
        }
        for (row in buttons.chunked(TiltGrid.COLUMNS)) {
            val line = LinearLayout(context).apply { clipChildren = false }
            for (button in row) {
                line.addView(
                    button,
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f)
                        .apply { setMargins(gap, gap, gap, gap) },
                )
            }
            panel.addView(
                line,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
            )
        }
        panel.addView(
            TextView(context).apply {
                text = "Tilt toward one, or keep still to open Zenosyne"
                contentDescription = "Open Zenosyne"
                gravity = Gravity.CENTER
                maxLines = 2
                setTextColor(colors.muted)
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
                typeface = Fonts.sans(context)
                setOnClickListener { finish(onOpen) }
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(48f)),
        )
        return panel
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (waitForWindow) {
            // Android may omit its completion callback when there is no transition.
            postDelayed(revealAfterLaunch, WINDOW_LAUNCH_TIMEOUT)
        } else {
            reveal()
        }
    }

    /** Show the panel once Android's assistant window has finished sliding in. */
    fun reveal() {
        if (done || panel.visibility == View.VISIBLE) return
        removeCallbacks(revealAfterLaunch)
        setBackgroundColor(0x99000000.toInt())
        val systemAnimates = Build.VERSION.SDK_INT < Build.VERSION_CODES.O || ValueAnimator.areAnimatorsEnabled()
        if (menu.animate && systemAnimates) {
            panel.scaleX = OPEN_SCALE
            panel.scaleY = OPEN_SCALE
            panel.animate().scaleX(1f).scaleY(1f).setDuration(PRESS).setInterpolator(SPRING)
        }
        panel.visibility = View.VISIBLE

        // Someone who has the buttons read out needs the phone to be moved, and
        // time. They choose by touch.
        val reader = context.getSystemService(AccessibilityManager::class.java)
        if (reader?.isTouchExplorationEnabled == true) return
        // The time starts once there is something to see.
        postOnAnimation { postOnAnimation(::listen) }
    }

    override fun onDetachedFromWindow() {
        done = true
        removeCallbacks(revealAfterLaunch)
        panel.animate().cancel()
        sensors?.unregisterListener(this)
        super.onDetachedFromWindow()
    }

    private fun listen() {
        if (done) return
        @Suppress("DEPRECATION")
        grid = TiltGrid(menu.wait, menu.scale, display?.rotation ?: 0)
        sensors?.registerListener(this, TiltMenu.sensor(context), SensorManager.SENSOR_DELAY_GAME)
        // A sensor that says nothing must not keep the app from opening.
        postDelayed({ if (!heard) finish(onOpen) }, menu.wait + 500)
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit

    override fun onSensorChanged(event: SensorEvent) {
        val grid = grid
        if (done || grid == null) return
        heard = true
        val turn = FloatArray(4)
        SensorManager.getQuaternionFromVector(turn, event.values)
        val before = grid.lit
        val outcome = grid.update(
            SystemClock.uptimeMillis(),
            Quaternion(turn[0], turn[1], turn[2], turn[3]),
        )
        val lit = grid.lit
        if (lit != before) {
            buttons.forEachIndexed { index, button -> button.lit = index == lit }
            if (lit != null) performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
        }
        when (outcome) {
            TiltGrid.Outcome.OPEN -> Unit
            TiltGrid.Outcome.STILL -> finish(onOpen)
            TiltGrid.Outcome.CHOSEN -> if (lit != null) {
                performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                finish { onChoose(menu.buttons[lit].id) }
            }
        }
    }

    /** Only one thing ever comes of the menu. */
    private fun finish(outcome: () -> Unit) {
        if (done) return
        done = true
        sensors?.unregisterListener(this)
        outcome()
    }

    private companion object {
        /** How tall it is where there is room, in dp. */
        const val TALL = 430f
        const val OPEN_SCALE = 0.95f
        const val WINDOW_LAUNCH_TIMEOUT = 400L
    }
}

private fun Context.dp(value: Float): Int =
    TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, value, resources.displayMetrics).toInt()

/** One button: its picture over its name. */
private class ChoiceButton(
    context: Context,
    choice: TiltMenu.Choice,
    private val colors: AssistColors,
    private val animate: Boolean,
) : LinearLayout(context) {
    private val face = GradientDrawable().apply { cornerRadius = context.dp(16f).toFloat() }

    /** Whether the phone is tilted toward it. */
    var lit = false
        set(value) {
            field = value
            paint()
            settle()
        }

    init {
        orientation = VERTICAL
        gravity = Gravity.CENTER
        isClickable = true
        isFocusable = true
        contentDescription = choice.label
        background = face
        val size = context.dp(32f)
        addView(PictureView(context, choice, colors.dark), LayoutParams(size, size))
        addView(
            TextView(context).apply {
                text = choice.name
                gravity = Gravity.CENTER
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                setTextColor(colors.text)
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
                typeface = Fonts.sans(context, 500)
                importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
            },
            LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                .apply { topMargin = context.dp(4f) },
        )
        paint()
    }

    override fun getAccessibilityClassName(): CharSequence = "android.widget.Button"

    private fun paint() {
        face.setColor(if (lit) mixed(colors.accent, colors.surface, 0.22f) else colors.surface)
        face.setStroke(
            context.dp(if (lit) 3f else 1f).coerceAtLeast(1),
            if (lit) colors.accent else colors.line,
        )
    }

    override fun drawableStateChanged() {
        super.drawableStateChanged()
        settle()
    }

    private var size = 1f

    /** Gives when pressed and grows when lit, springing a little past both. */
    private fun settle() {
        if (!animate) return
        val next = if (isPressed) PRESS_SCALE else if (lit) LIT else 1f
        if (next == size) return
        size = next
        animate().scaleX(next).scaleY(next).setDuration(PRESS).setInterpolator(SPRING)
    }

    private companion object {
        const val LIT = 1.05f

        fun mixed(over: Int, under: Int, share: Float): Int {
            val channel = { of: (Int) -> Int ->
                (of(over) * share + of(under) * (1 - share)).toInt()
            }
            return Color.rgb(channel(Color::red), channel(Color::green), channel(Color::blue))
        }
    }
}

private class PictureView(
    context: Context,
    private val choice: TiltMenu.Choice,
    private val dark: Boolean,
) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }

    override fun onDraw(canvas: Canvas) {
        val scale = minOf(width, height) / choice.side
        canvas.scale(scale, scale)
        canvas.translate(-choice.corner, -choice.corner)
        for (layer in choice.layers) {
            paint.color = if (dark) layer.dark else layer.light
            paint.style = if (layer.width == null) Paint.Style.FILL else Paint.Style.STROKE
            paint.strokeWidth = layer.width ?: 0f
            canvas.drawPath(layer.path, paint)
        }
    }
}
