package dev.kofler.zenosyne.sleepalarms

import android.app.Activity
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import android.widget.Button
import android.widget.TextView
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import dev.kofler.zenosyne.R

/**
 * The full-screen alarm. It is left out of Recents, so once it is gone the
 * notification and the app's ringing banner are the only ways back to it.
 * Back therefore leaves it in place while the alarm rings, rather than letting
 * a stray edge swipe hide the Dismiss button with the sound still playing.
 */
class SleepAlarmActivity : Activity() {
    private val closeOnAlarmEnd: () -> Unit = { finish() }
    private var backCallback: Any? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.sleep_alarm)
        findViewById<Button>(R.id.dismiss_sleep_alarm).setOnClickListener { button ->
            button.isEnabled = false
            SleepAlarmService.stop(this)
        }
        if (Build.VERSION.SDK_INT >= 33) {
            val callback = OnBackInvokedCallback { pointToDismiss() }
            onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, callback)
            backCallback = callback
        }
    }

    override fun onStart() {
        super.onStart()
        if (!SleepAlarmService.watchForAlarmEnd(closeOnAlarmEnd)) {
            finish()
            return
        }
        if (SleepAlarmService.testing()) findViewById<TextView>(R.id.sleep_alarm_hint).setText(R.string.sleep_alarm_test_hint)
        if (Build.VERSION.SDK_INT >= 27) {
            setShowWhenLocked(true)
            setTurnScreenOn(true)
        } else {
            @Suppress("DEPRECATION")
            window.addFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or
                WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON)
        }
    }

    override fun onStop() {
        SleepAlarmService.unwatchForAlarmEnd(closeOnAlarmEnd)
        super.onStop()
    }

    override fun onDestroy() {
        if (Build.VERSION.SDK_INT >= 33) {
            (backCallback as? OnBackInvokedCallback)?.let(onBackInvokedDispatcher::unregisterOnBackInvokedCallback)
        }
        super.onDestroy()
    }

    @Deprecated("Still how Back arrives before Android 13")
    override fun onBackPressed() = pointToDismiss()

    /** Back does not silence the alarm, so say what does. */
    private fun pointToDismiss() {
        val hint = findViewById<TextView>(R.id.sleep_alarm_hint)
        hint.setText(R.string.sleep_alarm_back_hint)
        hint.announceForAccessibility(hint.text)
        findViewById<Button>(R.id.dismiss_sleep_alarm).requestFocus()
    }
}
