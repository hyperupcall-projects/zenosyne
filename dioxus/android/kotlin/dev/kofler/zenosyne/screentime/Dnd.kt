package dev.kofler.zenosyne.screentime

import android.app.AutomaticZenRule
import android.app.NotificationManager
import android.content.Context
import android.net.Uri
import android.os.Build
import android.service.notification.Condition
import android.service.notification.ZenPolicy
import dev.kofler.zenosyne.AppLog

/**
 * Do Not Disturb while a chosen timetable is open, or during focus. It is a
 * mode of its own ("Zenosyne Screen time"), apart from the sleep modes, and
 * is only switched when the wanted state changes, so turning it off by hand
 * lasts until the next change.
 */
internal object Dnd {
    private const val LABEL = "Zenosyne Screen time"

    fun supported() = Build.VERSION.SDK_INT >= 29

    fun allowed(context: Context): Boolean =
        context.getSystemService(NotificationManager::class.java).isNotificationPolicyAccessGranted

    fun wanted(rules: Rules, focusActive: Boolean, now: Long): Boolean {
        val scheduled = rules.dnd.enabled && rules.anyOpen(rules.dnd.timetables, now)
        val focused = focusActive && (rules.focus.dnd || (rules.dnd.enabled && rules.dnd.focus))
        return scheduled || focused
    }

    private fun filter(mode: String) = when (mode) {
        "alarms_only" -> NotificationManager.INTERRUPTION_FILTER_ALARMS
        "silence" -> NotificationManager.INTERRUPTION_FILTER_NONE
        else -> NotificationManager.INTERRUPTION_FILTER_PRIORITY
    }

    @Suppress("DEPRECATION")
    fun apply(context: Context, rules: Rules, on: Boolean) {
        if (!supported() || !allowed(context)) return
        val wasOn = Store.read { it.dndOn }
        if (!on && !wasOn) return
        val manager = context.getSystemService(NotificationManager::class.java)
        val condition = Uri.parse("condition://${context.packageName}/screen-time/dnd")
        try {
            val existing = manager.automaticZenRules.entries.firstOrNull { it.value.conditionId == condition }
            val filter = filter(rules.dnd.mode)
            val id = when {
                existing != null -> {
                    val rule = existing.value
                    if (rule.interruptionFilter != filter) {
                        rule.interruptionFilter = filter
                        manager.updateAutomaticZenRule(existing.key, rule)
                    }
                    // Already on: only the mode may have changed. Turned off
                    // by hand, it stays off until the next change.
                    if (on == wasOn) return
                    existing.key
                }
                on -> {
                    val activity = context.packageManager.getLaunchIntentForPackage(context.packageName)?.component ?: return
                    val policy = ZenPolicy.Builder().allowAlarms(true).build()
                    manager.addAutomaticZenRule(AutomaticZenRule(LABEL, null, activity, condition, policy, filter, true))
                }
                else -> null
            }
            if (id != null) {
                val state = if (on) Condition.STATE_TRUE else Condition.STATE_FALSE
                manager.setAutomaticZenRuleState(id, Condition(condition, LABEL, state))
            }
            Store.edit { it.dndOn = on }
        } catch (error: SecurityException) {
            AppLog.w(context, "ZenosyneScreenTime", "Do Not Disturb access was revoked", error)
        }
    }
}
