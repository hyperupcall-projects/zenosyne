package dev.kofler.zenosyne.screentime

import java.text.SimpleDateFormat
import java.util.Locale
import java.util.TimeZone

/** Run with scripts/test-screen-time.sh; no Android runtime or network needed. */
fun main() {
    TimeZone.setDefault(TimeZone.getTimeZone("Europe/Berlin"))
    fun at(text: String): Long = SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.US).parse(text)!!.time
    var checks = 0
    fun check(condition: Boolean, what: String) {
        checks++
        if (!condition) throw AssertionError(what)
    }

    // 2030-11-04 is a Monday.
    val weekdays = List(7) { day -> if (day < 5) listOf(intArrayOf(9 * 60, 17 * 60)) else emptyList() }
    val work = Timetable(1, "Work", null, weekdays)
    check(work.isOpen(at("2030-11-04 09:00")), "open at nine")
    check(!work.isOpen(at("2030-11-04 08:59")), "closed before nine")
    check(!work.isOpen(at("2030-11-04 17:00")), "closed at five")
    check(!work.isOpen(at("2030-11-09 10:00")), "closed on Saturday")
    check(work.nextChange(at("2030-11-04 08:00")) == at("2030-11-04 09:00"), "opens next at nine")
    check(work.nextChange(at("2030-11-04 10:00")) == at("2030-11-04 17:00"), "closes next at five")
    check(work.nextChange(at("2030-11-08 18:00")) == at("2030-11-11 09:00"), "over the weekend")
    check(work.closesAt(at("2030-11-04 10:00")) == at("2030-11-04 17:00"), "closes at five")
    check(work.closesAt(at("2030-11-04 18:00")) == null, "already closed")

    // A block past midnight, in its own time zone.
    val night = Timetable(2, "Night", "UTC", List(7) { day -> if (day == 6) listOf(intArrayOf(22 * 60, 31 * 60)) else emptyList() })
    check(night.isOpen(at("2030-11-04 07:30")), "Sunday's night runs into Monday, 06:30 UTC")
    check(!night.isOpen(at("2030-11-04 08:30")), "and ends at 07:00 UTC")
    check(night.isOpen(at("2030-11-03 23:30")), "22:30 UTC on Sunday")

    // A group's own state.
    val rules = Rules(
        groups = listOf(
            Group(id = 7, name = "Social", apps = setOf("com.instagram.android"), sites = listOf("reddit.com", "youtube.com/shorts"),
                limits = List(7) { 30 }, openLimit = 3, createdMs = at("2030-11-01 00:00"), newCategories = setOf("social"),
                excluded = setOf("com.excluded")),
            Group(id = 8, name = "Games", apps = setOf("com.game"), scheduleMode = ScheduleMode.DURING, timetables = listOf(1)),
            Group(id = 9, name = "Evenings", apps = setOf("com.tv"), scheduleMode = ScheduleMode.OUTSIDE, timetables = listOf(3)),
        ),
        timetables = mapOf(1L to work, 3L to Timetable(3, "Evening", null, List(7) { listOf(intArrayOf(18 * 60, 22 * 60)) })),
    )
    val monday = 0
    val social = rules.group(7)!!
    val noon = at("2030-11-04 12:00")
    check(rules.groupBlock(social, Used(29 * 60_000L), noon, monday) == null, "under the limit")
    check(rules.groupBlock(social, Used(30 * 60_000L), noon, monday) == Reason.LIMIT, "at the limit")
    check(rules.groupBlock(social, Used(30 * 60_000L, extensions = 1), noon, monday) == null, "five more minutes")
    check(rules.groupBlock(social, Used(0, opens = 3), noon, monday) == Reason.OPENS, "out of opens")
    check(rules.groupBlock(social.copy(pausedUntil = noon + 1), Used(), noon, monday) == Reason.PAUSED, "paused")
    check(rules.groupBlock(social.copy(blocked = true), Used(), noon, monday) == Reason.ALWAYS, "always")
    check(rules.groupBlock(social.copy(enabled = false), Used(99 * 60_000L), noon, monday) == null, "switched off")
    check(rules.groupBlock(rules.group(8)!!, Used(), noon, monday) == Reason.SCHEDULE, "games during work")
    check(rules.groupBlock(rules.group(8)!!, Used(), at("2030-11-04 18:00"), monday) == null, "games after work")
    check(rules.groupBlock(rules.group(9)!!, Used(), noon, monday) == Reason.SCHEDULE, "TV only in the evening")
    check(rules.groupBlock(rules.group(9)!!, Used(), at("2030-11-04 19:00"), monday) == null, "TV in the evening")

    // Membership: chosen apps, sites, and apps installed later.
    val newSocial = AppMeta("social", at("2030-11-02 00:00"), system = false)
    check(social.hasApp("com.bereal", newSocial), "a new social app is caught")
    check(!social.hasApp("com.bereal", newSocial.copy(installedMs = at("2030-10-01 00:00"))), "an older one is not")
    check(!social.hasApp("com.bereal", newSocial.copy(category = "game")), "nor another category")
    check(!social.hasApp("com.excluded", newSocial), "nor one taken out")
    check(!social.hasApp("com.bereal", newSocial.copy(system = true)), "nor a system app")
    check(rules.groupsOf("com.android.chrome", null, "old.reddit.com", "r/kotlin").map { it.id } == listOf(7L), "a site's group")
    check(rules.groupsOf("com.android.chrome", null, "youtube.com", "watch").isEmpty(), "not every page of a site")
    check(rules.groupsOf("com.android.chrome", null, "m.youtube.com", "shorts/x").map { it.id } == listOf(7L), "a path's pages")

    // Address bars.
    check(Sites.split("https://www.Reddit.com/r/kotlin?x=1") == ("reddit.com" to "r/kotlin"), "an address")
    check(Sites.split("reddit.com") == ("reddit.com" to ""), "a bare host")
    check(Sites.split("search for cats") == null, "a search")
    check(Sites.split("localhost:8080/") == ("localhost" to ""), "localhost")
    check(!Sites.matches("reddit.com", "notreddit.com", ""), "not a lookalike")
    check(!Sites.matches("youtube.com/shorts", "youtube.com", "shortsx"), "not a longer path")

    // Focus.
    check(rules.focusBlocks("com.instagram.android", null, null, ""), "focus blocks every group by default")
    check(!rules.focusBlocks("com.whatsapp", null, null, ""), "but not other apps")
    val allowlist = rules.copy(focus = Focus(allowlist = true, allowed = setOf("com.whatsapp")))
    check(allowlist.focusBlocks("com.random", null, null, ""), "an allowlist blocks the rest")
    check(!allowlist.focusBlocks("com.whatsapp", null, null, ""), "but not what it allows")
    val someGroups = rules.copy(focus = Focus(groups = listOf(8)))
    check(!someGroups.focusBlocks("com.instagram.android", null, null, ""), "only the chosen groups")

    // Targets.
    check(rules.covers(Targets(groups = listOf(7)), "com.instagram.android", null), "a group's app")
    check(rules.covers(Targets(apps = setOf("com.x")), "com.x", null), "a chosen app")
    check(!rules.covers(Targets(), "com.x", null), "nothing chosen")
    check(rules.covers(Targets(all = true), "com.x", null), "every app")

    // When the rules next change: work opening, a pause ending.
    val paused = rules.copy(groups = rules.groups.map { if (it.id == 7L) it.copy(pausedUntil = at("2030-11-04 08:30")) else it })
    check(paused.nextChange(at("2030-11-04 08:00")) == at("2030-11-04 08:30"), "a pause ends first")
    check(rules.nextChange(at("2030-11-04 08:00")) == at("2030-11-04 09:00"), "work opens")

    // Scheduled notifications.
    val held = HeldSchedule(enabled = true, deliveries = listOf(18 * 60, 8 * 60, 12 * 60 + 30))
    check(Deliveries.releaseAt(held, rules, at("2030-11-04 09:00")) == at("2030-11-04 12:30"), "the next delivery")
    check(Deliveries.releaseAt(held, rules, at("2030-11-04 19:00")) == at("2030-11-05 08:00"), "tomorrow's first")
    check(Deliveries.holding(held, rules, noon), "holding")
    val workOnly = held.copy(timetables = listOf(1))
    check(!Deliveries.holding(workOnly, rules, at("2030-11-04 18:00")), "not outside work")
    check(Deliveries.releaseAt(workOnly, rules, at("2030-11-04 16:00")) == at("2030-11-04 17:00"), "released when work ends")
    check(Deliveries.holds(held, "com.whatsapp"), "every app is held")
    check(!Deliveries.holds(held.copy(apps = setOf("com.whatsapp")), "com.whatsapp"), "except the listed ones")
    check(Deliveries.holds(held.copy(holdAll = false, apps = setOf("com.x")), "com.x"), "or only the listed ones")
    check(Deliveries.releaseAt(held.copy(deliveries = emptyList()), rules, noon) == null, "no deliveries")

    check(durationLabel(0) == "0m" && durationLabel(30_000) == "<1m" && durationLabel(65 * 60_000L) == "1h 5m", "durations")
    check(secondsLabel(8_400) == "8s" && secondsLabel(65_000) == "1:05", "seconds")
    check(clockLabel(at("2030-11-04 17:05"), true) == "17:05", "24-hour clock")
    check(clockLabel(at("2030-11-04 17:05"), false) == "5:05 PM", "12-hour clock")
    check(clockLabel(at("2030-11-04 00:30"), false) == "12:30 AM", "midnight")
    // The website in front, as the address bar comes and goes.
    val brave = "com.brave.browser"
    val tabs = "org.chromium.chrome.browser.ChromeTabbedActivity"
    val news = Bar.At("news.com", "")
    val shop = Bar.At("shop.com", "")
    val watch = SiteWatch()
    watch.enter(brave, tabs, 0)
    check(watch.saw(news, 0) && watch.site == news, "a site is seen")
    check(!watch.saw(Bar.Hidden, 5_000) && watch.site == news, "scrolling the bar away keeps the site")
    check(!watch.due(19_999) && watch.due(20_000), "the bar is looked at every 15 seconds")
    watch.leave()
    check(watch.site == null, "no site in another app")
    watch.enter(brave, tabs, 30_000)
    watch.saw(Bar.Hidden, 30_000)
    check(watch.site == null, "the bar may still be about to show")
    check(!watch.due(31_999) && watch.due(32_000), "so it is looked at again soon")
    check(watch.saw(Bar.Hidden, 32_000) && watch.site == news, "the page that was left is still open")
    check(!watch.due(33_000), "and then only every 15 seconds")
    watch.enter(brave, "android.widget.PopupWindow", 34_000)
    check(watch.site == news, "a menu is not another screen")
    watch.enter(brave, "org.chromium.chrome.browser.settings.SettingsActivity", 40_000)
    watch.saw(Bar.Hidden, 42_000)
    check(watch.site == null, "the browser's settings are no site")
    watch.enter(brave, tabs, 50_000)
    watch.saw(Bar.Hidden, 52_000)
    check(watch.site == news, "the tab is back after them")
    check(watch.saw(Bar.Empty, 60_000) && watch.site == null, "a new tab is no site")
    watch.leave()
    watch.enter(brave, tabs, 70_000)
    watch.saw(Bar.Hidden, 75_000)
    check(watch.site == null, "nor after coming back to it")
    watch.saw(shop, 80_000)
    watch.forget()
    watch.saw(Bar.Hidden, 95_000)
    check(watch.site == null, "a page that was left is not taken for the next")

    // Time in apps, from Android's record of their screens.
    val time = HashMap<String, Long>()
    val opens = ArrayList<String>()
    val sessions = AppSessions(setOf("launcher"), { pkg, _ -> opens.add(pkg) }, { pkg, from, to -> time[pkg] = (time[pkg] ?: 0L) + to - from })
    sessions.resumed(brave, "Tabs", 0)
    sessions.paused(brave, "Tabs", 10_000)
    sessions.resumed(brave, "Settings", 10_100)
    sessions.paused(brave, "Tabs", 10_600)
    sessions.paused(brave, "Settings", 20_000)
    sessions.resumed("launcher", "Home", 20_000)
    sessions.resumed(brave, "Tabs", 30_000)
    sessions.close(40_000)
    sessions.close(50_000)
    check(time == hashMapOf(brave to 29_900L), "an app keeps counting between its own screens: $time")
    check(opens == listOf(brave, brave), "which is not opening it again")

    println("Screen time rules: $checks checks passed")
}
