package dev.kofler.zenosyne.fitness

import android.app.ActivityManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import dev.kofler.zenosyne.NotificationIds
import dev.kofler.zenosyne.R
import dev.kofler.zenosyne.shortcuts.ShortcutActivity

/** The Fitness Tracker's notifications. */
internal object Notices {
    private const val RECORDING = "fitness-recording"
    private const val STEPS = "fitness-steps"
    private const val DONE = "fitness-done"

    fun ensureChannels(context: Context) {
        if (Build.VERSION.SDK_INT < 26) return
        context.getSystemService(NotificationManager::class.java).createNotificationChannels(listOf(
            NotificationChannel(RECORDING, "Workout recording", NotificationManager.IMPORTANCE_LOW)
                .apply { description = "How the workout being recorded goes" },
            NotificationChannel(STEPS, "Step counting", NotificationManager.IMPORTANCE_MIN)
                .apply { description = "Today's steps. Android needs it shown to go on counting." },
            NotificationChannel(DONE, "Recorded workouts", NotificationManager.IMPORTANCE_DEFAULT)
                .apply { description = "Workouts that were recorded or ended by themselves"; setSound(null, null) },
        ))
    }

    /** Whether the app is on the screen, where a finished workout opens by itself. */
    fun watched(): Boolean = ActivityManager.RunningAppProcessInfo()
        .also(ActivityManager::getMyMemoryState)
        .importance <= ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND

    private fun builder(context: Context, channel: String): Notification.Builder {
        val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(context, channel)
            else @Suppress("DEPRECATION") Notification.Builder(context)
                .setPriority(if (channel == STEPS) Notification.PRIORITY_MIN else Notification.PRIORITY_LOW)
        val open = PendingIntent.getActivity(
            context, 7411,
            Intent(context, ShortcutActivity::class.java).putExtra(ShortcutActivity.EXTRA_KIND, "fitness")
                .setAction("dev.kofler.zenosyne.fitness.OPEN").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return builder.setSmallIcon(R.drawable.zenosyne_reminder).setContentIntent(open)
            .setVisibility(Notification.VISIBILITY_PUBLIC).setOnlyAlertOnce(true)
    }

    fun recording(context: Context, title: String, text: String, phase: String): Notification {
        val builder = builder(context, RECORDING).setContentTitle(title).setContentText(text)
            .setCategory(Notification.CATEGORY_SERVICE).setOngoing(true).setShowWhen(false)
        val action = when (phase) {
            "running" -> FitnessService.PAUSE to "Pause"
            "paused", "auto_paused" -> FitnessService.RESUME to "Go on"
            else -> null
        }
        if (action != null) builder.addAction(Notification.Action.Builder(null, action.second,
            PendingIntent.getService(context, 7412, Intent(context, FitnessService::class.java).setAction(action.first),
                PendingIntent.FLAG_IMMUTABLE)).build())
        if (Build.VERSION.SDK_INT >= 31) builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        return builder.build()
    }

    /** A goal of 0 is none. */
    fun steps(context: Context, steps: Int, goal: Int, active: Int): Notification {
        val title = when {
            steps == 0 -> "Counting steps"
            goal > 0 -> "%,d of %,d steps".format(steps, goal)
            steps == 1 -> "1 step"
            else -> "%,d steps".format(steps)
        }
        return builder(context, STEPS).setContentTitle(title)
            .setContentText(if (active == 1) "1 active minute" else "$active active minutes")
            .setProgress(goal, minOf(steps, goal), false)
            .setCategory(Notification.CATEGORY_STATUS).setOngoing(true).setShowWhen(false).build()
    }

    fun done(context: Context, title: String, text: String) {
        ensureChannels(context)
        context.getSystemService(NotificationManager::class.java).notify(
            NotificationIds.WORKOUT_DONE,
            builder(context, DONE).setContentTitle(title).setContentText(text).setAutoCancel(true).build(),
        )
    }
}
