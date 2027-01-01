package dev.kofler.zenosyne.screentime

import android.accessibilityservice.AccessibilityService
import android.app.KeyguardManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.view.accessibility.AccessibilityEvent
import dev.kofler.zenosyne.AppLog
import dev.kofler.zenosyne.NotificationIds
import java.util.Calendar
import java.util.concurrent.Executors

/**
 * Screen time's eyes and hands. It sees which app is open, which website a
 * browser shows and when short videos are scrolled; it counts time against
 * the groups' limits, covers what is blocked, and shows the nudges. Being an
 * accessibility service, it keeps running while the app is closed.
 */
class ScreenTimeService : AccessibilityService() {
    private val handler = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor()
    private lateinit var overlays: Overlays
    private val videos = ShortVideoTracker()
    private var launchers: Set<String> = emptySet()
    private var browsers: Set<String> = emptySet()
    private val labels = HashMap<String, String>()

    private var foreground: String? = null
    private val watch = SiteWatch()
    private val site get() = watch.site
    /** The groups the open app or site is in, to count each opening once. */
    private var currentGroups: Set<Long> = emptySet()
    /** Groups whose open-limit let this opening through. */
    private val allowedGroups = HashSet<Long>()
    private var today = ""
    private var screenOn = true
    private var unlocked = true
    private var lastTick = 0L
    private var lastSlow = 0L
    private var lastSeed = 0L
    private var lastBack = 0L
    private var sessionStart = 0L
    private var sessionNudges = 0
    private var videoNudges = 0
    private var activeSince = 0L
    private var screenOffAt = 0L
    /** The block already counted for this visit, so a block is counted once. */
    private var countedBlock: String? = null
    private val recentOpens = HashMap<String, ArrayDeque<Long>>()
    private val opensNudged = HashMap<String, Long>()
    /** Apps let through the pause before opening, until then. */
    private val passes = HashMap<String, Long>()
    private var gray = false

    private val tick = object : Runnable {
        override fun run() {
            try {
                onTick()
            } catch (error: Exception) {
                AppLog.e(this@ScreenTimeService, TAG, "Screen time tick failed", error)
            }
            if (screenOn) handler.postDelayed(this, 1_000)
        }
    }

    private val planListener: () -> Unit = { handler.post { refresh() } }

