package dev.kofler.zenosyne.screentime

import org.json.JSONArray
import org.json.JSONObject

/**
 * Reads `screen-time/plan.json`, which `zenosyne_core::screen_time::plan`
 * writes. Field names are those of the Rust settings; its test
 * `the_plan_has_the_shape_the_service_reads` keeps them from drifting.
 */
internal object PlanReader {
    const val VERSION = 1

    fun read(text: String): Rules? {
        val json = JSONObject(text)
        if (json.optInt("version") != VERSION) return null
        val settings = json.optJSONObject("settings") ?: JSONObject()
        val timetables = HashMap<Long, Timetable>()
        json.optJSONArray("timetables")?.objects()?.forEach { table ->
            val days = (0 until 7).map { day ->
                table.optJSONArray("days")?.optJSONArray(day)?.let { blocks ->
                    (0 until blocks.length()).mapNotNull { i ->
                        blocks.optJSONArray(i)?.let { intArrayOf(it.optInt(0), it.optInt(1)) }
                    }
                } ?: emptyList()
            }
            val id = table.optLong("id")
            timetables[id] = Timetable(id, table.optString("name"), table.nullableString("tz"), days)
        }
        val focus = settings.optJSONObject("focus") ?: JSONObject()
        val mindful = settings.optJSONObject("mindful") ?: JSONObject()
        val videos = settings.optJSONObject("short_videos") ?: JSONObject()
        val grayscale = settings.optJSONObject("grayscale") ?: JSONObject()
        val dnd = settings.optJSONObject("dnd") ?: JSONObject()
        val nudges = settings.optJSONObject("nudges") ?: JSONObject()
        val breaks = settings.optJSONObject("breaks") ?: JSONObject()
        val urges = settings.optJSONObject("urges") ?: JSONObject()
        val held = settings.optJSONObject("notifications") ?: JSONObject()
        return Rules(
            groups = settings.optJSONArray("groups")?.objects()?.map(::group) ?: emptyList(),
            pauseApps = settings.optBoolean("pause_apps"),
            focus = Focus(
                minutes = focus.optInt("minutes", 25).coerceAtLeast(1),
                allowlist = focus.optBoolean("allowlist"),
                groups = focus.longs("groups"),
                allowed = focus.strings("allowed").toSet(),
                dnd = focus.optBoolean("dnd"),
            ),
            mindful = Mindful(
                enabled = mindful.optBoolean("enabled"),
                targets = targets(mindful.optJSONObject("targets")),
                session = mindful.optBoolean("session", true),
                today = mindful.optBoolean("today", true),
                videos = mindful.optBoolean("videos", true),
                messages = mindful.strings("messages").map { it.trim() }.filter { it.isNotEmpty() },
                top = mindful.optString("position", "top") != "bottom",
            ),
            shortVideos = ShortVideos(
                enabled = videos.optBoolean("enabled", true),
                overlay = videos.optBoolean("overlay"),
                apps = videos.strings("apps").toSet(),
                block = videos.optBoolean("block"),
                dailyLimit = videos.nullableInt("daily_limit"),
            ),
            grayscale = targets(grayscale.optJSONObject("targets")),
            grayscaleEnabled = grayscale.optBoolean("enabled"),
            dnd = QuietHours(
                enabled = dnd.optBoolean("enabled"),
                timetables = dnd.longs("timetables"),
                focus = dnd.optBoolean("focus"),
                mode = dnd.optString("mode", "priority"),
            ),
            nudges = Nudges(
                enabled = nudges.optBoolean("enabled"),
                targets = targets(nudges.optJSONObject("targets")),
                sessionMinutes = nudges.nullableInt("session_minutes"),
                opens = nudges.nullableInt("opens"),
                opensWindow = nudges.optInt("opens_window", 15).coerceAtLeast(1),
                videos = nudges.nullableInt("videos"),
            ),
            breaks = Breaks(
                enabled = breaks.optBoolean("enabled"),
                targets = targets(breaks.optJSONObject("targets")),
                afterMinutes = breaks.optInt("after_minutes", 45).coerceAtLeast(1),
                breakSeconds = breaks.optInt("break_seconds", 120).coerceIn(10, 3600),
                skippable = breaks.optBoolean("skippable", true),
            ),
            urges = Urges(
                surfing = urges.optBoolean("surfing", true),
                seconds = urges.optInt("seconds", 90).coerceIn(20, 600),
                pauseBeforeOpen = urges.optBoolean("pause_before_open"),
                pauseSeconds = urges.optInt("pause_seconds", 10).coerceIn(3, 120),
                pauseTargets = targets(urges.optJSONObject("pause_targets")),
                graceMinutes = urges.optInt("grace_minutes", 5).coerceAtLeast(0),
            ),
            held = HeldSchedule(
                enabled = held.optBoolean("enabled"),
                deliveries = held.optJSONArray("deliveries")?.let { array ->
                    (0 until array.length()).map { array.optInt(it) }
                } ?: emptyList(),
                holdAll = held.optBoolean("hold_all", true),
                apps = held.strings("apps").toSet(),
                timetables = held.longs("timetables"),
            ),
            timetables = timetables,
            twentyFourHour = json.optBoolean("twenty_four_hour", true),
        )
    }

