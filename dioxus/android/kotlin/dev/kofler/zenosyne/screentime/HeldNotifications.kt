package dev.kofler.zenosyne.screentime

import android.app.Notification
import android.os.Build
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import dev.kofler.zenosyne.AppLog

/**
 * Scheduled notifications: while holding, a notification from a held app is
 * snoozed until the next delivery time, when Android posts it again, whole,
 * with its actions, together with the others held. Calls, alarms, media and
 * anything ongoing always come through.
 */
class HeldNotifications : NotificationListenerService() {
    override fun onListenerConnected() {
        Store.init(this)
    }

    override fun onNotificationPosted(notification: StatusBarNotification) {
        if (Build.VERSION.SDK_INT < 26) return
        try {
            hold(notification)
        } catch (error: Exception) {
            AppLog.w(this, TAG, "Could not hold a notification", error)
        }
    }

    private fun hold(sbn: StatusBarNotification) {
        Store.reloadPlan(this)
        val rules = Store.rules
        val schedule = rules.held
        val now = System.currentTimeMillis()
        val pkg = sbn.packageName
        if (!Deliveries.holding(schedule, rules, now) || !Deliveries.holds(schedule, pkg)) return
        if (pkg == packageName || Usage.essential(this, pkg) || !holdable(sbn.notification) || sbn.isOngoing) return
        // One coming back from being held is let through.
        val returning = Store.read { state -> state.held.any { it.key == sbn.key && it.release <= now + 90_000 } }
        if (returning) {
            Store.edit { state -> state.held.removeAll { it.key == sbn.key } }
            return
        }
        val release = Deliveries.releaseAt(schedule, rules, now) ?: return
        if (release - now < 60_000) return
        snoozeNotification(sbn.key, release - now)
        val extras = sbn.notification.extras
        val title = extras.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty()
        Store.edit { state ->
            state.held.removeAll { it.key == sbn.key }
            state.held.add(HeldEntry(sbn.key, pkg, title, now, release))
            while (state.held.size > 300) state.held.removeAt(0)
            state.day(Store.today()).held++
        }
        Store.save(this, 30_000)
    }

    private fun holdable(notification: Notification): Boolean {
        if (notification.flags and (Notification.FLAG_FOREGROUND_SERVICE or Notification.FLAG_ONGOING_EVENT) != 0) return false
        if (notification.flags and Notification.FLAG_GROUP_SUMMARY != 0) return true
        return notification.category !in PASS
    }

    companion object {
        private const val TAG = "ZenosyneScreenTime"
        private val PASS = setOf(
            Notification.CATEGORY_CALL, Notification.CATEGORY_ALARM, Notification.CATEGORY_NAVIGATION,
            Notification.CATEGORY_TRANSPORT, Notification.CATEGORY_STOPWATCH, Notification.CATEGORY_PROGRESS,
            Notification.CATEGORY_SYSTEM, Notification.CATEGORY_SERVICE,
        )
    }
}
