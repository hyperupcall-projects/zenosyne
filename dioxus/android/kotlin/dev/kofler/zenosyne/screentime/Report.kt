package dev.kofler.zenosyne.screentime

import android.accessibilityservice.AccessibilityServiceInfo
import android.app.AlarmManager
import android.app.NotificationManager
import android.content.ComponentName
import android.content.Context
import android.os.Build
import android.provider.Settings
import android.view.accessibility.AccessibilityManager
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * Writes `screen-time/report.json`, which `zenosyne_core::screen_time::report`
 * reads: what the phone allows, its apps, and up to 30 days of use. Android
 * keeps detailed usage for about a week, so finished days are kept here too.
 */
internal object Report {
    private const val DAYS = 30
    /** Days whose per-hour detail is kept for each app. */
    private const val DETAILED_DAYS = 8
    private val lock = Any()

    fun write(context: Context) = synchronized(lock) {
        Store.init(context)
        val now = System.currentTimeMillis()
        val json = JSONObject()
        json.put("generated", now)
        json.put("device", device(context))
        val apps = Usage.installed(context)
        json.put("apps", JSONArray().also { array ->
            apps.forEach { app ->
                array.put(JSONObject()
                    .put("package", app.pkg).put("label", app.label).put("category", app.category ?: JSONObject.NULL)
                    .put("system", app.system).put("browser", app.browser).put("installed", app.installed)
                    .put("icon", "icons/${app.pkg}.png"))
            }
        })
        catchNewApps(context, apps)
        json.put("days", days(context, now))
        Store.read { state ->
            json.put("focus", if (state.focusActive(now)) JSONObject().put("started", state.focusStarted).put("until", state.focusUntil) else JSONObject.NULL)
            json.put("break_until", if (state.breakActive(now)) state.breakUntil else JSONObject.NULL)
            json.put("held", JSONArray().also { array ->
                state.held.filter { it.release > now }.forEach {
                    array.put(JSONObject().put("package", it.pkg).put("title", it.title).put("at", it.at).put("release", it.release))
                }
            })
            json.put("caught", JSONObject().also { o -> state.caught.forEach { (id, pkgs) -> o.put(id.toString(), JSONArray(pkgs.toList())) } })
            json.put("suspended", JSONArray(state.suspended.toList()))
        }
        val target = File(Store.dir(context), "report.json")
        val partial = File(target.path + ".part")
        partial.writeText(json.toString())
        partial.renameTo(target)
        Store.save(context)
    }

    fun device(context: Context): JSONObject = JSONObject()
        .put("sdk", Build.VERSION.SDK_INT)
        .put("usage_access", Usage.hasAccess(context))
        .put("accessibility", accessibilityOn(context))
        .put("notification_listener", listenerOn(context))
        .put("dnd_access", Dnd.supported() && Dnd.allowed(context))
        .put("secure_settings", Grayscale.allowed(context))
        .put("shizuku", Suspender.state(context))
        .put("notifications", Build.VERSION.SDK_INT < 24 ||
            context.getSystemService(NotificationManager::class.java).areNotificationsEnabled())
        .put("exact_alarms", Build.VERSION.SDK_INT < 31 ||
            context.getSystemService(AlarmManager::class.java).canScheduleExactAlarms())

    fun accessibilityOn(context: Context): Boolean {
        val manager = context.getSystemService(AccessibilityManager::class.java)
        val ours = ComponentName(context, ScreenTimeService::class.java)
        return manager.getEnabledAccessibilityServiceList(AccessibilityServiceInfo.FEEDBACK_ALL_MASK)
            .any { ComponentName(it.resolveInfo.serviceInfo.packageName, it.resolveInfo.serviceInfo.name) == ours }
    }

    fun listenerOn(context: Context): Boolean {
        val enabled = Settings.Secure.getString(context.contentResolver, "enabled_notification_listeners").orEmpty()
        val ours = ComponentName(context, HeldNotifications::class.java)
        return enabled.split(':').mapNotNull(ComponentName::unflattenFromString).any { it == ours }
    }

