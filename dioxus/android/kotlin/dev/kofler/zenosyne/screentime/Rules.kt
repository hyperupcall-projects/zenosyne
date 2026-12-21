package dev.kofler.zenosyne.screentime

import java.util.Calendar
import java.util.TimeZone

/*
 * The screen-time rules as the app writes them (`zenosyne_core::screen_time`,
 * `plan.json`), and the decisions made from them. Nothing here touches
 * Android, so scripts/test-screen-time.sh can run it on a plain JVM.
 */

enum class ScheduleMode { OFF, DURING, OUTSIDE }

/** Why something is blocked, strongest first. */
enum class Reason { BREAK, FOCUS, ALWAYS, PAUSED, SCHEDULE, LIMIT, OPENS }

data class Targets(
    val all: Boolean = false,
    val groups: List<Long> = emptyList(),
    val apps: Set<String> = emptySet(),
) {
    val isEmpty get() = !all && groups.isEmpty() && apps.isEmpty()
}

/** What the service knows about an installed app, to decide whether a group caught it. */
data class AppMeta(val category: String?, val installedMs: Long, val system: Boolean)

data class Timetable(
    val id: Long,
    val name: String,
    val tz: String?,
    /** Monday first; each block is [start, end] minutes after that day's midnight. */
    val days: List<List<IntArray>>,
) {
    private val zone: TimeZone get() = tz?.let { TimeZone.getTimeZone(it) } ?: TimeZone.getDefault()

    fun isOpen(now: Long): Boolean {
        val calendar = Calendar.getInstance(zone).apply { timeInMillis = now }
        val weekday = mondayIndex(calendar)
        val minute = calendar.get(Calendar.HOUR_OF_DAY) * 60 + calendar.get(Calendar.MINUTE)
        val yesterday = (weekday + 6) % 7
        return days[weekday].any { it[0] <= minute && minute < it[1] } ||
            days[yesterday].any { it[1] > DAY && minute < it[1] - DAY }
    }

    /** The next moment after [now], within a week, when it opens or closes. */
    fun nextChange(now: Long): Long? {
        var best: Long? = null
        for (offset in -1..8) {
            val calendar = Calendar.getInstance(zone).apply {
                timeInMillis = now
                add(Calendar.DATE, offset)
            }
            val weekday = mondayIndex(calendar)
            for (block in days[weekday]) {
                for (minutes in block) {
                    val at = at(calendar, minutes)
                    if (at > now && (best == null || at < best)) best = at
                }
            }
        }
        return best
    }

    /** When the open stretch covering [now] closes, if it is open. */
    fun closesAt(now: Long): Long? {
        if (!isOpen(now)) return null
        var at = now
        repeat(16) {
            at = nextChange(at) ?: return null
            if (!isOpen(at)) return at
        }
        return null
    }

    private fun at(day: Calendar, minutes: Int): Long = (day.clone() as Calendar).apply {
        add(Calendar.DATE, minutes / DAY)
        set(Calendar.HOUR_OF_DAY, (minutes % DAY) / 60)
        set(Calendar.MINUTE, minutes % 60)
        set(Calendar.SECOND, 0)
        set(Calendar.MILLISECOND, 0)
    }.timeInMillis

    companion object {
        const val DAY = 1440
        fun mondayIndex(calendar: Calendar): Int = (calendar.get(Calendar.DAY_OF_WEEK) + 5) % 7
    }
}

