package dev.kofler.zenosyne.assist

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BlurMaskFilter
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PathMeasure
import android.graphics.Rect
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
import android.view.MotionEvent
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
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.roundToInt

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
    val scale: Float,
    /** For how many milliseconds a button is tilted toward before it opens. */
    val hold: Long,
    val animate: Boolean,
    internal val panel: SurfaceStyle,
    internal val button: SurfaceStyle,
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

        /** The menu, unless it is off. */
        fun load(context: Context): TiltMenu? = try {
            val json = JSONObject(File(context.filesDir, FILE).readText())
            if (json.getBoolean("on")) parse(json) else null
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
                scale = json.getDouble("tilt").toFloat(),
                // A menu cached before there was a choice has none.
                hold = json.optLong("hold", 700L).coerceAtLeast(1L),
                animate = json.getBoolean("animate"),
                panel = SurfaceStyle.read(json.optJSONObject("panel"), SurfaceStyle.PANEL),
                button = SurfaceStyle.read(json.optJSONObject("button"), SurfaceStyle.BUTTON),
                buttons = buttons,
            )
        }

        private fun JSONArray.objects(): List<JSONObject> =
            (0 until length()).map { getJSONObject(it) }
    }
}

internal data class SurfaceStyle(
    val radius: Float,
    val shadowY: Float,
    val shadowBlur: Float,
    val lightAlpha: Float,
    val darkAlpha: Float,
) {
    companion object {
        // Shared theme values for a cached menu from before it carried its own style.
        val PANEL = SurfaceStyle(8f, 6f, 18f, 0.26f, 0.6f)
        val BUTTON = SurfaceStyle(6f, 1.5f, 4f, 0.18f, 0.54f)

        fun read(json: JSONObject?, fallback: SurfaceStyle): SurfaceStyle = json?.let {
            SurfaceStyle(
                it.getDouble("radius").toFloat(),
                it.getDouble("shadow_y").toFloat(),
                it.getDouble("shadow_blur").toFloat(),
                it.getDouble("shadow_light").toFloat(),
                it.getDouble("shadow_dark").toFloat(),
            )
        } ?: fallback
    }
}

/**
 * Tilting toward a shortcut highlights it, and keeping the phone there opens it.
 * So does a tap, and one beside them dismisses the menu.
 */
