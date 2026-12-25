package dev.kofler.zenosyne.screentime

import android.content.Context
import dev.kofler.zenosyne.AppLog
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Locale

/** What one day on this phone added up to, beyond what Android records itself. */
internal class DayCount(val date: String) {
    /** By package: [ms, opens]. Counted live, as a fallback without usage access. */
    val apps = HashMap<String, LongArray>()
    /** By host, in ms. */
    val sites = HashMap<String, Long>()
    /** By package: [count, ms in the viewer]. */
    val videos = HashMap<String, LongArray>()
    /** By group id: [ms, opens, extensions]. */
    val groups = HashMap<Long, LongArray>()
    /** Blocked opens, by package or host. */
    val blocked = HashMap<String, Int>()
    val hours = LongArray(24)
    var focusSessions = 0
    var focusCompleted = 0
    var focusMs = 0L
    var focusBlocked = 0
    var nudges = 0
    var breaks = 0
    var urges = 0
    var held = 0
    /** Warnings already posted: "group:minutes". */
    val warned = HashSet<String>()

    fun group(id: Long): LongArray = groups.getOrPut(id) { LongArray(3) }

    fun used(id: Long): Used = groups[id]?.let { Used(it[0], it[1].toInt(), it[2].toInt()) } ?: Used()

    fun block(key: String) {
        blocked[key] = (blocked[key] ?: 0) + 1
    }

    fun videoCount(packages: Collection<String>? = null): Long =
        videos.filterKeys { packages == null || it in packages }.values.sumOf { it[0] }

    fun toJson(): JSONObject = JSONObject().apply {
        put("date", date)
        put("apps", JSONObject().also { o -> apps.forEach { (k, v) -> o.put(k, JSONArray().put(v[0]).put(v[1])) } })
        put("sites", JSONObject().also { o -> sites.forEach { (k, v) -> o.put(k, v) } })
        put("videos", JSONObject().also { o -> videos.forEach { (k, v) -> o.put(k, JSONArray().put(v[0]).put(v[1])) } })
        put("groups", JSONObject().also { o ->
            groups.forEach { (k, v) -> o.put(k.toString(), JSONArray().put(v[0]).put(v[1]).put(v[2])) }
        })
        put("blocked", JSONObject().also { o -> blocked.forEach { (k, v) -> o.put(k, v) } })
        put("hours", JSONArray().also { a -> hours.forEach { a.put(it) } })
        put("focus", JSONArray().put(focusSessions).put(focusCompleted).put(focusMs).put(focusBlocked))
        put("nudges", nudges)
        put("breaks", breaks)
        put("urges", urges)
        put("held", held)
        put("warned", JSONArray(warned.toList()))
    }

    companion object {
        fun fromJson(json: JSONObject): DayCount = DayCount(json.optString("date")).apply {
            json.optJSONObject("apps")?.let { o -> o.keys().forEach { k -> o.optJSONArray(k)?.let { apps[k] = longArrayOf(it.optLong(0), it.optLong(1)) } } }
            json.optJSONObject("sites")?.let { o -> o.keys().forEach { k -> sites[k] = o.optLong(k) } }
            json.optJSONObject("videos")?.let { o -> o.keys().forEach { k -> o.optJSONArray(k)?.let { videos[k] = longArrayOf(it.optLong(0), it.optLong(1)) } } }
            json.optJSONObject("groups")?.let { o ->
                o.keys().forEach { k ->
                    val id = k.toLongOrNull() ?: return@forEach
                    o.optJSONArray(k)?.let { groups[id] = longArrayOf(it.optLong(0), it.optLong(1), it.optLong(2)) }
                }
            }
            json.optJSONObject("blocked")?.let { o -> o.keys().forEach { k -> blocked[k] = o.optInt(k) } }
            json.optJSONArray("hours")?.let { a -> for (i in 0 until minOf(24, a.length())) hours[i] = a.optLong(i) }
            json.optJSONArray("focus")?.let {
                focusSessions = it.optInt(0); focusCompleted = it.optInt(1); focusMs = it.optLong(2); focusBlocked = it.optInt(3)
            }
            nudges = json.optInt("nudges"); breaks = json.optInt("breaks"); urges = json.optInt("urges"); held = json.optInt("held")
            json.optJSONArray("warned")?.let { a -> for (i in 0 until a.length()) warned.add(a.optString(i)) }
        }
    }
}

internal data class HeldEntry(val key: String, val pkg: String, val title: String, val at: Long, val release: Long)

/** Everything the service keeps between runs, on this phone only. */
internal class State {
    val days = LinkedHashMap<String, DayCount>()
    var focusStarted = 0L
    var focusUntil = 0L
    var breakUntil = 0L
    /** Packages this app suspended, so only those are ever unsuspended. */
    val suspended = HashSet<String>()
    /** Apps that joined a group by being installed after it, by group id. */
    val caught = HashMap<Long, MutableSet<String>>()
    /** Grayscale as it was before an app was grayed: [enabled, mode]. */
    var grayscaleSaved: IntArray? = null
    val held = ArrayList<HeldEntry>()
    var dndOn = false
    /**
     * Finished days from Android's usage statistics: the last week or so, for
     * the widget, and older ones until they are in the app's database.
     */
    val history = LinkedHashMap<String, JSONObject>()
    /** The day the app's database was last given what was measured, see [Report]. */
    var handedOver: String? = null

    fun focusActive(now: Long) = focusUntil > now
    fun breakActive(now: Long) = breakUntil > now

    fun day(date: String): DayCount = days.getOrPut(date) { DayCount(date) }.also {
        while (days.size > KEEP_DAYS) days.remove(days.keys.first())
    }