    /** Remembers which newly installed apps joined which group. */
    private fun catchNewApps(context: Context, apps: List<InstalledApp>) {
        val rules = Store.rules
        for (group in rules.groups) {
            if (!group.catchesNew) continue
            val caught = apps.filter { group.catches(it.pkg, AppMeta(it.category, it.installed, it.system)) }
                .map { it.pkg }
                .filterNot { Usage.essential(context, it) }
            if (caught.isNotEmpty()) Store.edit { state -> state.caught.getOrPut(group.id) { HashSet() }.addAll(caught) }
        }
    }

    private fun days(context: Context, now: Long): JSONArray {
        val today = Store.startOfDay(now)
        val from = today - (DETAILED_DAYS - 1) * 24 * 3600_000L
        val usage = Usage.days(context, from, now)
        // Finished days are kept, without their per-hour app detail, past
        // the week or so Android keeps.
        Store.edit { state ->
            usage.forEach { (date, day) ->
                if (date != Store.date(now)) state.history[date] = usageJson(day, false)
            }
            while (state.history.size > State.KEEP_DAYS) state.history.remove(state.history.keys.minOrNull())
        }
        val array = JSONArray()
        for (back in DAYS - 1 downTo 0) {
            val at = today - back * 24 * 3600_000L + 12 * 3600_000L
            val date = Store.date(at)
            val day = usage[date]?.let { usageJson(it, true) }
                ?: Store.read { it.history[date]?.let { saved -> JSONObject(saved.toString()) } }
                ?: JSONObject().put("apps", JSONObject()).put("hours", JSONArray())
            val count = Store.read { it.days[date]?.toJson() }
            if (count == null && usage[date] == null && day.optJSONObject("apps")?.length() == 0) continue
            day.put("date", date)
            if (count != null) merge(day, count, hasUsage = usage[date] != null || day.optJSONObject("apps")?.length() != 0)
            array.put(day)
        }
        return array
    }

    private fun usageJson(day: DayUsage, detailed: Boolean): JSONObject = JSONObject()
        .put("apps", JSONObject().also { apps ->
            day.apps.forEach { (pkg, app) ->
                val entry = JSONObject().put("ms", app.ms).put("opens", app.opens)
                if (detailed) entry.put("hours", JSONArray().also { a -> app.hours.forEach { a.put(it) } })
                apps.put(pkg, entry)
            }
        })
        .put("hours", JSONArray().also { a -> day.hours.forEach { a.put(it) } })
        .put("unlocks", day.unlocks)

    /** Adds what the service counted to a day of Android's usage. */
    private fun merge(day: JSONObject, count: JSONObject, hasUsage: Boolean) {
        if (!hasUsage) {
            // Without usage access, the service's live count stands in.
            val apps = JSONObject()
            count.optJSONObject("apps")?.let { o ->
                o.keys().forEach { k -> o.optJSONArray(k)?.let { apps.put(k, JSONObject().put("ms", it.optLong(0)).put("opens", it.optLong(1))) } }
            }
            day.put("apps", apps)
            day.put("hours", count.optJSONArray("hours") ?: JSONArray())
        }
        day.put("sites", count.optJSONObject("sites") ?: JSONObject())
        day.put("videos", JSONObject().also { videos ->
            count.optJSONObject("videos")?.let { o ->
                o.keys().forEach { k -> o.optJSONArray(k)?.let { videos.put(k, JSONObject().put("count", it.optLong(0)).put("ms", it.optLong(1))) } }
            }
        })
        day.put("groups", JSONObject().also { groups ->
            count.optJSONObject("groups")?.let { o ->
                o.keys().forEach { k ->
                    o.optJSONArray(k)?.let { groups.put(k, JSONObject().put("ms", it.optLong(0)).put("opens", it.optLong(1)).put("extensions", it.optLong(2))) }
                }
            }
        })
        day.put("blocked", count.optJSONObject("blocked") ?: JSONObject())
        count.optJSONArray("focus")?.let {
            day.put("focus", JSONObject().put("sessions", it.optInt(0)).put("completed", it.optInt(1))
                .put("ms", it.optLong(2)).put("blocked", it.optInt(3)))
        }
        for (key in listOf("nudges", "breaks", "urges", "held")) day.put(key, count.optInt(key))
    }
}