    private fun group(json: JSONObject): Group {
        val limits = json.optJSONArray("limits")
        val newApps = json.optJSONObject("new_apps") ?: JSONObject()
        val schedule = json.optJSONObject("schedule") ?: JSONObject()
        return Group(
            id = json.optLong("id"),
            name = json.optString("name"),
            enabled = json.optBoolean("enabled", true),
            apps = json.strings("apps").toSet(),
            sites = json.strings("sites"),
            newAny = newApps.optBoolean("any"),
            newCategories = newApps.strings("categories").toSet(),
            excluded = json.strings("excluded").toSet(),
            createdMs = json.optLong("created_ms"),
            limits = (0 until 7).map { day ->
                if (limits == null || limits.isNull(day)) null else limits.optInt(day).takeIf { it >= 0 }
            },
            openLimit = json.nullableInt("open_limit"),
            warnings = json.optJSONArray("warnings")?.let { array ->
                (0 until array.length()).map { array.optInt(it) }.filter { it > 0 }
            } ?: listOf(5),
            blocked = json.optBoolean("blocked"),
            pausedUntil = if (json.isNull("paused_until")) null else json.optLong("paused_until"),
            scheduleMode = when (schedule.optString("mode")) {
                "during" -> ScheduleMode.DURING
                "outside" -> ScheduleMode.OUTSIDE
                else -> ScheduleMode.OFF
            },
            timetables = schedule.longs("timetables"),
            extensions = json.optInt("extensions", 1).coerceAtLeast(0),
        )
    }

    private fun targets(json: JSONObject?): Targets = if (json == null) Targets() else Targets(
        all = json.optBoolean("all"),
        groups = json.longs("groups"),
        apps = json.strings("apps").toSet(),
    )
}

internal fun JSONArray.objects(): List<JSONObject> = (0 until length()).mapNotNull { optJSONObject(it) }

internal fun JSONObject.strings(name: String): List<String> =
    optJSONArray(name)?.let { array -> (0 until array.length()).mapNotNull { array.optString(it).takeIf(String::isNotEmpty) } }
        ?: emptyList()

internal fun JSONObject.longs(name: String): List<Long> =
    optJSONArray(name)?.let { array -> (0 until array.length()).map { array.optLong(it) } } ?: emptyList()

internal fun JSONObject.nullableInt(name: String): Int? = if (!has(name) || isNull(name)) null else optInt(name)

internal fun JSONObject.nullableString(name: String): String? =
    if (!has(name) || isNull(name)) null else optString(name).takeIf { it.isNotEmpty() }
