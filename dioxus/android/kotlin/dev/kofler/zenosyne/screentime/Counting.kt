package dev.kofler.zenosyne.screentime

/*
 * How long each website and app was open, from what the phone tells. Nothing
 * here touches Android, so scripts/test-screen-time.sh can run it on a plain JVM.
 */

/** What a browser's address bar shows. */
sealed interface Bar {
    data class At(val host: String, val path: String) : Bar

    /** No web address, as on a new tab. */
    object Empty : Bar

    /** It cannot be seen, as when it is scrolled away, or it is being typed in. */
    object Hidden : Bar
}

/**
 * The website open in the browser in front. The address bar is often scrolled
 * away, so the last address seen on each of a browser's screens is remembered.
 */
class SiteWatch {
    var site: Bar.At? = null
        private set

    /** When the address bar was last looked at. */
    var looked = 0L
        private set
    private var screen = ""
    private var entered = 0L
    /** Whether nothing is known yet about the screen just entered. */
    private var waiting = false
    /** The screen each browser was last on. */
    private val screens = HashMap<String, String>()
    private val last = HashMap<String, Bar.At>()

    /**
     * A window of the browser [pkg] came to the front. Its menus and dialogs
     * are windows too, but only an activity is another screen, like its settings.
     */
    fun enter(pkg: String, window: String?, now: Long) {
        val next = if (window != null && window.contains("Activity")) "$pkg/$window" else screens[pkg] ?: pkg
        if (next == screen) return
        screens[pkg] = next
        screen = next
        site = null
        entered = now
        waiting = true
    }

    /** Another app came to the front. */
    fun leave() {
        screen = ""
        site = null
        waiting = false
    }

    /** The open page is being left, and is not to be taken for the next one. */
    fun forget() {
        last.remove(screen)
        site = null
    }

    /** Takes in what the address bar shows, and tells whether the website changed. */
    fun saw(bar: Bar, now: Long): Boolean {
        val before = site
        looked = now
        when (bar) {
            is Bar.At -> {
                site = bar
                last[screen] = bar
                waiting = false
            }
            Bar.Empty -> {
                forget()
                waiting = false
            }
            // A page just opened shows its address at once. One come back to
            // may not, and is still the one that was left.
            Bar.Hidden -> if (waiting && now - entered >= SETTLE) {
                site = last[screen]
                waiting = false
            }
        }
        return site != before
    }

    /** Whether to look at the address bar without the browser having changed. */
    fun due(now: Long): Boolean = now - looked >= EVERY || (waiting && now - entered >= SETTLE)

    companion object {
        const val EVERY = 15_000L
        const val SETTLE = 2_000L
    }
}

/**
 * Time in each app, from Android's record of their screens coming and going.
 * [skip] are the packages whose time is not screen time.
 */
class AppSessions(
    private val skip: Set<String>,
    private val opened: (pkg: String, at: Long) -> Unit,
    private val used: (pkg: String, from: Long, to: Long) -> Unit,
) {
    private var current: String? = null
    private var screen: String? = null
    private var since = 0L
    private var lastClosed: String? = null
    private var lastEnd = 0L

    fun resumed(pkg: String, name: String?, at: Long) {
        if (current != pkg) {
            close(at)
            if (pkg in skip) return
            // Moving between an app's own screens is not opening it again.
            if (pkg != lastClosed || at - lastEnd >= 3_000) opened(pkg, at)
            current = pkg
            since = at
        }
        screen = name
    }

    /** One of an app's screens went away, which may not be the one in front. */
    fun paused(pkg: String, name: String?, at: Long) {
        if (current == pkg && (name == null || screen == null || name == screen)) close(at)
    }

    /** Nothing is in front any more, as when the screen turns off. */
    fun close(at: Long) {
        val open = current ?: return
        if (at > since) used(open, since, at)
        lastClosed = open
        lastEnd = at
        current = null
    }
}
