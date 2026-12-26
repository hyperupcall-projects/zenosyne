package dev.kofler.zenosyne.assist

import android.app.role.RoleManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import dev.kofler.zenosyne.widget.WidgetRefreshService
import org.json.JSONObject
import java.io.File

/**
 * Lets Zenosyne be the phone's digital assistant, so pressing and holding the
 * power button opens it. [AssistActivity] is what Android starts. It is
 * disabled until the user turns this on, so Zenosyne is only offered as an
 * assistant once they ask for it.
 *
 * `dioxus/src/assist.rs` calls [run] with a JSON request and reads back JSON.
 */
object Assist {
    /** Written when the activity hands over to the app, read and deleted by Rust. */
    const val PEEK_FILE = "assist-peek"

    /** The same for what was chosen from the power button's menu. */
    const val CHOICE_FILE = "assist-choice"

    private const val ROLE_ASSISTANT = "android.app.role.ASSISTANT"

    @JvmStatic
    fun run(context: Context, request: String): String {
        val result = JSONObject()
        try {
            when (JSONObject(request).optString("op")) {
                "status" -> Unit
                "enable" -> {
                    setEnabled(context, true)
                    // The lock screen shows the widget's snapshot, which is kept
                    // fresh by the widget's job, so it needs to run without a widget.
                    WidgetRefreshService.schedule(context)
                    openAssistantSettings(context)
                }
                "disable" -> {
                    setEnabled(context, false)
                    openAssistantSettings(context)
                }
                "open_settings" -> openAssistantSettings(context)
                else -> result.put("error", "Unknown request")
            }
            result.put("enabled", isEnabled(context))
            result.put("held", isAssistant(context))
            result.put("tilts", TiltMenu.sensor(context) != null)
        } catch (error: Exception) {
            result.put("error", error.message ?: error.toString())
        }
        return result.toString()
    }

    private fun component(context: Context) =
        ComponentName(context, AssistActivity::class.java)

    fun isEnabled(context: Context): Boolean =
        context.packageManager.getComponentEnabledSetting(component(context)) ==
            PackageManager.COMPONENT_ENABLED_STATE_ENABLED

    private fun setEnabled(context: Context, enabled: Boolean) {
        context.packageManager.setComponentEnabledSetting(
            component(context),
            if (enabled) {
                PackageManager.COMPONENT_ENABLED_STATE_ENABLED
            } else {
                PackageManager.COMPONENT_ENABLED_STATE_DISABLED
            },
            PackageManager.DONT_KILL_APP,
        )
    }

    /** Whether the user has picked Zenosyne as the digital assistant. */
    private fun isAssistant(context: Context): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            context.getSystemService(RoleManager::class.java)
                ?.isRoleHeld(ROLE_ASSISTANT) == true
        } else {
            // Not public before the assistant became a role, but readable.
            Settings.Secure.getString(context.contentResolver, "assistant")
                ?.startsWith(context.packageName + "/") == true
        }

    /**
     * Apps cannot make themselves the assistant, so this opens the page where
     * the user picks one. Its name and place differ between Android versions
     * and manufacturers, hence the fallbacks.
     */
    private fun openAssistantSettings(context: Context) {
        val candidates = listOf(
            Intent(Settings.ACTION_VOICE_INPUT_SETTINGS),
            Intent(Settings.ACTION_MANAGE_DEFAULT_APPS_SETTINGS),
            Intent(Settings.ACTION_SETTINGS),
        )
        for (intent in candidates) {
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            if (runCatching { context.startActivity(intent) }.isSuccess) return
        }
    }

    /**
     * Starts the app, as a quick look if [peek], or at what was chosen from the
     * power button's menu.
     */
    fun openApp(context: Context, peek: Boolean, choice: String? = null) {
        if (choice != null) runCatching { tellChoice(context, choice) }
        val file = File(context.filesDir, PEEK_FILE)
        if (peek) {
            runCatching { file.writeText(System.currentTimeMillis().toString()) }
        } else {
            file.delete()
        }
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName)
            ?: return
        // The launcher's own intent, so this resumes the task the app is in.
        launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(launch)
    }

    private fun tellChoice(context: Context, choice: String) {
        val request = JSONObject().put("choice", choice).put("at", System.currentTimeMillis())
        val pending = File(context.filesDir, "$CHOICE_FILE.pending")
        pending.writeText(request.toString())
        // Publish only after writing the whole file for the Rust reader.
        check(pending.renameTo(File(context.filesDir, CHOICE_FILE)))
        try {
            nativeChosen()
        } catch (_: UnsatisfiedLinkError) {
            // The app has not started yet, and looks for the file when it does.
        }
    }

    /** Tells the app that is already running to look at once. */
    private external fun nativeChosen()
}
