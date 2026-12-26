package dev.kofler.zenosyne.back

import android.app.Activity
import android.app.Application
import android.content.Context
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import org.json.JSONObject

/**
 * Gives Back, the swipe or the button, to the page while it has something to
 * undo. The rest of the time Android does what it always does, which is to
 * leave the app.
 *
 * `dioxus/src/back.rs` calls [run] with a JSON request each time that changes,
 * and [nativeBack] tells it of a press. Everything else here is only touched
 * on the main thread.
 */
object Back {
    private var on = false
    private var callback: OnBackPressedCallback? = null

    @JvmStatic
    fun run(context: Context, request: String): String {
        val result = JSONObject()
        try {
            val wanted = JSONObject(request).getBoolean("on")
            val activity = context as ComponentActivity
            activity.runOnUiThread {
                on = wanted
                callback?.isEnabled = wanted
                if (callback == null) {
                    listen(activity)
                    listenAgain(activity)
                }
            }
        } catch (error: Exception) {
            result.put("error", error.message ?: error.toString())
        }
        return result.toString()
    }

    private fun listen(activity: ComponentActivity) {
        callback = object : OnBackPressedCallback(on) {
            override fun handleOnBackPressed() = nativeBack()
        }.also { activity.onBackPressedDispatcher.addCallback(it) }
    }

    /** Android may replace the activity, and a new one knows of no callbacks. */
    private fun listenAgain(first: ComponentActivity) {
        val main = first.javaClass
        first.application.registerActivityLifecycleCallbacks(
            object : Application.ActivityLifecycleCallbacks {
                override fun onActivityCreated(activity: Activity, state: Bundle?) {
                    if (activity is ComponentActivity && activity.javaClass == main) {
                        listen(activity)
                    }
                }

                override fun onActivityStarted(activity: Activity) = Unit
                override fun onActivityResumed(activity: Activity) = Unit
                override fun onActivityPaused(activity: Activity) = Unit
                override fun onActivityStopped(activity: Activity) = Unit
                override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) = Unit
                override fun onActivityDestroyed(activity: Activity) = Unit
            },
        )
    }

    private external fun nativeBack()
}
