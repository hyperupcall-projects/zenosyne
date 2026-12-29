package dev.kofler.zenosyne.widget

import android.content.Context
import android.content.res.Configuration
import android.graphics.Color
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale

/** Rust publishes the theme even before a calendar day is available. */
internal class WidgetSnapshot(
    val day: WidgetDay? = null,
    val style: WidgetStyle? = null,
    val dark: Boolean? = null,
) {
    companion object {
        fun load(context: Context): WidgetSnapshot = runCatching {
            val json = JSONObject(File(context.filesDir, "widget-day.json").readText())
            val preference = json.optString("theme", "system")
            val night = context.resources.configuration.uiMode and
                Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
            val dark = when {
                preference.startsWith("light") -> false
                preference.startsWith("dark") -> true
                else -> night
            }
            val high = preference.endsWith("high-contrast")
            val scheme = if (dark) "dark" else "light"
            val style = json.optJSONObject("style")?.let {
                WidgetStyle(it, if (high) "$scheme-high-contrast" else scheme)
            }
            WidgetSnapshot(runCatching { WidgetDay.parse(json) }.getOrNull(), style, dark)
        }.getOrDefault(WidgetSnapshot())
    }
}

internal class WidgetStyle(json: JSONObject, scheme: String) {
    // Same order as Rust's EVENT_SCHEMES.
    val schemeIndex = listOf("light", "light-high-contrast", "dark", "dark-high-contrast").indexOf(scheme)
    val colors = WidgetColors(json.getJSONObject("colors").getJSONObject(scheme))
    val radius = json.getDouble("event_radius").toFloat()
    val checkRadius = json.getDouble("check_radius").toFloat()
    val gap = json.getDouble("event_gap").toFloat()
    val padLeft = json.getDouble("event_pad_left").toFloat()
    val padRight = json.getDouble("event_pad_right").toFloat()
    val eventTop = json.getDouble("event_top").toFloat()
    val gutter = json.getDouble("gutter").toFloat()
    val needleRadius = json.getDouble("needle_radius").toFloat()
    val shadowY = json.getDouble("shadow_y").toFloat()
    val shadowBlur = json.getDouble("shadow_blur").toFloat()
    val travelMin = json.getDouble("travel_min").toFloat()
    val travelLabelHeight = json.getDouble("travel_label_height").toFloat()
}

internal class WidgetColors(json: JSONObject) {
    val surface = json.color("surface")
    val text = json.color("text")
    val muted = json.color("muted")
    val edge = json.color("edge")
    val edgeStrong = json.color("edge_strong")
    val line = json.color("line")
    val today = json.color("today")
    val onToday = json.color("on_today")
    val now = json.color("now")
    val accent = json.color("accent")
    val onAccent = json.color("on_accent")
    val invitation = EventPaint(json.color("accent_soft"), json.color("on_accent_soft"), accent)
    val shadow = Color.argb(json.getInt("shadow"), 0, 0, 0)
    val headerShade = Color.argb(json.getInt("header_shade"), 0, 0, 0)
}

/** The day as `dioxus/src/widget.rs` writes it. */
internal class WidgetDay(
    val day: String,
    val heading: String,
    val dayStartMinutes: Int,
    val updated: String,
    val hours: List<String>,
    val allDay: List<WidgetEntry>,
    val items: List<WidgetItem>,
    /** Each icon's outline by name, as SVG path data on a 24-unit grid. */
    val markPaths: Map<String, String>,
) {
    /** Minutes into this day right now, or null when it is not today. */
    fun nowMinutes(): Int? {
        val shifted = Calendar.getInstance()
        shifted.add(Calendar.MINUTE, -dayStartMinutes)
        if (SimpleDateFormat("yyyy-MM-dd", Locale.US).format(shifted.time) != day) return null
        return shifted.get(Calendar.HOUR_OF_DAY) * 60 + shifted.get(Calendar.MINUTE)
    }

    companion object {
        fun heading(date: Date): String = SimpleDateFormat("EEE MMM d", Locale.US).format(date)

        fun parse(json: JSONObject) = WidgetDay(
            day = json.getString("day"),
            heading = json.optString("heading").ifEmpty {
                heading(SimpleDateFormat("yyyy-MM-dd", Locale.US).parse(json.getString("day")) ?: Date())
            },
            dayStartMinutes = json.getInt("day_start_minutes"),
            updated = json.getString("updated"),
            hours = json.getJSONArray("hours").map { array, i -> array.getString(i) },
            allDay = json.getJSONArray("all_day").map { array, i -> WidgetEntry(array.getJSONObject(i)) },
            items = json.getJSONArray("items").map { array, i ->
                val item = array.getJSONObject(i)
                // Cached snapshots from before long-event rails used equal columns.
                val columns = item.optInt("columns", 1).coerceAtLeast(1)
                WidgetItem(
                    entry = WidgetEntry(item),
                    time = item.getString("time"),
                    start = item.getInt("start"),
                    end = item.getInt("end"),
                    left = item.optJSONArray("left")?.pair() ?: (item.optInt("column").toFloat() / columns to 0f),
                    width = item.optJSONArray("width")?.pair() ?: (1f / columns to 0f),
                    railLimit = item.optJSONArray("rail_limit")?.pair() ?: (0f to 0f),
                    rail = item.optBoolean("rail"),
                    travel = item.optJSONObject("travel")?.takeIf { it.has("paint") }?.let { travel ->
                        WidgetTravel(
                            label = travel.getString("label"),
                            paint = EventPaint(travel.getJSONArray("paint")),
                            minutes = travel.getInt("minutes"),
                            halfWidth = travel.getBoolean("half_width"),
                        )
                    },
                    marks = item.optJSONArray("marks")?.map { array, i -> array.getString(i) }
                        ?: emptyList(),
                )
            },
            markPaths = json.optJSONObject("mark_paths")?.let { paths ->
                paths.keys().asSequence().associateWith { paths.getString(it) }
            } ?: emptyMap(),
        )
    }
}

internal class WidgetEntry(json: JSONObject) {
    val title = json.getString("title")
    val id = json.optString("id")
    val calendar = json.optString("calendar_id")
    val invitation = json.optBoolean("invitation")
    val checked = if (json.has("checked")) json.getBoolean("checked") else null
    val paints = json.getJSONArray("paints").map { array, i -> EventPaint(array.getJSONArray(i)) }
}

internal class EventPaint(val fill: Int, val ink: Int, val edge: Int) {
    constructor(json: JSONArray) : this(json.color(0), json.color(1), json.color(2))
}

internal class WidgetItem(
    val entry: WidgetEntry,
    val time: String,
    val start: Int,
    val end: Int,
    val left: Pair<Float, Float>,
    val width: Pair<Float, Float>,
    val railLimit: Pair<Float, Float>,
    val rail: Boolean,
    val travel: WidgetTravel?,
    val marks: List<String>,
)

internal class WidgetTravel(
    val label: String,
    val paint: EventPaint,
    /** How long the trip takes, or 0 when the desktop has not worked it out. */
    val minutes: Int,
    val halfWidth: Boolean,
)

private fun JSONObject.color(key: String): Int = Color.parseColor(getString(key))
private fun JSONArray.color(index: Int): Int = Color.parseColor(getString(index))
private fun JSONArray.pair() = getDouble(0).toFloat() to getDouble(1).toFloat()
private fun <T> JSONArray.map(read: (JSONArray, Int) -> T): List<T> =
    (0 until length()).map { read(this, it) }
