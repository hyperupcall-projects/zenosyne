package dev.kofler.zenosyne.screentime

import android.app.AppOpsManager
import android.app.usage.UsageEvents
import android.app.usage.UsageStatsManager
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.net.Uri
import android.os.Build
import android.os.Process
import android.view.inputmethod.InputMethodManager
import java.io.File
import java.io.FileOutputStream
import java.util.Calendar

/** One app's use on one day. */
internal class AppUsage {
    var ms = 0L
    var opens = 0
    val hours = LongArray(24)
}

/** A day of use as Android recorded it. */
internal class DayUsage {
    val apps = HashMap<String, AppUsage>()
    val hours = LongArray(24)
    var unlocks = 0
}

/** An app that can be opened from the launcher. */
internal data class InstalledApp(
    val pkg: String,
    val label: String,
    val category: String?,
    val system: Boolean,
    val browser: Boolean,
    val installed: Long,
)

/**
 * Android's usage statistics, and what the phone has installed. Reading
 * usage needs usage access; without it the service's own live count is used.
 */
internal object Usage {
    // UsageEvents.Event constants, some of them newer than the minimum SDK.
    private const val RESUMED = 1
    private const val PAUSED = 2
    private const val SCREEN_OFF = 16
    private const val KEYGUARD_SHOWN = 17
    private const val KEYGUARD_HIDDEN = 18
    private const val STOPPED = 23
    private const val SHUTDOWN = 26

    private val metaCache = HashMap<String, AppMeta?>()
    private var notCounted: Set<String>? = null
    private var browserSet: Set<String>? = null

