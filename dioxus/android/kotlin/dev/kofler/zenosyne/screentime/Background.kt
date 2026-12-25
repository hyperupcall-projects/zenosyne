package dev.kofler.zenosyne.screentime

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import dev.kofler.zenosyne.AppLog

/**
 * What has to happen on time even with the screen off and the app closed:
 * pauses and timetables starting and ending, focus sessions finishing,
 * Do Not Disturb, and suspending or releasing apps. An alarm wakes
 * [ScreenTimeReceiver] at the next such moment, which calls [reconcile].
 */
internal object Background {
    private const val TAG = "ZenosyneScreenTime"
    private val lock = Any()

    /** Brings Do Not Disturb, suspended apps, the focus session and the next alarm up to date. */
    fun reconcile(context: Context) = synchronized(lock) {
        Store.init(context)
        Store.reloadPlan(context)
        val rules = Store.rules
        val now = System.currentTimeMillis()
        finishFocusIfDue(context, now)
        val focusActive = Store.read { it.focusActive(now) }
        Dnd.apply(context, rules, Dnd.wanted(rules, focusActive, now))
        try {
            if (rules.pauseApps) Suspender.sync(context, suspended(context, rules, now))
            else if (Store.read { it.suspended.isNotEmpty() }) Suspender.releaseAll(context)
        } catch (error: Exception) {
            AppLog.w(context, TAG, "Could not update paused apps", error)
        }
        Store.edit { state -> state.held.removeAll { it.release < now - 60_000 } }
        try {
            Report.handOverIfNewDay(context)
        } catch (error: Exception) {
            AppLog.w(context, TAG, "Could not hand over yesterday's screen time", error)
        }
        schedule(context, rules, now)
        Store.save(context)
        Widgets.update(context)
    }

    /** The apps blocked as a whole right now, which [Suspender] pauses. */
    fun suspended(context: Context, rules: Rules, now: Long): Set<String> {
        val today = Store.today()
        val weekday = Store.weekday(now)
        val focusActive = Store.read { it.focusActive(now) }
        val wanted = HashSet<String>()
        for (group in rules.groups) {
            if (!group.enabled) continue
            val used = Store.read { it.days[today]?.used(group.id) ?: Used() }
            val focused = focusActive && !rules.focus.allowlist &&
                (rules.focus.groups.isEmpty() || group.id in rules.focus.groups)
            if (focused || rules.groupBlock(group, used, now, weekday) != null) {
                wanted.addAll(group.apps)
                Store.read { it.caught[group.id] }?.let(wanted::addAll)
            }
        }
        return wanted.filterTo(HashSet()) { !Usage.essential(context, it) }
    }

    private fun schedule(context: Context, rules: Rules, now: Long) {
        val (focusUntil, breakUntil) = Store.read { it.focusUntil to it.breakUntil }
        val candidates = mutableListOf<Long>()
        rules.nextChange(now)?.let(candidates::add)
        if (focusUntil > now) candidates.add(focusUntil)
        if (breakUntil > now) candidates.add(breakUntil)
        // Limits start again at midnight.
        if (rules.pauseApps && rules.groups.any { g -> g.limits.any { it != null } || g.openLimit != null }) {
            candidates.add(Store.startOfDay(now) + 24 * 3600_000L + 1_000)
        }
        val alarms = context.getSystemService(AlarmManager::class.java)
        val pending = PendingIntent.getBroadcast(
            context, 0, Intent(context, ScreenTimeReceiver::class.java).setAction(ScreenTimeReceiver.TICK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val next = candidates.filter { it > now }.minOrNull()
        if (next == null) {
            alarms.cancel(pending)
            return
        }
        val exact = Build.VERSION.SDK_INT < 31 || alarms.canScheduleExactAlarms()
        try {
            if (exact) alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next, pending)
            else alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next, pending)
        } catch (error: SecurityException) {
            alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next, pending)
        }
    }

    fun startFocus(context: Context, minutes: Int) {
        Store.init(context)
        val now = System.currentTimeMillis()
        val until = now + minutes.coerceIn(1, 24 * 60) * 60_000L
        Store.edit { state ->
            if (state.focusActive(now)) state.day(Store.today()).focusMs += now - state.focusStarted
            state.focusStarted = now
            state.focusUntil = until
            state.day(Store.today()).focusSessions++
        }
        Alerts.post(context, Alerts.FOCUS, Alerts.ID_FOCUS, "Focus session",
            "Distracting apps are blocked until ${clockLabel(until, Store.rules.twentyFourHour)}.",
            ongoing = true, until = until,
            actions = listOf(Alerts.action(context, "End now", ScreenTimeReceiver.FOCUS_STOP, 1)))
        reconcile(context)
    }

    fun stopFocus(context: Context) {
        Store.init(context)
        val now = System.currentTimeMillis()
        Store.edit { state ->
            if (state.focusActive(now)) {
                state.day(Store.today()).focusMs += now - state.focusStarted
                state.focusUntil = now
                // Ended early: not a finished session.
                state.focusStarted = 0
            }
        }
        Alerts.cancel(context, Alerts.ID_FOCUS)
        reconcile(context)
    }

    private fun finishFocusIfDue(context: Context, now: Long) {
        val finished = Store.edit { state ->
            if (state.focusUntil in 1..now && state.focusStarted > 0) {
                val day = state.day(Store.date(state.focusUntil))
                day.focusMs += state.focusUntil - state.focusStarted
                day.focusCompleted++
                val length = state.focusUntil - state.focusStarted
                state.focusStarted = 0
                length
            } else null
        } ?: return
        Alerts.cancel(context, Alerts.ID_FOCUS)
        Alerts.post(context, Alerts.FOCUS, Alerts.ID_FOCUS, "Focus session complete",
            "You focused for ${durationLabel(finished)}. Nice work.")
    }
}
