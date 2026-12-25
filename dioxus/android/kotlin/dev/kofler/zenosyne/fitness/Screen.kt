package dev.kofler.zenosyne.fitness

import android.app.Activity
import android.os.Build
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.view.WindowManager
import android.webkit.WebView

/** What the recording page changes about the app's window while it is open. */
internal object Screen {
    private var original: Window.Callback? = null

    /** Shows the page over the lock screen if [lock], and lets the volume buttons zoom the map if [volume]. */
    fun set(activity: Activity, lock: Boolean, volume: Boolean) = activity.runOnUiThread {
        if (Build.VERSION.SDK_INT >= 27) activity.setShowWhenLocked(lock)
        else @Suppress("DEPRECATION") activity.window.run {
            if (lock) addFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED)
            else clearFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED)
        }
        val window = activity.window
        val before = original
        if (volume && before == null) {
            original = window.callback
            window.callback = Zoom(window.callback) { window.decorView }
        } else if (!volume && before != null) {
            window.callback = before
            original = null
        }
    }

    private class Zoom(callback: Window.Callback, private val view: () -> View) : Window.Callback by callback {
        private val wrapped = callback
        override fun dispatchKeyEvent(event: KeyEvent): Boolean {
            val step = when (event.keyCode) {
                KeyEvent.KEYCODE_VOLUME_UP -> 1
                KeyEvent.KEYCODE_VOLUME_DOWN -> -1
                else -> return wrapped.dispatchKeyEvent(event)
            }
            if (event.action == KeyEvent.ACTION_DOWN)
                web(view())?.evaluateJavascript("window.__fitnessMap?.zoomBy($step)", null)
            return true
        }

        private fun web(view: View): WebView? = when (view) {
            is WebView -> view
            is ViewGroup -> (0 until view.childCount).firstNotNullOfOrNull { web(view.getChildAt(it)) }
            else -> null
        }
    }
}