    fun toJson(): JSONObject = JSONObject().apply {
        put("days", JSONArray().also { a -> days.values.forEach { a.put(it.toJson()) } })
        put("focus_started", focusStarted)
        put("focus_until", focusUntil)
        put("break_until", breakUntil)
        put("suspended", JSONArray(suspended.toList()))
        put("caught", JSONObject().also { o -> caught.forEach { (k, v) -> o.put(k.toString(), JSONArray(v.toList())) } })
        grayscaleSaved?.let { put("grayscale_saved", JSONArray().put(it[0]).put(it[1])) }
        put("held", JSONArray().also { a ->
            held.forEach {
                a.put(JSONObject().put("key", it.key).put("package", it.pkg).put("title", it.title)
                    .put("at", it.at).put("release", it.release))
            }
        })
        put("dnd_on", dndOn)
        put("history", JSONObject().also { o -> history.forEach { (k, v) -> o.put(k, v) } })
        handedOver?.let { put("handed_over", it) }
    }

    companion object {
        const val KEEP_DAYS = 35

        fun fromJson(json: JSONObject): State = State().apply {
            json.optJSONArray("days")?.objects()?.map(DayCount::fromJson)?.forEach { days[it.date] = it }
            focusStarted = json.optLong("focus_started")
            focusUntil = json.optLong("focus_until")
            breakUntil = json.optLong("break_until")
            suspended.addAll(json.strings("suspended"))
            json.optJSONObject("caught")?.let { o ->
                o.keys().forEach { k -> k.toLongOrNull()?.let { caught[it] = o.strings(k).toMutableSet() } }
            }
            json.optJSONArray("grayscale_saved")?.let { grayscaleSaved = intArrayOf(it.optInt(0), it.optInt(1)) }
            json.optJSONArray("held")?.objects()?.forEach {
                held.add(HeldEntry(it.optString("key"), it.optString("package"), it.optString("title"),
                    it.optLong("at"), it.optLong("release")))
            }
            dndOn = json.optBoolean("dnd_on")
            json.optJSONObject("history")?.let { o -> o.keys().forEach { k -> o.optJSONObject(k)?.let { history[k] = it } } }
            handedOver = json.optString("handed_over").ifEmpty { null }
        }
    }
}

/**
 * The rules and the state, shared by the accessibility service, the
 * notification listener, the receiver and the widgets in this process.
 */
internal object Store {
    private const val TAG = "ZenosyneScreenTime"
    private val lock = Any()
    private var loaded = false
    private var planModified = -1L
    private var dirty = false
    private var lastSave = 0L

    @Volatile
    var rules: Rules = Rules()
        private set
    private var state = State()
    private val listeners = mutableListOf<() -> Unit>()

    fun dir(context: Context): File = File(context.filesDir, "screen-time").also { it.mkdirs() }

    fun init(context: Context) {
        synchronized(lock) {
            if (loaded) return
            loaded = true
            val file = File(dir(context), "state.json")
            state = try {
                if (file.exists()) State.fromJson(JSONObject(file.readText())) else State()
            } catch (error: Exception) {
                AppLog.w(context, TAG, "Could not read the screen-time state; starting afresh", error)
                State()
            }
        }
        reloadPlan(context)
    }

    /** Reads the plan again if the app wrote a new one. Returns whether it changed. */
    fun reloadPlan(context: Context): Boolean {
        val file = File(dir(context), "plan.json")
        val modified = if (file.exists()) file.lastModified() else 0L
        val changed = synchronized(lock) {
            if (modified == planModified) return false
            planModified = modified
            rules = try {
                if (file.exists()) PlanReader.read(file.readText()) ?: Rules() else Rules()
            } catch (error: Exception) {
                AppLog.w(context, TAG, "Could not read the screen-time plan", error)
                Rules()
            }
            true
        }
        if (changed) listeners.toList().forEach { runCatching(it) }
        return changed
    }

    fun onPlanChanged(listener: () -> Unit) = synchronized(lock) { listeners.add(listener) }
    fun removeListener(listener: () -> Unit) = synchronized(lock) { listeners.remove(listener) }

    fun <T> read(block: (State) -> T): T = synchronized(lock) { block(state) }

    fun <T> edit(block: (State) -> T): T = synchronized(lock) {
        dirty = true
        block(state)
    }

    /** Writes the state if it changed, at most every [minInterval] ms. */
    fun save(context: Context, minInterval: Long = 0) {
        val json = synchronized(lock) {
            val now = System.currentTimeMillis()
            if (!dirty || now - lastSave < minInterval) return
            dirty = false
            lastSave = now
            state.toJson().toString()
        }
        try {
            val target = File(dir(context), "state.json")
            val partial = File(target.path + ".part")
            partial.writeText(json)
            if (!partial.renameTo(target)) throw java.io.IOException("could not replace ${target.name}")
        } catch (error: Exception) {
            synchronized(lock) { dirty = true }
            AppLog.w(context, TAG, "Could not save the screen-time state", error)
        }
    }

    private val dateFormat = object : ThreadLocal<SimpleDateFormat>() {
        override fun initialValue() = SimpleDateFormat("yyyy-MM-dd", Locale.US)
    }

    fun date(at: Long): String = dateFormat.get()!!.format(at)
    fun today(): String = date(System.currentTimeMillis())

    fun weekday(at: Long): Int = Timetable.mondayIndex(Calendar.getInstance().apply { timeInMillis = at })

    fun startOfDay(at: Long): Long = Calendar.getInstance().apply {
        timeInMillis = at
        set(Calendar.HOUR_OF_DAY, 0); set(Calendar.MINUTE, 0); set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0)
    }.timeInMillis
}
