package dev.kofler.zenosyne.screentime

import android.content.Context
import android.content.pm.PackageManager
import dev.kofler.zenosyne.AppLog
import rikka.shizuku.Shizuku
import java.util.concurrent.TimeUnit

/**
 * Pauses blocked apps the way Android's own "pause app" does: suspended, an
 * app's icon turns gray and it will not open, even while this app is closed.
 * Only the shell user may suspend other apps, so this goes through Shizuku,
 * which runs commands as the shell. Without it blocking still works, through
 * the accessibility service.
 */
internal object Suspender {
    private const val TAG = "ZenosyneScreenTime"
    const val SHIZUKU_PACKAGE = "moe.shizuku.privileged.api"
    const val REQUEST_CODE = 7310

    /** missing, stopped, denied or ready, as the report names them. */
    fun state(context: Context): String {
        val installed = runCatching { context.packageManager.getPackageInfo(SHIZUKU_PACKAGE, 0) }.isSuccess
        val running = runCatching { Shizuku.pingBinder() }.getOrDefault(false)
        return when {
            running && granted() -> "ready"
            running -> "denied"
            installed -> "stopped"
            else -> "missing"
        }
    }

    fun ready(): Boolean = runCatching { Shizuku.pingBinder() && granted() }.getOrDefault(false)

    private fun granted(): Boolean = runCatching {
        !Shizuku.isPreV11() && Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED
    }.getOrDefault(false)

    fun requestPermission(): Boolean = runCatching {
        if (Shizuku.pingBinder() && !granted() && !Shizuku.isPreV11()) {
            Shizuku.requestPermission(REQUEST_CODE)
            true
        } else false
    }.getOrDefault(false)

    /** Runs a shell command as the shell user. */
    private fun run(context: Context, vararg command: String): Boolean = try {
        // Shizuku keeps newProcess out of its public API in favour of user
        // services; a one-line `pm` command does not need one.
        val method = Shizuku::class.java.getDeclaredMethod(
            "newProcess", Array<String>::class.java, Array<String>::class.java, String::class.java,
        )
        method.isAccessible = true
        val process = method.invoke(null, arrayOf(*command), null, null) as Process
        val finished = process.waitFor(10, TimeUnit.SECONDS)
        val ok = finished && process.exitValue() == 0
        if (!ok) {
            val error = runCatching { process.errorStream.bufferedReader().readText() }.getOrDefault("")
            AppLog.w(context, TAG, "${command.joinToString(" ")} failed: $error")
        }
        ok
    } catch (error: Exception) {
        AppLog.w(context, TAG, "Could not run ${command.firstOrNull()} through Shizuku", error)
        false
    }

    private fun suspend(context: Context, pkg: String, on: Boolean): Boolean {
        if (!on) return run(context, "cmd", "package", "unsuspend", pkg)
        return run(context, "cmd", "package", "suspend", "--dialogMessage",
            "Paused by Zenosyne Screen time", pkg) || run(context, "cmd", "package", "suspend", pkg)
    }

    /** Suspends exactly [wanted] among the apps it may touch. Blocking; call off the main thread. */
    fun sync(context: Context, wanted: Set<String>) {
        val current = Store.read { HashSet(it.suspended) }
        if (current == wanted) return
        if (!ready()) return
        for (pkg in current - wanted) {
            if (suspend(context, pkg, false)) Store.edit { it.suspended.remove(pkg) }
        }
        for (pkg in wanted - current) {
            if (suspend(context, pkg, true)) Store.edit { it.suspended.add(pkg) }
        }
    }

    /** Lets every app this app paused open again. */
    fun releaseAll(context: Context) = sync(context, emptySet())

    /** Grants this app `WRITE_SECURE_SETTINGS`, for grayscale. */
    fun grantSecureSettings(context: Context): Boolean =
        ready() && run(context, "pm", "grant", context.packageName, "android.permission.WRITE_SECURE_SETTINGS")
}
