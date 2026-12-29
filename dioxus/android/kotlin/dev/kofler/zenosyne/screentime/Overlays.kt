package dev.kofler.zenosyne.screentime

import android.accessibilityservice.AccessibilityService
import android.animation.ValueAnimator
import android.content.Context
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.animation.AccelerateDecelerateInterpolator
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import dev.kofler.zenosyne.Fonts

/** A button on a full-screen overlay. */
internal data class OverlayAction(val label: String, val primary: Boolean = false, val run: () -> Unit)

/**
 * What the service draws over other apps. Accessibility overlays need no
 * "draw over other apps" permission and sit above the app being used.
 */
internal class Overlays(private val service: AccessibilityService) {
    private val windows = service.getSystemService(WindowManager::class.java)
    private val handler = Handler(Looper.getMainLooper())
    private var full: View? = null
    /** What the full-screen overlay is showing, so it is not rebuilt every tick. */
    var fullKey: String? = null
        private set
    private var pill: TextView? = null
    private var pillTop = true
    private var toast: View? = null
    private val ticking = mutableListOf<Runnable>()

    private val dark get() = service.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK ==
        Configuration.UI_MODE_NIGHT_YES
    private val surfaceColor get() = if (dark) 0xFF15171C.toInt() else 0xFFF7F7FA.toInt()
    private val cardColor get() = if (dark) 0xFF23262E.toInt() else Color.WHITE
    private val ink get() = if (dark) 0xFFF2F2F5.toInt() else 0xFF15171C.toInt()
    private val muted get() = if (dark) 0xFFA2A6B0.toInt() else 0xFF5D6270.toInt()
    private val accent get() = if (dark) 0xFF5CC8E6.toInt() else 0xFF0E6E8C.toInt()
    private val onAccent get() = if (dark) 0xFF0B1A20.toInt() else Color.WHITE

    val showingFull get() = full != null

