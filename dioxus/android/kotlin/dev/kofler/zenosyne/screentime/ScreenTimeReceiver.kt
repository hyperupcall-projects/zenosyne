package dev.kofler.zenosyne.screentime

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import dev.kofler.zenosyne.AppLog

/**
 * Messages from the app (a new plan, a report wanted, a focus session),
 * alarms from [Background], the widgets' buttons and the system events that
 * clear alarms.
 */
class ScreenTimeReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val pending = goAsync()
        Thread {
            try {
                Store.init(context)
                when (intent.action) {
                    SYNC -> {
                        Store.reloadPlan(context)
                        Background.reconcile(context)
                    }
                    REPORT -> Report.write(context)
                    FOCUS_START -> Background.startFocus(
                        context, intent.getStringExtra("minutes")?.toIntOrNull() ?: Store.rules.focus.minutes,
                    )
                    FOCUS_STOP -> Background.stopFocus(context)
                    RELEASE -> {
                        Suspender.releaseAll(context)
                        Report.write(context)
                    }
                    GRANT_SECURE -> {
                        Suspender.grantSecureSettings(context)
                        Report.write(context)
                    }
                    else -> Background.reconcile(context)
                }
                ScreenTimeService.instance?.let { service -> service.post { service.refresh() } }
            } catch (error: Exception) {
                AppLog.e(context, "ZenosyneScreenTime", "Could not handle ${intent.action}", error)
            } finally {
                pending.finish()
            }
        }.start()
    }

    companion object {
        const val SYNC = "dev.kofler.zenosyne.screentime.SYNC"
        const val REPORT = "dev.kofler.zenosyne.screentime.REPORT"
        const val TICK = "dev.kofler.zenosyne.screentime.TICK"
        const val FOCUS_START = "dev.kofler.zenosyne.screentime.FOCUS_START"
        const val FOCUS_STOP = "dev.kofler.zenosyne.screentime.FOCUS_STOP"
        const val RELEASE = "dev.kofler.zenosyne.screentime.RELEASE"
        const val GRANT_SECURE = "dev.kofler.zenosyne.screentime.GRANT_SECURE"
    }
}
