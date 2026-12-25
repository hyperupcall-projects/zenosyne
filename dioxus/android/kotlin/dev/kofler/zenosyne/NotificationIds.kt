package dev.kofler.zenosyne

/**
 * The fixed ids the app posts notifications under. Posting under an id that is
 * already showing replaces that notification, so each feature needs its own:
 * a screen-time nudge once shared the ringing sleep alarm's id and took its
 * Stop button away. Calendar reminders use their key's hash instead.
 */
object NotificationIds {
    const val FOCUS = 7401
    const val NUDGE = 7402
    /** The ringing sleep alarm's foreground notification, with its Stop action. */
    const val SLEEP_ALARM = 7403
    /** The workout being recorded, or the day's steps. */
    const val FITNESS = 7404
    const val WORKOUT_DONE = 7405
    const val SLEEP_TIMER = 0x51ee9
    /** Daily-limit warnings take one id per limit group from here. */
    const val LIMIT_BASE = 7500
    const val LIMIT_SLOTS = 400

    val limits: IntRange = LIMIT_BASE until LIMIT_BASE + LIMIT_SLOTS
    val fixed: List<Int> = listOf(FOCUS, NUDGE, SLEEP_ALARM, FITNESS, WORKOUT_DONE, SLEEP_TIMER)

    fun limit(group: Long): Int = LIMIT_BASE + Math.floorMod(group, LIMIT_SLOTS.toLong()).toInt()
}