data class Group(
    val id: Long,
    val name: String,
    val enabled: Boolean = true,
    val apps: Set<String> = emptySet(),
    val sites: List<String> = emptyList(),
    val newAny: Boolean = false,
    val newCategories: Set<String> = emptySet(),
    val excluded: Set<String> = emptySet(),
    val createdMs: Long = 0,
    /** Minutes, Monday first. */
    val limits: List<Int?> = List(7) { null },
    val openLimit: Int? = null,
    val warnings: List<Int> = listOf(5),
    val blocked: Boolean = false,
    val pausedUntil: Long? = null,
    val scheduleMode: ScheduleMode = ScheduleMode.OFF,
    val timetables: List<Long> = emptyList(),
    val extensions: Int = 1,
) {
    val catchesNew get() = newAny || newCategories.isNotEmpty()

    /** Whether [pkg] belongs, chosen or caught as a newer install. */
    fun hasApp(pkg: String, meta: AppMeta?): Boolean = pkg in apps || catches(pkg, meta)

    fun catches(pkg: String, meta: AppMeta?): Boolean {
        if (!catchesNew || meta == null || meta.system || pkg in excluded || pkg in apps) return false
        if (createdMs <= 0 || meta.installedMs <= createdMs) return false
        return newAny || (meta.category != null && meta.category in newCategories)
    }

    fun hasSite(host: String, path: String): Boolean = sites.any { Sites.matches(it, host, path) }

    fun limitOn(weekday: Int): Int? = limits.getOrNull(weekday)
}

data class Used(val ms: Long = 0, val opens: Int = 0, val extensions: Int = 0)

data class Focus(
    val minutes: Int = 25,
    val allowlist: Boolean = false,
    val groups: List<Long> = emptyList(),
    val allowed: Set<String> = emptySet(),
    val dnd: Boolean = false,
)

data class Mindful(
    val enabled: Boolean = false,
    val targets: Targets = Targets(),
    val session: Boolean = true,
    val today: Boolean = true,
    val videos: Boolean = true,
    val messages: List<String> = emptyList(),
    val top: Boolean = true,
)

data class ShortVideos(
    val enabled: Boolean = true,
    val overlay: Boolean = false,
    val apps: Set<String> = setOf("instagram", "youtube", "tiktok", "facebook", "snapchat"),
    val block: Boolean = false,
    val dailyLimit: Int? = null,
)

data class QuietHours(
    val enabled: Boolean = false,
    val timetables: List<Long> = emptyList(),
    val focus: Boolean = false,
    /** priority, alarms_only or silence. */
    val mode: String = "priority",
)

data class Nudges(
    val enabled: Boolean = false,
    val targets: Targets = Targets(all = true),
    val sessionMinutes: Int? = 20,
    val opens: Int? = 5,
    val opensWindow: Int = 15,
    val videos: Int? = 30,
)

data class Breaks(
    val enabled: Boolean = false,
    val targets: Targets = Targets(all = true),
    val afterMinutes: Int = 45,
    val breakSeconds: Int = 120,
    val skippable: Boolean = true,
)

data class Urges(
    val surfing: Boolean = true,
    val seconds: Int = 90,
    val pauseBeforeOpen: Boolean = false,
    val pauseSeconds: Int = 10,
    val pauseTargets: Targets = Targets(),
    val graceMinutes: Int = 5,
)

data class HeldSchedule(
    val enabled: Boolean = false,
    /** Minutes after midnight. */
    val deliveries: List<Int> = emptyList(),
    val holdAll: Boolean = true,
    val apps: Set<String> = emptySet(),
    val timetables: List<Long> = emptyList(),
)

