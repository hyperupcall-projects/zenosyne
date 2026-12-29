package dev.kofler.zenosyne.assist

import android.app.Activity
import android.app.KeyguardManager
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.Button
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import dev.kofler.zenosyne.Fonts
import dev.kofler.zenosyne.R
import dev.kofler.zenosyne.widget.DayRenderer
import dev.kofler.zenosyne.widget.WidgetDay
import dev.kofler.zenosyne.widget.WidgetSnapshot
import dev.kofler.zenosyne.widget.WidgetStyle
import java.util.Date

/**
 * What Android starts when the power button is held, once the user has made
 * Zenosyne the digital assistant (see [Assist]).
 *
 * First comes the menu that is chosen from by tilting the phone ([TiltMenu]),
 * unless it is off. Android never says whether the power button is still held,
 * so keeping the phone still is what goes on past the menu.
 *
 * Unlocked, that is to the app, which opens as a quick look that is easy to
 * dismiss. Locked, it is to today's schedule read-only, drawn from the same
 * snapshot and with the same renderer as the home-screen widget, so nothing
 * more than the widget already shows is visible without unlocking.
 */
class AssistActivity : Activity() {
    private var entering = true
    private var menuView: TiltMenuView? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        show()
    }

    /** The power button was held again with this still open. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        show()
    }

    override fun onEnterAnimationComplete() {
        super.onEnterAnimationComplete()
        entering = false
        menuView?.reveal()
    }

    private fun show() {
        val keyguard = getSystemService(KeyguardManager::class.java)
        val locked = keyguard?.isKeyguardLocked == true
        if (locked) showOverLockScreen()
        val still = {
            menuView = null
            if (locked) setContentView(lockedView()) else open(peek = true)
        }
        val menu = TiltMenu.load(this) ?: return still()
        val view = TiltMenuView(
            this,
            menu,
            AssistColors(this, WidgetSnapshot.load(this)),
            waitForWindow = entering,
            onChoose = { choice ->
                if (locked) unlockAndOpen(choice) else open(peek = false, choice)
            },
            onOpen = still,
            onDismiss = ::leave,
        )
        menuView = view
        setContentView(view)
    }

    private fun open(peek: Boolean, choice: String? = null) {
        Assist.openApp(this, peek, choice)
        leave()
    }

    private fun leave() {
        finish()
        @Suppress("DEPRECATION")
        overridePendingTransition(0, 0)
    }

    private fun showOverLockScreen() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            setShowWhenLocked(true)
            setTurnScreenOn(true)
        } else {
            @Suppress("DEPRECATION")
            window.addFlags(
                WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or
                    WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON,
            )
        }
    }

    private fun dp(value: Float): Int =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, value, resources.displayMetrics)
            .toInt()

    private fun lockedView(): View {
        val snapshot = WidgetSnapshot.load(this)
        val colors = AssistColors(this, snapshot)
        val day = snapshot.day
        val style = snapshot.style
        val metrics = resources.displayMetrics
        val margin = dp(12f)
        val padding = dp(12f)

        // Tapping around the card, like Back, dismisses it.
        val root = FrameLayout(this).apply {
            setBackgroundColor(0x99000000.toInt())
            setOnClickListener { finish() }
        }

        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(padding, padding, padding, padding)
            background = GradientDrawable().apply {
                setColor(colors.surface)
                cornerRadius = dp(20f).toFloat()
            }
            // Swallow taps so they do not reach the dismissing backdrop.
            isClickable = true
        }
        root.addView(
            card,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                (metrics.heightPixels * 0.75f).toInt(),
                Gravity.BOTTOM,
            ).apply { setMargins(margin, margin, margin, margin) },
        )

        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(4f), 0, dp(4f), dp(8f))
        }
        header.addView(
            TextView(this).apply {
                text = day?.heading ?: WidgetDay.heading(Date())
                setTextColor(colors.text)
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
                typeface = Fonts.sans(this@AssistActivity, 600)
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        if (day != null) {
            header.addView(
                TextView(this).apply {
                    text = "Updated ${day.updated}"
                    setTextColor(colors.muted)
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
                    typeface = Fonts.sans(this@AssistActivity)
                },
            )
        }
        card.addView(header)

        if (day == null || style == null) {
            card.addView(
                TextView(this).apply {
                    text = "Open Zenosyne once while unlocked to show today's schedule here."
                    setTextColor(colors.muted)
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                    typeface = Fonts.sans(this@AssistActivity)
                    gravity = Gravity.CENTER
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
            )
        } else {
            card.addView(
                schedule(day, style, metrics.widthPixels - 2 * (margin + padding)),
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
            )
        }

        card.addView(
            Button(this).apply {
                text = "Open Zenosyne"
                isAllCaps = false
                typeface = Fonts.sans(this@AssistActivity, 500)
                setTextColor(colors.onAccent)
                background = GradientDrawable().apply {
                    setColor(colors.accent)
                    cornerRadius = dp(12f).toFloat()
                }
                setOnClickListener { unlockAndOpen() }
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(48f)).apply {
                topMargin = dp(10f)
            },
        )
        return root
    }

    /** The widget's rows, stacked in a scroller that starts near the current hour. */
    private fun schedule(day: WidgetDay, style: WidgetStyle, widthPx: Int): View {
        val metrics = resources.displayMetrics
        val renderer = DayRenderer(
            day,
            style,
            widthPx.coerceAtLeast(1),
            metrics.density,
            resources.configuration.fontScale,
            Fonts.sans(this, 500),
            Fonts.sans(this),
        )
        val rows = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        val label = getString(R.string.day_widget_all_day)
        val scheduleRows = (0 until renderer.allDayCount).map { renderer.drawAllDayRow(it, label) } +
            (0 until 24).map { renderer.drawHour(it) }
        for (row in scheduleRows) {
            rows.addView(
                ImageView(this).apply {
                    setImageBitmap(row.bitmap)
                    scaleType = ImageView.ScaleType.FIT_START
                    adjustViewBounds = true
                },
                LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                ),
            )
        }
        val scroller = ScrollView(this).apply {
            isVerticalScrollBarEnabled = false
            setBackgroundColor(Color.TRANSPARENT)
            addView(rows)
        }
        // Leave an hour of context above the one that is happening now.
        val target = renderer.allDayCount + (renderer.scrollHour() - 1).coerceAtLeast(0)
        scroller.post {
            rows.getChildAt(target.coerceAtMost(rows.childCount - 1))?.let {
                scroller.scrollTo(0, it.top)
            }
        }
        return scroller
    }

    private fun unlockAndOpen(choice: String? = null) {
        val keyguard = getSystemService(KeyguardManager::class.java)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && keyguard != null) {
            keyguard.requestDismissKeyguard(
                this,
                object : KeyguardManager.KeyguardDismissCallback() {
                    override fun onDismissSucceeded() {
                        Assist.openApp(this@AssistActivity, peek = false, choice)
                        finish()
                    }

                    // Nothing is left of the menu to go back to.
                    override fun onDismissCancelled() {
                        if (choice != null) finish()
                    }
                },
            )
        } else {
            // Starting the app asks the system to unlock first.
            Assist.openApp(this, peek = false, choice)
            finish()
        }
    }
}

/** The widget palette, with the assistant's default colors until a style is published. */
internal class AssistColors(activity: Activity, snapshot: WidgetSnapshot) {
    private val colors = snapshot.style?.colors
    val dark = snapshot.dark ?: (activity.resources.configuration.uiMode and
        Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES)
    val surface = colors?.surface ?: if (dark) 0xFF15171E.toInt() else 0xFFFCFCFD.toInt()
    val text = colors?.text ?: if (dark) 0xFFE8EAF0.toInt() else 0xFF22252D.toInt()
    val muted = colors?.muted ?: if (dark) 0xFF8D93A3.toInt() else 0xFF6F7583.toInt()
    val line = colors?.line ?: if (dark) 0xFF2A2D37.toInt() else 0xFFE8E9ED.toInt()
    val accent = colors?.accent ?: if (dark) 0xFF7C9CF5.toInt() else 0xFF4F7BEF.toInt()
    val onAccent = colors?.onAccent ?: if (dark) 0xFF10131A.toInt() else Color.WHITE
}
