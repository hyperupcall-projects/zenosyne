package dev.kofler.zenosyne.screentime

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import dev.kofler.zenosyne.NotificationIds
import dev.kofler.zenosyne.R

/** The screen-time notifications: limit warnings, nudges and focus sessions. */
internal object Alerts {
    const val LIMITS = "screen-time-limits"
    const val NUDGES = "screen-time-nudges"
    const val FOCUS = "screen-time-focus"

    private fun channels(context: Context) {
        if (Build.VERSION.SDK_INT < 26) return
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel(LIMITS, "Screen time limits", NotificationManager.IMPORTANCE_HIGH)
            .apply { description = "Warnings before a daily limit is reached, and when it is" })
        manager.createNotificationChannel(NotificationChannel(NUDGES, "Screen time nudges", NotificationManager.IMPORTANCE_HIGH)
            .apply { description = "A quick ping when use slips into autopilot" })
        manager.createNotificationChannel(NotificationChannel(FOCUS, "Focus sessions", NotificationManager.IMPORTANCE_LOW)
            .apply { description = "A running focus session, and when it ends" })
    }

    private fun open(context: Context): PendingIntent? {
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: return null
        launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return PendingIntent.getActivity(context, 0, launch, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }

    fun post(context: Context, channel: String, id: Int, title: String, text: String, ongoing: Boolean = false,
             actions: List<Notification.Action> = emptyList(), until: Long? = null) {
        channels(context)
        val manager = context.getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 24 && !manager.areNotificationsEnabled()) return
        @Suppress("DEPRECATION")
        val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(context, channel) else Notification.Builder(context)
        builder.setSmallIcon(R.drawable.zenosyne_reminder)
            .setContentTitle(title)
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setAutoCancel(!ongoing)
            .setOngoing(ongoing)
            .setCategory(if (ongoing) Notification.CATEGORY_PROGRESS else Notification.CATEGORY_REMINDER)
        open(context)?.let(builder::setContentIntent)
        if (until != null) {
            builder.setWhen(until).setUsesChronometer(true).setShowWhen(true)
            if (Build.VERSION.SDK_INT >= 24) builder.setChronometerCountDown(true)
        }
        actions.forEach(builder::addAction)
        runCatching { manager.notify(id, builder.build()) }
    }

    fun cancel(context: Context, id: Int) {
        context.getSystemService(NotificationManager::class.java).cancel(id)
    }

    fun action(context: Context, label: String, action: String, code: Int): Notification.Action {
        val intent = Intent(context, ScreenTimeReceiver::class.java).setAction(action)
        val pending = PendingIntent.getBroadcast(context, code, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        @Suppress("DEPRECATION")
        return Notification.Action.Builder(null, label, pending).build()
    }

    // Notification ids, kept with the app's others so none is shared.
    const val ID_FOCUS = NotificationIds.FOCUS
    const val ID_NUDGE = NotificationIds.NUDGE
}