data class Rules(
    val groups: List<Group> = emptyList(),
    val pauseApps: Boolean = false,
    val focus: Focus = Focus(),
    val mindful: Mindful = Mindful(),
    val shortVideos: ShortVideos = ShortVideos(),
    val grayscale: Targets = Targets(),
    val grayscaleEnabled: Boolean = false,
    val dnd: QuietHours = QuietHours(),
    val nudges: Nudges = Nudges(),
    val breaks: Breaks = Breaks(),
    val urges: Urges = Urges(),
    val held: HeldSchedule = HeldSchedule(),
    val timetables: Map<Long, Timetable> = emptyMap(),
    val twentyFourHour: Boolean = true,
) {
    fun group(id: Long): Group? = groups.firstOrNull { it.id == id }

    fun covers(targets: Targets, pkg: String, meta: AppMeta?): Boolean =
        targets.all || pkg in targets.apps ||
            targets.groups.any { id -> group(id)?.hasApp(pkg, meta) == true }

    /** The enabled groups an app, or the site it shows, is in. */
    fun groupsOf(pkg: String, meta: AppMeta?, host: String?, path: String): List<Group> =
        groups.filter { it.enabled && (it.hasApp(pkg, meta) || (host != null && it.hasSite(host, path))) }

    /** Whether any of [ids] is open at [now]. */
    fun anyOpen(ids: List<Long>, now: Long): Boolean = ids.any { timetables[it]?.isOpen(now) == true }

    /** Why [group] is blocked now, as `zenosyne_core::screen_time::plan::blocked` decides. */
    fun groupBlock(group: Group, used: Used, now: Long, weekday: Int): Reason? {
        if (!group.enabled) return null
        if (group.blocked) return Reason.ALWAYS
        if ((group.pausedUntil ?: 0) > now) return Reason.PAUSED
        if (group.scheduleMode != ScheduleMode.OFF) {
            val tables = group.timetables.mapNotNull { timetables[it] }
            val open = tables.any { it.isOpen(now) }
            if (group.scheduleMode == ScheduleMode.DURING && open) return Reason.SCHEDULE
            if (group.scheduleMode == ScheduleMode.OUTSIDE && !open && tables.isNotEmpty()) return Reason.SCHEDULE
        }
        val limit = group.limitOn(weekday)
        if (limit != null) {
            val allowed = (limit + used.extensions * EXTENSION_MINUTES) * 60_000L
            if (used.ms >= allowed) return Reason.LIMIT
        }
        val opens = group.openLimit
        if (opens != null && used.opens >= opens) return Reason.OPENS
        return null
    }

    /** Whether a focus session blocks [pkg] (or the site it shows). */
    fun focusBlocks(pkg: String, meta: AppMeta?, host: String?, path: String): Boolean {
        if (focus.allowlist) return pkg !in focus.allowed
        val ids = focus.groups.ifEmpty { groups.map { it.id } }
        return ids.mapNotNull { group(it) }.any { it.hasApp(pkg, meta) || (host != null && it.hasSite(host, path)) }
    }

    /**
     * When the timetables, pauses and focus session next change what is
     * blocked or silenced, so an alarm can wake the service then.
     */
    fun nextChange(now: Long): Long? {
        val times = mutableListOf<Long>()
        val ids = groups.filter { it.enabled && it.scheduleMode != ScheduleMode.OFF }.flatMap { it.timetables } +
            (if (dnd.enabled) dnd.timetables else emptyList()) +
            (if (held.enabled) held.timetables else emptyList())
        ids.distinct().mapNotNull { timetables[it]?.nextChange(now) }.forEach(times::add)
        groups.mapNotNull { it.pausedUntil }.filter { it > now }.forEach(times::add)
        return times.minOrNull()
    }

    companion object {
        const val EXTENSION_MINUTES = 5
    }
}

/** Websites as a group names them; see `zenosyne_core::screen_time::sites`. */
object Sites {
    /** The host and path of an address bar's text, or null if it is not an address. */
    fun split(input: String): Pair<String, String>? {
        var text = input.trim().lowercase()
        if (text.isEmpty() || text.contains(' ')) return null
        val scheme = text.indexOf("://")
        if (scheme >= 0) text = text.substring(scheme + 3)
        val end = text.indexOfAny(charArrayOf('?', '#')).let { if (it < 0) text.length else it }
        text = text.substring(0, end)
        val slash = text.indexOf('/')
        val authority = if (slash < 0) text else text.substring(0, slash)
        val path = if (slash < 0) "" else text.substring(slash + 1)
        var host = authority.substringAfterLast('@').substringBefore(':').trimEnd('.')
        if (host.startsWith("www.")) host = host.substring(4)
        val valid = host.isNotEmpty() && (host.contains('.') || host == "localhost") &&
            !host.startsWith('.') && !host.contains("..") &&
            host.all { it.isLetterOrDigit() || it == '-' || it == '.' }
        if (!valid) return null
        return host to path.trim('/')
    }