    private val screenReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val now = System.currentTimeMillis()
            when (intent.action) {
                Intent.ACTION_SCREEN_OFF -> {
                    onTick()
                    screenOn = false
                    screenOffAt = now
                    overlays.setPill(null, true)
                    worker.execute { Store.save(this@ScreenTimeService) }
                }
                Intent.ACTION_SCREEN_ON -> {
                    screenOn = true
                    unlocked = !keyguardLocked()
                    if (now - screenOffAt > IDLE_RESET) {
                        activeSince = now
                        sessionStart = now
                        sessionNudges = 0
                    }
                    lastTick = now
                    handler.removeCallbacks(tick)
                    handler.post(tick)
                }
                Intent.ACTION_USER_PRESENT -> {
                    unlocked = true
                    lastTick = now
                    refresh()
                }
            }
        }
    }

    private val packageReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val pkg = intent.data?.schemeSpecificPart ?: return
            Usage.forget(pkg)
            launchers = Usage.launchers(this@ScreenTimeService)
            if (intent.action == Intent.ACTION_PACKAGE_ADDED && !intent.getBooleanExtra(Intent.EXTRA_REPLACING, false)) {
                worker.execute { catchNewApp(pkg) }
            }
        }
    }

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
        Store.init(this)
        overlays = Overlays(this)
        launchers = Usage.launchers(this)
        browsers = Usage.browsers(this)
        val now = System.currentTimeMillis()
        today = Store.today()
        screenOn = getSystemService(PowerManager::class.java).isInteractive
        unlocked = !keyguardLocked()
        activeSince = now
        sessionStart = now
        lastTick = now
        // Grayscale left on by an earlier run is this service's to put back.
        gray = Store.read { it.grayscaleSaved != null }
        register(screenReceiver, IntentFilter().apply {
            addAction(Intent.ACTION_SCREEN_ON)
            addAction(Intent.ACTION_SCREEN_OFF)
            addAction(Intent.ACTION_USER_PRESENT)
        })
        register(packageReceiver, IntentFilter().apply {
            addAction(Intent.ACTION_PACKAGE_ADDED)
            addAction(Intent.ACTION_PACKAGE_REPLACED)
            addAction(Intent.ACTION_PACKAGE_REMOVED)
            addDataScheme("package")
        })
        Store.onPlanChanged(planListener)
        worker.execute {
            seed()
            Background.reconcile(this)
        }
        try {
            pickUp(now)
        } catch (error: Exception) {
            AppLog.w(this, TAG, "Could not tell which app is open", error)
        }
        handler.post(tick)
        AppLog.i(this, TAG, "Screen time service connected")
    }

    /** Starts with the app that is open already, which is not opened again. */
    private fun pickUp(now: Long) {
        val pkg = rootInActiveWindow?.packageName?.toString() ?: return
        if (foreground != null || ignored(pkg, null)) return
        foreground = pkg
        applyGrayscale(pkg)
        if (pkg in launchers) return
        if (pkg in browsers) {
            watch.enter(pkg, null, now)
            readUrl(pkg, now, evaluateAfter = false)
        }
        currentGroups = groupsHere(pkg).map { it.id }.toSet()
        allowedGroups.addAll(currentGroups)
    }

    private fun register(receiver: BroadcastReceiver, filter: IntentFilter) {
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(receiver, filter, Context.RECEIVER_NOT_EXPORTED)
        else registerReceiver(receiver, filter)
    }

    override fun onInterrupt() {}

    override fun onDestroy() {
        instance = null
        handler.removeCallbacks(tick)
        runCatching { unregisterReceiver(screenReceiver) }
        runCatching { unregisterReceiver(packageReceiver) }
        Store.removeListener(planListener)
        if (::overlays.isInitialized) overlays.hideAll()
        if (gray) Grayscale.set(this, false)
        Store.save(this)
        worker.shutdown()
        super.onDestroy()
    }

    fun post(block: () -> Unit) = handler.post(block)

    /** Looks again at the open app, after the rules or the state changed. */
    fun refresh() {
        browsers = Usage.browsers(this)
        foreground?.let { applyGrayscale(it) }
        evaluate(System.currentTimeMillis(), opened = false)
    }

    private fun keyguardLocked() = getSystemService(KeyguardManager::class.java).isKeyguardLocked

    // ------------------------------------------------------------------ events

    override fun onAccessibilityEvent(event: AccessibilityEvent) {
        val pkg = event.packageName?.toString() ?: return
        val now = System.currentTimeMillis()
        try {
            when (event.eventType) {
                AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED -> {
                    if (ignored(pkg, event.className?.toString())) return
                    val window = event.className?.toString()
                    if (pkg != foreground) onForeground(pkg, window, now)
                    else if (pkg in browsers) {
                        watch.enter(pkg, window, now)
                        readUrl(pkg, now)
                    }
                    if (ShortVideoTracker.appOf(pkg) != null) onVideoEvent(event, pkg, now)
                }
                AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED -> {
                    if (pkg != foreground) return
                    if (pkg in browsers && now - watch.looked > 400) readUrl(pkg, now)
                    if (ShortVideoTracker.appOf(pkg) != null) onVideoEvent(event, pkg, now)
                }
                AccessibilityEvent.TYPE_VIEW_SCROLLED -> {
                    if (pkg == foreground && ShortVideoTracker.appOf(pkg) != null) onVideoEvent(event, pkg, now)
                }
            }
        } catch (error: Exception) {
            AppLog.w(this, TAG, "Could not handle an event from $pkg", error)
        }
    }

    /** Windows that do not change which app is in front: overlays, the shade, keyboards. */
    private fun ignored(pkg: String, className: String?): Boolean {
        if (pkg == packageName && className?.startsWith("android.") == true) return true
        if (pkg == "com.android.systemui") return true
        return pkg in Usage.notCounted(this) && pkg !in launchers
    }

    private fun onForeground(pkg: String, window: String?, now: Long) {
        onTick()
        foreground = pkg
        watch.leave()
        videos.leave()
        sessionStart = now
        sessionNudges = 0
        videoNudges = 0
        countedBlock = null
        allowedGroups.clear()
        applyGrayscale(pkg)
        if (pkg in launchers) {
            currentGroups = emptySet()
            if (overlays.fullKey != "break") overlays.hideFull()
            overlays.setPill(null, true)
            return
        }
        if (pkg in browsers) {
            watch.enter(pkg, window, now)
            readUrl(pkg, now, evaluateAfter = false)
        }
        if (!Usage.essential(this, pkg)) {
            Store.edit { state -> state.day(today).apps.getOrPut(pkg) { LongArray(2) }[1]++ }
            noteOpen(pkg, now)
        }
        enterGroups(now)
        evaluate(now, opened = true)
    }

    private fun readUrl(pkg: String, now: Long, evaluateAfter: Boolean = true) {
        if (!watch.saw(Browsers.read(this, pkg), now)) return
        countedBlock = null
        // Away from every website, its groups are not left until the next one.
        if (site != null) enterGroups(now)
        if (evaluateAfter) evaluate(now, opened = false)
    }

    /** The groups that the open app, or the site it shows, is in. */
    private fun groupsHere(pkg: String) =
        Store.rules.groupsOf(pkg, Usage.meta(this, pkg), site?.host, site?.path.orEmpty())

    /** Counts an opening of each group the app or site has newly entered. */
    private fun enterGroups(now: Long) {
        val pkg = foreground ?: return
        val rules = Store.rules
        val groups = groupsHere(pkg)
        val ids = groups.map { it.id }.toSet()
        val weekday = Store.weekday(now)
        for (group in groups) {
            if (group.id in currentGroups) continue
            val used = Store.read { it.days[today]?.used(group.id) ?: Used() }
            if (rules.groupBlock(group, used, now, weekday) != null) continue
            Store.edit { state -> state.day(today).group(group.id)[1]++ }
            allowedGroups.add(group.id)
        }
        currentGroups = ids
    }

    private fun noteOpen(pkg: String, now: Long) {
        val rules = Store.rules
        val nudges = rules.nudges
        val limit = nudges.opens ?: return
        if (!nudges.enabled || !rules.covers(nudges.targets, pkg, Usage.meta(this, pkg))) return
        val window = nudges.opensWindow * 60_000L
        val queue = recentOpens.getOrPut(pkg) { ArrayDeque() }
        queue.addLast(now)
        while (queue.isNotEmpty() && queue.first() < now - window) queue.removeFirst()
        if (queue.size >= limit && now - (opensNudged[pkg] ?: 0L) > window) {
            opensNudged[pkg] = now
            nudge("Back to ${label(pkg)} again?",
                "That's ${queue.size} times in the last ${nudges.opensWindow} minutes. What were you looking for?")
        }
    }

    private fun onVideoEvent(event: AccessibilityEvent, pkg: String, now: Long) {
        val rules = Store.rules
        if (!videos.onEvent(this, event, pkg, rules)) {
            if (videos.viewer != null) evaluate(now, opened = false)
            return
        }
        Store.edit { state -> state.day(today).videos.getOrPut(pkg) { LongArray(2) }[0]++ }
        val nudges = rules.nudges
        val every = nudges.videos
        if (nudges.enabled && every != null && every > 0 && rules.covers(nudges.targets, pkg, Usage.meta(this, pkg)) &&
            videos.streak >= (videoNudges + 1) * every
        ) {
            videoNudges++
            nudge("${videos.streak} videos in a row", "Still choosing each one? This might be a good place to stop.")
        }
        evaluate(now, opened = false)
    }

    // -------------------------------------------------------------------- time

    private fun onTick() {
        val now = System.currentTimeMillis()
        val elapsed = (now - lastTick).coerceIn(0, 5_000)
        lastTick = now
        val date = Store.today()
        if (date != today) {
            today = date
            currentGroups = emptySet()
            allowedGroups.clear()
            worker.execute { seed() }
        }
        val pkg = foreground
        if (screenOn && unlocked && pkg != null && pkg !in launchers && elapsed > 0) accrue(pkg, elapsed)
        if (screenOn && unlocked && pkg != null && pkg in browsers && watch.due(now)) readUrl(pkg, now, evaluateAfter = false)
        if (!screenOn) return
        if (Store.read { it.focusUntil in 1..now && it.focusStarted > 0 }) worker.execute { Background.reconcile(this) }
        startBreakIfDue(now)
        evaluate(now, opened = false)
        warnings()
        sessionNudge(now)
        pill(now)
        if (now - lastSlow > 30_000) {
            lastSlow = now
            worker.execute {
                Store.reloadPlan(this)
                if (now - lastSeed > 15 * 60_000L) seed()
                Background.reconcile(this)
            }
        }
    }

    private fun accrue(pkg: String, elapsed: Long) {
        val host = site?.host
        val groups = groupsHere(pkg)
        val hour = Calendar.getInstance().get(Calendar.HOUR_OF_DAY)
        Store.edit { state ->
            val day = state.day(today)
            day.apps.getOrPut(pkg) { LongArray(2) }[0] += elapsed
            day.hours[hour] += elapsed
            if (host != null) day.sites[host] = (day.sites[host] ?: 0L) + elapsed
            for (group in groups) day.group(group.id)[0] += elapsed
            if (videos.viewer != null && videos.viewerPackage == pkg) {
                day.videos.getOrPut(pkg) { LongArray(2) }[1] += elapsed
            }
        }
    }

    /**
     * Starts today's counts from Android's usage statistics, which also saw
     * what happened before the service was running.
     */
    private fun seed() {
        lastSeed = System.currentTimeMillis()
        if (!Usage.hasAccess(this)) return
        val now = System.currentTimeMillis()
        val usage = Usage.days(this, Store.startOfDay(now), now)[Store.date(now)] ?: return
        val rules = Store.rules
        Store.edit { state ->
            val day = state.day(Store.date(now))
            for ((pkg, app) in usage.apps) {
                val count = day.apps.getOrPut(pkg) { LongArray(2) }
                count[0] = maxOf(count[0], app.ms)
                count[1] = maxOf(count[1], app.opens.toLong())
            }
            for (group in rules.groups) {
                var ms = 0L
                var opens = 0L
                for ((pkg, app) in usage.apps) {
                    if (group.hasApp(pkg, Usage.meta(this, pkg))) {
                        ms += app.ms
                        opens += app.opens
                    }
                }
                ms += day.sites.filterKeys { group.hasSite(it, "") }.values.sum()
                val count = day.group(group.id)
                count[0] = maxOf(count[0], ms)
                count[1] = maxOf(count[1], opens)
            }
        }
    }

    private fun catchNewApp(pkg: String) {
        val meta = Usage.meta(this, pkg) ?: return
        if (Usage.essential(this, pkg)) return
        val caught = Store.rules.groups.filter { it.catches(pkg, meta) }
        if (caught.isEmpty()) return
        Store.edit { state -> caught.forEach { state.caught.getOrPut(it.id) { HashSet() }.add(pkg) } }
        Store.save(this)
        Background.reconcile(this)
    }

    // --------------------------------------------------------------- decisions

    /** Covers the open app or site if something blocks it, and uncovers it if not. */
    private fun evaluate(now: Long, opened: Boolean) {
        if (!::overlays.isInitialized) return
        val pkg = foreground ?: return
        if (!screenOn || overlays.fullKey == "urge") return
        // Nothing is drawn over the lock screen; it shows again once unlocked.
        if (!unlocked || pkg in launchers || Usage.essential(this, pkg)) {
            if (overlays.fullKey != null) overlays.hideFull()
            return
        }
        val rules = Store.rules
        val meta = Usage.meta(this, pkg)
        val host = site?.host
        val path = site?.path.orEmpty()
        val (breakUntil, focusActive, focusUntil) = Store.read { Triple(it.breakUntil, it.focusActive(now), it.focusUntil) }
        val day = Store.read { it.days[today] }

        if (breakUntil > now && rules.breaks.enabled && rules.covers(rules.breaks.targets, pkg, meta)) {
            overlays.showBreak(breakUntil, rules.breaks.skippable,
                onSkip = { endBreak() }, onDone = { endBreak() })
            return
        }
        if (focusActive && rules.focusBlocks(pkg, meta, host, path)) {
            val name = if (host != null && !rules.focus.allowlist && rules.groups.none { it.hasApp(pkg, meta) }) host else label(pkg)
            showBlock("focus:$pkg:$host", Reason.FOCUS, null, name, host != null,
                "Focus session", "Until ${clockLabel(focusUntil, rules.twentyFourHour)}. ${label(pkg)} can wait.")
            return
        }
        val weekday = Store.weekday(now)
        var strongest: Pair<Group, Reason>? = null
        for (group in rules.groupsOf(pkg, meta, host, path)) {
            val used = day?.used(group.id) ?: Used()
            var reason = rules.groupBlock(group, used, now, weekday)
            // An opening let through keeps going; the limit is on the next one.
            if (reason == Reason.OPENS && group.id in allowedGroups) reason = null
            if (reason != null && (strongest == null || reason.ordinal < strongest.second.ordinal)) strongest = group to reason
        }
        if (strongest != null) {
            val (group, reason) = strongest
            val bySite = host != null && !group.hasApp(pkg, meta)
            val name = if (bySite) host!! else label(pkg)
            val used = day?.used(group.id) ?: Used()
            val (title, detail) = describe(group, reason, used, name, now, weekday, rules)
            showBlock("group:${group.id}:$reason:$pkg:${if (bySite) host else ""}", reason, group, name, bySite, title, detail)
            return
        }
        if (blockVideos(pkg, now, rules, day)) return
        if (opened && rules.urges.pauseBeforeOpen && rules.covers(rules.urges.pauseTargets, pkg, meta) && (passes[pkg] ?: 0L) < now) {
            val opens = day?.apps?.get(pkg)?.get(1)?.toInt() ?: 0
            overlays.showPause(label(pkg), rules.urges.pauseSeconds, (opens - 1).coerceAtLeast(0),
                onOpen = {
                    passes[pkg] = System.currentTimeMillis() + rules.urges.graceMinutes.coerceAtLeast(1) * 60_000L
                    overlays.hideFull()
                },
                onLeave = { leave() })
            return
        }
        val key = overlays.fullKey
        if (key != null && key != "pause") overlays.hideFull()
    }

    private fun describe(group: Group, reason: Reason, used: Used, name: String, now: Long, weekday: Int, rules: Rules): Pair<String, String> {
        val clock = { at: Long -> clockLabel(at, rules.twentyFourHour) }
        return when (reason) {
            Reason.ALWAYS -> "$name is blocked" to "It's in ${group.name}, which you chose to block."
            Reason.PAUSED -> {
                val until = group.pausedUntil ?: now
                val sameDay = Store.date(until) == Store.date(now)
                "$name is paused" to "${group.name} is paused until ${if (sameDay) clock(until) else "${clock(until)} on ${Store.date(until)}"}."
            }
            Reason.SCHEDULE -> {
                val tables = group.timetables.mapNotNull { rules.timetables[it] }
                if (group.scheduleMode == ScheduleMode.DURING) {
                    val open = tables.firstOrNull { it.isOpen(now) }
                    val closes = open?.closesAt(now)
                    "Not during ${open?.name ?: "this time"}" to
                        ("${group.name} is blocked during ${open?.name ?: "its timetable"}" + (closes?.let { " until ${clock(it)}." } ?: "."))
                } else {
                    val opens = tables.mapNotNull { it.nextChange(now) }.minOrNull()
                    "Not right now" to ("${group.name} is only allowed during ${tables.joinToString(", ") { it.name }}" +
                        (opens?.let { ", from ${clock(it)}." } ?: "."))
                }
            }
            Reason.LIMIT -> {
                val limit = group.limitOn(weekday) ?: 0
                val total = limit + used.extensions * Rules.EXTENSION_MINUTES
                "Time's up for ${group.name}" to "You've used ${durationLabel(used.ms)} of your ${durationLabel(total * 60_000L)} today. It starts again tomorrow."
            }
            Reason.OPENS -> "No opens left" to "${group.name} can be opened ${group.openLimit} ${if (group.openLimit == 1) "time" else "times"} a day."
            else -> "$name is blocked" to ""
        }
    }

    private fun showBlock(key: String, reason: Reason, group: Group?, name: String, bySite: Boolean, title: String, detail: String) {
        val rules = Store.rules
        val pkg = foreground ?: return
        if (countedBlock != key) {
            countedBlock = key
            Store.edit { state ->
                val day = state.day(today)
                day.block(if (bySite) site?.host ?: pkg else pkg)
                if (reason == Reason.FOCUS) day.focusBlocked++
            }
        }
        val actions = mutableListOf<OverlayAction>()
        if (bySite) actions.add(OverlayAction("Go back", primary = true) { goBack() })
        actions.add(OverlayAction(if (bySite) "Close ${label(pkg)}" else "Close $name", primary = !bySite) { leave() })
        if (reason == Reason.LIMIT && group != null) {
            val used = Store.read { it.days[today]?.used(group.id) ?: Used() }
            val left = group.extensions - used.extensions
            if (left > 0) actions.add(OverlayAction("${Rules.EXTENSION_MINUTES} more minutes") { extend(group) })
        }
        if (rules.urges.surfing) actions.add(OverlayAction("Ride the urge") { surf(name) })
        val blocked = Store.read { it.days[today]?.blocked?.get(if (bySite) site?.host ?: pkg else pkg) ?: 0 }
        val note = if (blocked > 1) "Blocked $blocked times today" else null
        overlays.showBlock(key, title, detail, note, actions)
    }

    private fun blockVideos(pkg: String, now: Long, rules: Rules, day: DayCount?): Boolean {
        val viewer = videos.viewer ?: return false
        if (videos.viewerPackage != pkg) return false
        val limit = rules.shortVideos.dailyLimit
        val count = day?.videoCount(listOf(pkg)) ?: 0L
        val over = limit != null && count > limit
        if (!rules.shortVideos.block && !over) return false
        val message = if (rules.shortVideos.block) "Short videos are blocked" else "That's your $limit short videos for today"
        if (ShortVideoTracker.isWholeApp(viewer)) {
            showBlock("videos:$pkg", Reason.ALWAYS, null, label(pkg), false, message,
                "${label(pkg)} is all short videos, so it stays closed.")
            return true
        }
        if (now - lastBack > 1_500) {
            lastBack = now
            performGlobalAction(GLOBAL_ACTION_BACK)
            overlays.toast(message)
            Store.edit { state -> state.day(today).block("$pkg:videos") }
            videos.leave()
        }
        return true
    }

    private fun leave() {
        overlays.hideFull()
        performGlobalAction(GLOBAL_ACTION_HOME)
    }

    private fun goBack() {
        watch.forget()
        countedBlock = null
        overlays.hideFull()
        performGlobalAction(GLOBAL_ACTION_BACK)
        handler.postDelayed({ foreground?.let { if (it in browsers) readUrl(it, System.currentTimeMillis()) } }, 600)
    }

    private fun extend(group: Group) {
        Store.edit { state -> state.day(today).group(group.id)[2]++ }
        overlays.hideFull()
        countedBlock = null
        evaluate(System.currentTimeMillis(), opened = false)
    }

    private fun surf(name: String) {
        val rules = Store.rules
        overlays.hideFull()
        overlays.showUrge(rules.urges.seconds, name,
            onDone = { Store.edit { state -> state.day(today).urges++ } },
            onLeave = { leave() })
    }

    private fun startBreakIfDue(now: Long) {
        val rules = Store.rules
        val breaks = rules.breaks
        if (!breaks.enabled || !unlocked) return
        if (Store.read { it.breakActive(now) }) return
        val pkg = foreground ?: return
        if (pkg in launchers || Usage.essential(this, pkg)) return
        if (now - activeSince < breaks.afterMinutes * 60_000L) return
        if (!rules.covers(breaks.targets, pkg, Usage.meta(this, pkg))) return
        Store.edit { state ->
            state.breakUntil = now + breaks.breakSeconds * 1000L
            state.day(today).breaks++
        }
    }

    private fun endBreak() {
        Store.edit { it.breakUntil = 0 }
        activeSince = System.currentTimeMillis()
        overlays.hideFull()
        evaluate(System.currentTimeMillis(), opened = false)
    }

    private fun warnings() {
        val rules = Store.rules
        val weekday = Store.weekday(System.currentTimeMillis())
        val day = Store.read { it.days[today] } ?: return
        for (group in rules.groups) {
            if (!group.enabled || group.blocked) continue
            val limit = group.limitOn(weekday) ?: continue
            val used = Store.read { day.used(group.id) }
            val left = (limit + used.extensions * Rules.EXTENSION_MINUTES) * 60_000L - used.ms
            val due = group.warnings.filter { left > 0 && left <= it * 60_000L }
                .filter { "${group.id}:$it:${used.extensions}" !in day.warned }
            if (due.isNotEmpty()) {
                Store.edit { due.forEach { day.warned.add("${group.id}:$it:${used.extensions}") } }
                val minutes = (left + 59_999) / 60_000
                Alerts.post(this, Alerts.LIMITS, NotificationIds.limit(group.id),
                    "$minutes ${if (minutes == 1L) "minute" else "minutes"} left on ${group.name}",
                    "You've used ${durationLabel(used.ms)} of your daily limit.")
            }
            val endKey = "${group.id}:0:${used.extensions}"
            if (left <= 0 && endKey !in day.warned) {
                Store.edit { day.warned.add(endKey) }
                Alerts.post(this, Alerts.LIMITS, NotificationIds.limit(group.id),
                    "Time's up for ${group.name}", "Its apps and sites are blocked until tomorrow.")
            }
        }
    }

    private fun sessionNudge(now: Long) {
        val rules = Store.rules
        val nudges = rules.nudges
        val every = nudges.sessionMinutes ?: return
        val pkg = foreground ?: return
        if (!nudges.enabled || every <= 0 || pkg in launchers || Usage.essential(this, pkg) || !unlocked) return
        if (!rules.covers(nudges.targets, pkg, Usage.meta(this, pkg))) return
        val minutes = (now - sessionStart) / 60_000
        if (minutes >= (sessionNudges + 1L) * every) {
            sessionNudges++
            nudge("$minutes minutes on ${label(pkg)}", "Still doing what you came to do?")
        }
    }

    private fun nudge(title: String, text: String) {
        Store.edit { state -> state.day(today).nudges++ }
        Alerts.post(this, Alerts.NUDGES, Alerts.ID_NUDGE, title, text)
    }

    private fun pill(now: Long) {
        val pkg = foreground
        if (pkg == null || pkg in launchers || !unlocked || overlays.showingFull || Usage.essential(this, pkg)) {
            overlays.setPill(null, true)
            return
        }
        val rules = Store.rules
        val meta = Usage.meta(this, pkg)
        val day = Store.read { it.days[today] }
        val lines = ArrayList<String>()
        val inViewer = videos.viewer != null && videos.viewerPackage == pkg
        val videosToday = day?.videoCount(listOf(pkg)) ?: 0L
        val mindful = rules.mindful
        if (mindful.enabled && rules.covers(mindful.targets, pkg, meta)) {
            val parts = ArrayList<String>()
            if (mindful.session) parts.add("open ${durationLabel(now - sessionStart)}")
            if (mindful.today) parts.add("${durationLabel(day?.apps?.get(pkg)?.get(0) ?: 0L)} today")
            if (mindful.videos && videosToday > 0) parts.add("$videosToday ${if (videosToday == 1L) "video" else "videos"}")
            lines.add((listOf(label(pkg)) + parts).joinToString(" · "))
            if (mindful.messages.isNotEmpty()) {
                lines.add(mindful.messages[(((now - sessionStart) / 60_000) % mindful.messages.size).toInt()])
            }
        }
        if (rules.shortVideos.enabled && rules.shortVideos.overlay && inViewer) {
            val watched = day?.videos?.get(pkg)
            val each = watched?.let { if (it[0] > 0) it[1] / it[0] else null }
            lines.add(buildString {
                append("${videos.streak} in a row · $videosToday today")
                if (each != null) append(" · ${secondsLabel(each)} each")
            })
        }
        overlays.setPill(lines.takeIf { it.isNotEmpty() }?.joinToString("\n"), mindful.top)
    }

    private fun applyGrayscale(pkg: String) {
        val rules = Store.rules
        val want = rules.grayscaleEnabled && pkg !in launchers &&
            rules.covers(rules.grayscale, pkg, Usage.meta(this, pkg))
        if (want == gray || !Grayscale.allowed(this)) return
        gray = want
        worker.execute { Grayscale.set(this, want) }
    }

    private fun label(pkg: String): String = labels.getOrPut(pkg) {
        runCatching { packageManager.getApplicationInfo(pkg, 0).loadLabel(packageManager).toString() }
            .getOrDefault(pkg.substringAfterLast('.'))
    }

    companion object {
        private const val TAG = "ZenosyneScreenTime"
        /** Screen off this long ends a session and resets continuous use. */
        private const val IDLE_RESET = 2 * 60_000L

        @Volatile
        var instance: ScreenTimeService? = null
            private set
    }
}