internal class TiltMenuView(
    context: Context,
    private val menu: TiltMenu,
    private val colors: AssistColors,
    private val waitForWindow: Boolean,
    private val onChoose: (String) -> Unit,
    onDismiss: () -> Unit,
) : FrameLayout(context), SensorEventListener {
    private val sensors = context.getSystemService(SensorManager::class.java)
    private val buttons: List<ChoiceButton>
    private val panel: View
    private val revealAfterLaunch = Runnable(::reveal)
    private var grid: TiltGrid? = null
    private var touched = false
    private var done = false

    init {
        clipChildren = false
        setOnClickListener { finish(onDismiss) }
        val metrics = resources.displayMetrics
        val width = (metrics.widthPixels - 2 * dp(16f)).coerceIn(1, dp(360f))
        val height = (metrics.heightPixels - 2 * dp(24f)).coerceIn(1, dp(TALL))
        val iconSize = (height / TiltGrid.ROWS * 0.45f).toInt().coerceIn(1, dp(44f))
        buttons = menu.buttons.map { choice ->
            ChoiceButton(context, choice, colors, menu.button, iconSize, menu.animate).apply {
                setOnClickListener { finish { onChoose(choice.id) } }
            }
        }
        panel = buildPanel().apply { visibility = View.INVISIBLE }
        addView(
            panel,
            LayoutParams(width, height, Gravity.CENTER),
        )
    }

    private fun dp(value: Float): Int = context.dp(value)

    private fun buildPanel(): View {
        val padding = dp(10f)
        val gap = dp(4f)
        val panel = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(padding, padding, padding, padding)
            // What is lit grows a little past its place.
            clipChildren = false
            clipToPadding = false
            background = RaisedSurface(context, menu.panel, colors.dark).apply {
                setColor(this@TiltMenuView.colors.surface)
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
        // Take the first reading once there is something to see.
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
        val sensor = TiltMenu.sensor(context) ?: return
        @Suppress("DEPRECATION")
        grid = TiltGrid(menu.scale, display?.rotation ?: 0, menu.hold)
        sensors?.registerListener(this, sensor, SensorManager.SENSOR_DELAY_GAME)
    }

    /** A finger on the screen is about to choose, so tilting does not meanwhile. */
    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        touched = when (event.actionMasked) {
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> false
            else -> true
        }
        return super.dispatchTouchEvent(event)
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit

    override fun onSensorChanged(event: SensorEvent) {
        val grid = grid
        if (done || grid == null) return
        val turn = FloatArray(4)
        SensorManager.getQuaternionFromVector(turn, event.values)
        val before = grid.lit
        val lit = grid.update(
            SystemClock.uptimeMillis(),
            Quaternion(turn[0], turn[1], turn[2], turn[3]),
        )
        if (lit != before) {
            buttons.forEachIndexed { index, button -> button.lit = index == lit }
            if (lit != null) performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
        }
        if (touched) grid.restart()
        if (lit == null) return
        buttons[lit].filled = grid.filled
        if (grid.filled >= 1f) {
            performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
            finish { onChoose(menu.buttons[lit].id) }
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

/** Paint the shared shadow once per size so it can move with the surface. */
private class RaisedSurface(context: Context, style: SurfaceStyle, dark: Boolean) : GradientDrawable() {
    private val density = context.resources.displayMetrics.density
    private val radius = style.radius * density
    private val offset = style.shadowY * density
    private val blur = style.shadowBlur * density
    private val padding = ceil(blur + abs(offset)).toInt()
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.argb(((if (dark) style.darkAlpha else style.lightAlpha) * 255).roundToInt(), 0, 0, 0)
        maskFilter = BlurMaskFilter(blur, BlurMaskFilter.Blur.NORMAL)
    }
    private var shadow: Bitmap? = null

    init {
        cornerRadius = radius
    }

    override fun onBoundsChange(bounds: Rect) {
        super.onBoundsChange(bounds)
        if (bounds.isEmpty) {
            shadow = null
            return
        }
        val width = bounds.width() + 2 * padding
        val height = bounds.height() + 2 * padding
        if (shadow?.width == width && shadow?.height == height) return
        shadow = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).apply {
            density = Bitmap.DENSITY_NONE
            Canvas(this).drawRoundRect(
                padding.toFloat(), padding + offset,
                padding.toFloat() + bounds.width(), padding + offset + bounds.height(),
                radius, radius, paint,
            )
        }
    }

    override fun draw(canvas: Canvas) {
        shadow?.let { canvas.drawBitmap(it, (bounds.left - padding).toFloat(), (bounds.top - padding).toFloat(), null) }
        super.draw(canvas)
    }
}

/** One button: its picture over its name. */
private class ChoiceButton(
    context: Context,
    choice: TiltMenu.Choice,
    private val colors: AssistColors,
    style: SurfaceStyle,
    iconSize: Int,
    private val animate: Boolean,
) : LinearLayout(context) {
    private val face = RaisedSurface(context, style, colors.dark)

    /** Whether the phone is tilted toward it. */
    var lit = false
        set(value) {
            field = value
            filled = 0f
            paint()
            settle()
        }

    /**
     * How much of the ring around it is drawn. It opens when the ring is full.
     * Without animations the ring grows a quarter at a time.
     */
    var filled = 0f
        set(value) {
            val next = if (animate) value else floor(value * 4f) / 4f
            if (field == next) return
            field = next
            invalidate()
        }

    private val corner = style.radius * resources.displayMetrics.density
    private val edge = PathMeasure()
    private val ring = Path()
    private val ringPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = colors.accent
        this.style = Paint.Style.STROKE
        strokeWidth = context.dp(4f).toFloat()
    }

    init {
        orientation = VERTICAL
        gravity = Gravity.CENTER
        isClickable = true
        isFocusable = true
        contentDescription = choice.label
        background = face
        val padding = context.dp(4f)
        setPadding(padding, 0, padding, 0)
        addView(PictureView(context, choice, colors.dark), LayoutParams(iconSize, iconSize))
        addView(
            TextView(context).apply {
                text = choice.name
                gravity = Gravity.CENTER
                maxLines = 2
                ellipsize = TextUtils.TruncateAt.END
                setTextColor(colors.text)
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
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
            context.dp(if (lit) 2f else 1f).coerceAtLeast(1),
            if (lit) mixed(colors.accent, colors.surface, 0.5f) else colors.line,
        )
    }

    /** The way round its edge, clockwise from the middle of its top. */
    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        super.onSizeChanged(width, height, oldWidth, oldHeight)
        val inset = ringPaint.strokeWidth / 2
        val (right, bottom) = width - inset to height - inset
        val turn = 2 * (corner - inset).coerceAtLeast(0f)
        val path = Path().apply {
            moveTo(width / 2f, inset)
            arcTo(right - turn, inset, right, inset + turn, -90f, 90f, false)
            arcTo(right - turn, bottom - turn, right, bottom, 0f, 90f, false)
            arcTo(inset, bottom - turn, inset + turn, bottom, 90f, 90f, false)
            arcTo(inset, inset, inset + turn, inset + turn, 180f, 90f, false)
            close()
        }
        edge.setPath(path, false)
    }

    override fun dispatchDraw(canvas: Canvas) {
        super.dispatchDraw(canvas)
        if (filled <= 0f) return
        ring.reset()
        edge.getSegment(0f, edge.length * filled, ring, true)
        canvas.drawPath(ring, ringPaint)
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
