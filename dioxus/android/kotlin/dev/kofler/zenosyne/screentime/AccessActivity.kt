package dev.kofler.zenosyne.screentime

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import rikka.shizuku.Shizuku

/**
 * Opens the system page that grants what screen time needs, named by the
 * `open` extra, and writes a fresh report once back so the app sees it.
 */
class AccessActivity : Activity() {
    private var resumes = 0
    private var finished = false
    private val permissionListener = Shizuku.OnRequestPermissionResultListener { _, _ -> done() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val intent = when (intent.getStringExtra("open")) {
            "usage" -> Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS)
            "accessibility" -> Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS).also {
                // Highlights this app's service on the settings page where Android supports it.
                val component = ComponentName(this, ScreenTimeService::class.java).flattenToString()
                it.putExtra(":settings:fragment_args_key", component)
                it.putExtra(":settings:show_fragment_args", Bundle().apply { putString(":settings:fragment_args_key", component) })
            }
            "listener" -> if (Build.VERSION.SDK_INT >= 30) {
                Intent(Settings.ACTION_NOTIFICATION_LISTENER_DETAIL_SETTINGS)
                    .putExtra(Settings.EXTRA_NOTIFICATION_LISTENER_COMPONENT_NAME,
                        ComponentName(this, HeldNotifications::class.java).flattenToString())
            } else Intent("android.settings.ACTION_NOTIFICATION_LISTENER_SETTINGS")
            "dnd" -> Intent(Settings.ACTION_NOTIFICATION_POLICY_ACCESS_SETTINGS)
            "notifications" -> if (Build.VERSION.SDK_INT >= 26) {
                Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
            } else app()
            "alarms" -> if (Build.VERSION.SDK_INT >= 31) {
                Intent(Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM, Uri.parse("package:$packageName"))
            } else app()
            "shizuku" -> {
                if (askShizuku()) return
                packageManager.getLaunchIntentForPackage(Suspender.SHIZUKU_PACKAGE)
                    ?: Intent(Intent.ACTION_VIEW, Uri.parse("https://shizuku.rikka.app/download/"))
            }
            else -> null
        }
        if (intent == null) {
            done()
            return
        }
        try {
            startActivity(intent)
        } catch (_: ActivityNotFoundException) {
            runCatching { startActivity(app()) }
        }
    }

    private fun app() = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName"))

    private fun askShizuku(): Boolean {
        if (Suspender.state(this) != "denied") return false
        Shizuku.addRequestPermissionResultListener(permissionListener)
        return Suspender.requestPermission()
    }

    override fun onResume() {
        super.onResume()
        // The first resume is before the settings page shows; the next is coming back.
        if (++resumes > 1) done()
    }

    private fun done() {
        if (finished) return
        finished = true
        runCatching { Shizuku.removeRequestPermissionResultListener(permissionListener) }
        sendBroadcast(Intent(this, ScreenTimeReceiver::class.java).setAction(ScreenTimeReceiver.REPORT))
        finish()
    }
}