    private fun dp(value: Float) =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, value, service.resources.displayMetrics).toInt()

    private fun text(value: String, size: Float, weight: Int = 400, color: Int = ink) = TextView(service).apply {
        text = value
        setTextColor(color)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
        typeface = Fonts.sans(service, weight)
        gravity = Gravity.CENTER
    }

    private fun button(action: OverlayAction) = Button(service).apply {
        text = action.label
        isAllCaps = false
        typeface = Fonts.sans(service, 600)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
        setTextColor(if (action.primary) onAccent else ink)
        background = GradientDrawable().apply {
            cornerRadius = dp(RADIUS_CONTROL).toFloat()
            setColor(if (action.primary) accent else cardColor)
            if (!action.primary) setStroke(dp(1f), if (dark) 0x33FFFFFF else 0x22000000)
        }
        stateListAnimator = null
        minHeight = dp(52f)
        setPadding(dp(20f), 0, dp(20f), 0)
        setOnClickListener { action.run() }
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            .apply { topMargin = dp(10f) }
    }

    private fun fullParams() = WindowManager.LayoutParams(
        WindowManager.LayoutParams.MATCH_PARENT,
        WindowManager.LayoutParams.MATCH_PARENT,
        WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
        WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
            WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
        PixelFormat.TRANSLUCENT,
    )

    private fun column() = LinearLayout(service).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.CENTER_HORIZONTAL
        setPadding(dp(28f), dp(24f), dp(28f), dp(24f))
    }

    private fun place(key: String, content: View) {
        hideFull()
        val frame = FrameLayout(service).apply {
            setBackgroundColor(surfaceColor)
            isClickable = true
            addView(content, FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER,
            ))
        }
        runCatching { windows.addView(frame, fullParams()) }.onSuccess {
            full = frame
            fullKey = key
        }.onFailure { android.util.Log.w("ZenosyneScreenTime", "Could not cover the screen", it) }
    }

    fun hideFull() {
        ticking.forEach(handler::removeCallbacks)
        ticking.clear()
        full?.let { view -> runCatching { windows.removeView(view) } }
        full = null
        fullKey = null
    }

    private fun every(ms: Long, step: () -> Boolean) {
        val runnable = object : Runnable {
            override fun run() {
                if (step()) handler.postDelayed(this, ms) else ticking.remove(this)
            }
        }
        ticking.add(runnable)
        handler.post(runnable)
    }

    /** The screen over a blocked app or site. */
    fun showBlock(key: String, title: String, detail: String, note: String?, actions: List<OverlayAction>) {
        if (fullKey == key) return
        val content = column().apply {
            addView(text("⏳", 44f).apply { setPadding(0, 0, 0, dp(8f)) })
            addView(text(title, 24f, 650))
            addView(text(detail, 16f, color = muted).apply { setPadding(0, dp(10f), 0, 0) })
            if (note != null) addView(text(note, 15f, 500, accent).apply { setPadding(0, dp(14f), 0, 0) })
            addView(View(service), LinearLayout.LayoutParams(1, dp(24f)))
            actions.forEach { addView(button(it)) }
        }
        place(key, content)
    }

    /** Sip and Stretch: a countdown over the app until the break is over. */
    fun showBreak(until: Long, skippable: Boolean, onSkip: () -> Unit, onDone: () -> Unit) {
        if (fullKey == "break") return
        val clock = text("", 48f, 300)
        val skip = button(OverlayAction("Skip break") { onSkip() }).apply { visibility = View.INVISIBLE }
        val content = column().apply {
            addView(text("💧", 44f))
            addView(text("Sip and stretch", 26f, 650).apply { setPadding(0, dp(8f), 0, 0) })
            addView(text("Your apps are paused for a moment. Drink some water, stand up, roll your shoulders and look at something far away.", 16f, color = muted).apply { setPadding(0, dp(10f), 0, dp(18f)) })
            addView(clock)
            if (skippable) addView(skip)
        }
        place("break", content)
        val started = System.currentTimeMillis()
        every(250) {
            val left = until - System.currentTimeMillis()
            if (left <= 0) {
                onDone()
                return@every false
            }
            val seconds = (left + 999) / 1000
            clock.text = "${seconds / 60}:${(seconds % 60).toString().padStart(2, '0')}"
            if (skippable && System.currentTimeMillis() - started > 10_000) skip.visibility = View.VISIBLE
            true
        }
    }

    /**
     * Urge surfing: a wave to breathe with, rising and falling, while the
     * craving does the same. [onDone] is called when it has passed.
     */
    fun showUrge(seconds: Int, appLabel: String?, onDone: () -> Unit, onLeave: () -> Unit) {
        if (fullKey == "urge") return
        val size = dp(180f)
        val wave = View(service).apply {
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(accent)
                alpha = 70
            }
        }
        val breath = text("Breathe in", 20f, 600)
        val prompt = text(PROMPTS[0], 16f, color = muted).apply { setPadding(0, dp(18f), 0, dp(8f)) }
        val left = text("", 15f, 500, muted)
        val finish = LinearLayout(service).apply { orientation = LinearLayout.VERTICAL; visibility = View.GONE }
        val content = column().apply {
            addView(text("Ride the urge", 26f, 650))
            addView(text(appLabel?.let { "The pull towards $it will rise, peak and pass." } ?: "A craving rises, peaks and passes, like a wave.", 16f, color = muted).apply { setPadding(0, dp(8f), 0, dp(24f)) })
            addView(FrameLayout(service).apply {
                addView(wave, FrameLayout.LayoutParams(size, size, Gravity.CENTER))
                addView(breath, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER))
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, size + dp(20f)))
            addView(prompt)
            addView(left)
            addView(finish)
            addView(button(OverlayAction("Stop") { onLeave() }))
        }
        place("urge", content)
        // In for four seconds, out for six.
        val animator = ValueAnimator.ofFloat(0.55f, 1f).apply {
            duration = 4_000
            repeatMode = ValueAnimator.REVERSE
            repeatCount = ValueAnimator.INFINITE
            interpolator = AccelerateDecelerateInterpolator()
            addUpdateListener {
                val scale = it.animatedValue as Float
                wave.scaleX = scale
                wave.scaleY = scale
            }
            addListener(object : android.animation.AnimatorListenerAdapter() {
                override fun onAnimationRepeat(animation: android.animation.Animator) {
                    val rising = breath.text == "Breathe out"
                    breath.text = if (rising) "Breathe in" else "Breathe out"
                    animation.duration = if (rising) 4_000 else 6_000
                }
            })
        }
        animator.start()
        val started = System.currentTimeMillis()
        val total = seconds * 1000L
        every(500) {
            if (fullKey != "urge") {
                animator.cancel()
                return@every false
            }
            val elapsed = System.currentTimeMillis() - started
            prompt.text = PROMPTS[((elapsed * PROMPTS.size) / total).toInt().coerceIn(0, PROMPTS.size - 1)]
            if (elapsed >= total) {
                animator.cancel()
                breath.text = "🌊"
                left.text = ""
                prompt.text = "You rode it out. The urge has passed its peak."
                onDone()
                return@every false
            }
            left.text = secondsLabel(total - elapsed) + " left"
            true
        }
    }

    /** A breath before an app opens, then a choice to open it or not. */
    fun showPause(appLabel: String, seconds: Int, opens: Int, onOpen: () -> Unit, onLeave: () -> Unit) {
        if (fullKey == "pause") return
        val count = text("", 56f, 300)
        val choices = LinearLayout(service).apply { orientation = LinearLayout.VERTICAL; visibility = View.INVISIBLE }
        choices.addView(button(OverlayAction("Not now", primary = true) { onLeave() }))
        choices.addView(button(OverlayAction("Open $appLabel") { onOpen() }))
        val content = column().apply {
            addView(text("Take a breath", 26f, 650))
            addView(text(
                if (opens > 0) "You've opened $appLabel $opens ${if (opens == 1) "time" else "times"} today. Do you still want to?"
                else "Is opening $appLabel what you want right now?",
                16f, color = muted,
            ).apply { setPadding(0, dp(10f), 0, dp(18f)) })
            addView(count)
            addView(choices)
        }
        place("pause", content)
        val until = System.currentTimeMillis() + seconds * 1000L
        every(200) {
            val left = until - System.currentTimeMillis()
            if (left <= 0) {
                count.text = "✓"
                choices.visibility = View.VISIBLE
                false
            } else {
                count.text = ((left + 999) / 1000).toString()
                true
            }
        }
    }

    /** A small note over the app, which lets touches through. */
    fun setPill(value: String?, top: Boolean) {
        if (value == null) {
            pill?.let { view -> runCatching { windows.removeView(view) } }
            pill = null
            return
        }
        val existing = pill
        if (existing != null && pillTop == top) {
            if (existing.text != value) existing.text = value
            return
        }
        setPill(null, top)
        val view = text(value, 13f, 550, Color.WHITE).apply {
            background = GradientDrawable().apply {
                cornerRadius = dp(RADIUS_CONTROL).toFloat()
                setColor(0xD9202329.toInt())
            }
            setPadding(dp(14f), dp(7f), dp(14f), dp(7f))
            maxWidth = service.resources.displayMetrics.widthPixels - dp(48f)
        }
        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = (if (top) Gravity.TOP else Gravity.BOTTOM) or Gravity.CENTER_HORIZONTAL
            y = dp(if (top) 36f else 96f)
        }
        runCatching { windows.addView(view, params) }.onSuccess {
            pill = view
            pillTop = top
        }
    }

    /** A short message that goes away on its own. */
    fun toast(value: String) {
        toast?.let { view -> runCatching { windows.removeView(view) } }
        val view = text(value, 15f, 600, Color.WHITE).apply {
            background = GradientDrawable().apply {
                cornerRadius = dp(RADIUS_CARD).toFloat()
                setColor(0xE6202329.toInt())
            }
            setPadding(dp(18f), dp(12f), dp(18f), dp(12f))
        }
        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE,
            PixelFormat.TRANSLUCENT,
        ).apply { gravity = Gravity.CENTER }
        runCatching { windows.addView(view, params) }.onSuccess {
            toast = view
            handler.postDelayed({
                if (toast === view) {
                    runCatching { windows.removeView(view) }
                    toast = null
                }
            }, 2_500)
        }
    }

    fun hideAll() {
        hideFull()
        setPill(null, pillTop)
        toast?.let { view -> runCatching { windows.removeView(view) } }
        toast = null
    }

    companion object {
        // The apps' own corners, from `core/src/theme/mod.rs`.
        private const val RADIUS_CARD = 8f
        private const val RADIUS_CONTROL = 6f

        private val PROMPTS = listOf(
            "Notice the urge. Where do you feel it in your body?",
            "Don't fight it. Let it rise, like a wave.",
            "Keep breathing. It is at its strongest now.",
            "Feel it begin to fall away.",
            "Almost there. Let it settle.",
        )
    }
}

internal fun Context.dark(): Boolean =
    resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
