package dev.kofler.zenosyne.opening

import android.app.Activity
import android.content.Context
import android.os.Build
import android.util.TypedValue
import android.webkit.WebView
import org.json.JSONObject

/**
 * Gives the splash screen, the window and the empty WebView the background of
 * the page that is about to open in them, so that nothing flashes.
 *
 * `dioxus/src/opening.rs` calls [run] with the name of a style from
 * `res/values/page_colors.xml` whenever the theme changes. Without one, the
 * style in the manifest stays, which follows the phone's dark mode.
 */
object Opening {
    private const val STYLE = "style"

    private fun saved(context: Context) = context.getSharedPreferences("opening", Context.MODE_PRIVATE)

    private fun find(context: Context, style: String?): Int =
        if (style == null) 0 else context.resources.getIdentifier(style, "style", context.packageName)

    /** Call before the activity is created, which is when it reads its style. */
    fun dress(activity: Activity) {
        val style = runCatching { find(activity, saved(activity).getString(STYLE, null)) }.getOrDefault(0)
        if (style != 0) activity.setTheme(style)
    }

    /** A WebView is white until its page is drawn. */
    fun dress(view: WebView) {
        val background = TypedValue()
        if (view.context.theme.resolveAttribute(android.R.attr.windowBackground, background, true) &&
            background.type in TypedValue.TYPE_FIRST_COLOR_INT..TypedValue.TYPE_LAST_COLOR_INT
        ) {
            view.setBackgroundColor(background.data)
        }
    }

    @JvmStatic
    fun run(context: Context, request: String): String {
        val result = JSONObject()
        try {
            val name = JSONObject(request).getString(STYLE)
            val style = find(context, name)
            check(style != 0) { "There is no style $name" }
            if (saved(context).getString(STYLE, null) != name) {
                saved(context).edit().putString(STYLE, name).commit()
            }
            // Android draws the splash screen before the app runs, and keeps
            // this for the next time. Before Android 12 it only knows the
            // style in the manifest.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && context is Activity) {
                context.runOnUiThread { context.splashScreen.setSplashScreenTheme(style) }
            }
        } catch (error: Exception) {
            result.put("error", error.message ?: error.toString())
        }
        return result.toString()
    }
}