    fun matches(site: String, host: String, path: String): Boolean {
        val siteHost = site.substringBefore('/')
        val sitePath = if (site.contains('/')) site.substringAfter('/') else ""
        val hostMatches = host == siteHost || host.endsWith(".$siteHost")
        if (!hostMatches) return false
        if (sitePath.isEmpty()) return true
        if (!path.startsWith(sitePath)) return false
        val rest = path.substring(sitePath.length)
        return rest.isEmpty() || rest.startsWith("/")
    }
}

/** When held notifications come back. */
object Deliveries {
    /**
     * The next delivery after [now], in this device's time, or null when
     * there is none. When holding is limited to timetables, a timetable
     * closing earlier releases them then.
     */
    fun releaseAt(schedule: HeldSchedule, rules: Rules, now: Long): Long? {
        val times = schedule.deliveries.map { it % Timetable.DAY }.sorted().distinct()
        if (times.isEmpty()) return null
        val calendar = Calendar.getInstance().apply { timeInMillis = now }
        val minute = calendar.get(Calendar.HOUR_OF_DAY) * 60 + calendar.get(Calendar.MINUTE)
        val next = times.firstOrNull { it > minute }
        val day = calendar.clone() as Calendar
        if (next == null) day.add(Calendar.DATE, 1)
        val at = (next ?: times.first())
        day.set(Calendar.HOUR_OF_DAY, at / 60)
        day.set(Calendar.MINUTE, at % 60)
        day.set(Calendar.SECOND, 0)
        day.set(Calendar.MILLISECOND, 0)
        var release = day.timeInMillis
        if (schedule.timetables.isNotEmpty()) {
            val closes = schedule.timetables.mapNotNull { rules.timetables[it]?.closesAt(now) }.maxOrNull()
            if (closes != null && closes < release) release = closes
        }
        return release
    }

    /** Whether notifications are held at [now]. */
    fun holding(schedule: HeldSchedule, rules: Rules, now: Long): Boolean =
        schedule.enabled && schedule.deliveries.isNotEmpty() &&
            (schedule.timetables.isEmpty() || rules.anyOpen(schedule.timetables, now))

    fun holds(schedule: HeldSchedule, pkg: String): Boolean =
        if (schedule.holdAll) pkg !in schedule.apps else pkg in schedule.apps
}

/** "1h 5m", "45m", "<1m". */
fun durationLabel(ms: Long): String {
    val minutes = ms / 60_000
    if (minutes <= 0) return if (ms <= 0) "0m" else "<1m"
    val hours = minutes / 60
    val rest = minutes % 60
    return when {
        hours == 0L -> "${rest}m"
        rest == 0L -> "${hours}h"
        else -> "${hours}h ${rest}m"
    }
}

/** "8s", "1:05". */
fun secondsLabel(ms: Long): String {
    val seconds = (ms + 500) / 1000
    return if (seconds < 60) "${seconds}s" else "${seconds / 60}:${(seconds % 60).toString().padStart(2, '0')}"
}

/** A clock time in the app's style: "17:00" or "5:00 PM". */
fun clockLabel(at: Long, twentyFourHour: Boolean): String {
    val calendar = Calendar.getInstance().apply { timeInMillis = at }
    val hour = calendar.get(Calendar.HOUR_OF_DAY)
    val minute = calendar.get(Calendar.MINUTE).toString().padStart(2, '0')
    if (twentyFourHour) return "${hour.toString().padStart(2, '0')}:$minute"
    val twelve = if (hour % 12 == 0) 12 else hour % 12
    return "$twelve:$minute ${if (hour < 12) "AM" else "PM"}"
}