    fun hasAccess(context: Context): Boolean {
        val ops = context.getSystemService(AppOpsManager::class.java)
        @Suppress("DEPRECATION")
        val mode = if (Build.VERSION.SDK_INT >= 29) {
            ops.unsafeCheckOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName)
        } else {
            ops.checkOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName)
        }
        return if (mode == AppOpsManager.MODE_DEFAULT) {
            context.checkCallingOrSelfPermission(android.Manifest.permission.PACKAGE_USAGE_STATS) ==
                PackageManager.PERMISSION_GRANTED
        } else mode == AppOpsManager.MODE_ALLOWED
    }

    /**
     * Use from [from] to [to], by local date ("yyyy-MM-dd"). Time on the
     * launcher, the system bars and keyboards is not screen time.
     */
    fun days(context: Context, from: Long, to: Long): Map<String, DayUsage> {
        val result = HashMap<String, DayUsage>()
        if (!hasAccess(context) || to <= from) return result
        val manager = context.getSystemService(UsageStatsManager::class.java) ?: return result
        val skip = notCounted(context)
        // Start a little early, so an app already open at `from` is seen opening.
        val events = manager.queryEvents(from - 3 * 3600_000L, to)
        val event = UsageEvents.Event()
        var current: String? = null
        var since = 0L
        var lastClosed: String? = null
        var lastEnd = 0L

        fun day(at: Long) = result.getOrPut(Store.date(at)) { DayUsage() }

        fun add(pkg: String, start: Long, end: Long) {
            var at = maxOf(start, from)
            val stop = minOf(end, to)
            while (at < stop) {
                val calendar = Calendar.getInstance().apply { timeInMillis = at }
                val hour = calendar.get(Calendar.HOUR_OF_DAY)
                calendar.set(Calendar.MINUTE, 0); calendar.set(Calendar.SECOND, 0); calendar.set(Calendar.MILLISECOND, 0)
                calendar.add(Calendar.HOUR_OF_DAY, 1)
                val until = minOf(stop, calendar.timeInMillis)
                val usage = day(at)
                val app = usage.apps.getOrPut(pkg) { AppUsage() }
                app.ms += until - at
                app.hours[hour] += until - at
                usage.hours[hour] += until - at
                at = until
            }
        }

        fun close(at: Long) {
            val open = current ?: return
            if (at > since) add(open, since, at)
            lastClosed = open
            lastEnd = at
            current = null
        }

        while (events.hasNextEvent()) {
            events.getNextEvent(event)
            val at = event.timeStamp
            val pkg = event.packageName ?: continue
            when (event.eventType) {
                RESUMED -> if (current != pkg) {
                    close(at)
                    if (pkg !in skip) {
                        // Moving between an app's own screens is not opening it again.
                        val reopened = pkg == lastClosed && at - lastEnd < 3_000
                        if (!reopened && at >= from) day(at).apps.getOrPut(pkg) { AppUsage() }.opens++
                        current = pkg
                        since = at
                    }
                }
                PAUSED, STOPPED -> if (current == pkg) close(at)
                SCREEN_OFF, KEYGUARD_SHOWN, SHUTDOWN -> close(at)
                KEYGUARD_HIDDEN -> if (at >= from) day(at).unlocks++
            }
        }
        // Whatever is still open is open now.
        if (current != null) close(to)
        return result
    }

    /** Today's use of each app so far, in ms. */
    fun today(context: Context): Map<String, Long> {
        val now = System.currentTimeMillis()
        return days(context, Store.startOfDay(now), now)[Store.date(now)]?.apps?.mapValues { it.value.ms } ?: emptyMap()
    }

    /** Launchers, the system UI and keyboards: never screen time, never blocked. */
    fun notCounted(context: Context): Set<String> = notCounted ?: run {
        val set = HashSet<String>()
        set.addAll(launchers(context))
        set.add("com.android.systemui")
        runCatching {
            context.getSystemService(InputMethodManager::class.java)?.inputMethodList?.forEach { set.add(it.packageName) }
        }
        set.also { notCounted = it }
    }

    fun launchers(context: Context): Set<String> = context.packageManager
        .queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME), 0)
        .map { it.activityInfo.packageName }.toSet()

    /** Apps that open web pages, and so may show a blocked site. */
    fun browsers(context: Context): Set<String> = browserSet ?: run {
        val flags = if (Build.VERSION.SDK_INT >= 23) PackageManager.MATCH_ALL else 0
        val found = context.packageManager
            .queryIntentActivities(Intent(Intent.ACTION_VIEW, Uri.parse("https://example.com")), flags)
            .map { it.activityInfo.packageName }
        (found + Browsers.KNOWN).toSet().also { browserSet = it }
    }

    /** Forgets cached app details, after an install or update. */
    fun forget(pkg: String? = null) {
        synchronized(metaCache) { if (pkg == null) metaCache.clear() else metaCache.remove(pkg) }
        notCounted = null
        browserSet = null
    }

    fun meta(context: Context, pkg: String): AppMeta? = synchronized(metaCache) {
        metaCache.getOrPut(pkg) {
            runCatching {
                val pm = context.packageManager
                val info = pm.getPackageInfo(pkg, 0)
                val app = info.applicationInfo ?: return@runCatching null
                AppMeta(category(app), info.firstInstallTime, isSystem(app))
            }.getOrNull()
        }
    }

    /** What an app is called, unless it is gone. */
    fun label(context: Context, pkg: String): String? = runCatching {
        val pm = context.packageManager
        pm.getApplicationInfo(pkg, 0).loadLabel(pm).toString()
    }.getOrNull()

    private fun isSystem(app: ApplicationInfo) =
        app.flags and ApplicationInfo.FLAG_SYSTEM != 0 && app.flags and ApplicationInfo.FLAG_UPDATED_SYSTEM_APP == 0

    @Suppress("DEPRECATION")
    private fun category(app: ApplicationInfo): String? {
        if (Build.VERSION.SDK_INT >= 26) {
            when (app.category) {
                ApplicationInfo.CATEGORY_GAME -> return "game"
                ApplicationInfo.CATEGORY_AUDIO -> return "audio"
                ApplicationInfo.CATEGORY_VIDEO -> return "video"
                ApplicationInfo.CATEGORY_IMAGE -> return "image"
                ApplicationInfo.CATEGORY_SOCIAL -> return "social"
                ApplicationInfo.CATEGORY_NEWS -> return "news"
                ApplicationInfo.CATEGORY_MAPS -> return "maps"
                ApplicationInfo.CATEGORY_PRODUCTIVITY -> return "productivity"
            }
        }
        return if (app.flags and ApplicationInfo.FLAG_IS_GAME != 0) "game" else null
    }

    /** Every app the launcher shows, with its icon saved beside the report. */
    fun installed(context: Context): List<InstalledApp> {
        val pm = context.packageManager
        val browsers = browsers(context)
        val seen = HashSet<String>()
        val icons = File(Store.dir(context), "icons").also { it.mkdirs() }
        return pm.queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0)
            .mapNotNull { resolved ->
                val pkg = resolved.activityInfo.packageName
                if (!seen.add(pkg)) return@mapNotNull null
                runCatching {
                    val info = pm.getPackageInfo(pkg, 0)
                    val app = info.applicationInfo ?: return@runCatching null
                    saveIcon(context, icons, pkg, info.lastUpdateTime)
                    InstalledApp(
                        pkg, app.loadLabel(pm).toString(), category(app), isSystem(app), pkg in browsers,
                        info.firstInstallTime,
                    )
                }.getOrNull()
            }
            .sortedBy { it.label.lowercase() }
    }

    private fun saveIcon(context: Context, dir: File, pkg: String, updated: Long) {
        val file = File(dir, "$pkg.png")
        if (file.exists() && file.lastModified() >= updated) return
        runCatching {
            val drawable = context.packageManager.getApplicationIcon(pkg)
            val size = 96
            val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
            drawable.setBounds(0, 0, size, size)
            drawable.draw(Canvas(bitmap))
            val partial = File(dir, "$pkg.png.part")
            FileOutputStream(partial).use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
            partial.renameTo(file)
        }
    }

    /** Apps that must never be blocked: calls, emergencies and the system. */
    fun essential(context: Context, pkg: String): Boolean =
        pkg == context.packageName || pkg in notCounted(context) || pkg in ESSENTIAL ||
            pkg.contains("dialer") || pkg.contains("incallui") || pkg.contains("emergency")

    private val ESSENTIAL = setOf(
        "com.android.settings", "com.android.phone", "com.android.server.telecom",
        "com.google.android.dialer", "com.android.dialer", "com.samsung.android.incallui",
        "com.android.emergency", "com.google.android.apps.safetyhub",
        "com.google.android.permissioncontroller", "com.android.permissioncontroller",
        "com.android.packageinstaller", "com.google.android.packageinstaller",
        "moe.shizuku.privileged.api",
    )
}
