package dev.kofler.zenosyne.screentime

import android.accessibilityservice.AccessibilityService
import android.graphics.Rect
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo

/**
 * Counts the short videos scrolled past in Reels, Shorts, TikTok and the
 * like, and notices when their viewer is open.
 *
 * A short-video viewer is a pager showing one video at a time across most of
 * the screen. A video is counted when such a pager settles on an item it was
 * not on before. Instagram, YouTube and Snapchat name their viewer, so the
 * rest of those apps (the feed, messages) is never counted; TikTok is a
 * viewer throughout, and Facebook is recognised by the pager's shape alone.
 */
internal class ShortVideoTracker {
    /** The app id (`instagram`, …) whose viewer is open, if one is. */
    var viewer: String? = null
        private set
    var viewerPackage: String? = null
        private set
    /** Videos since the viewer opened. */
    var streak = 0
        private set
    private var index = -1
    private var signature: String? = null
    private var lastCheck = 0L

    /** Called for every event from a short-video app. Returns whether a video was counted. */
    fun onEvent(service: AccessibilityService, event: AccessibilityEvent, pkg: String, rules: Rules): Boolean {
        val app = appOf(pkg) ?: return false
        if (!rules.shortVideos.enabled || app !in rules.shortVideos.apps) {
            leave()
            return false
        }
        val now = System.currentTimeMillis()
        if (event.eventType == AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED ||
            (event.eventType == AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED && now - lastCheck > 1_000)
        ) {
            lastCheck = now
            val open = viewerOpen(service, app, pkg)
            if (open && viewer == null) return enter(app, pkg)
            if (!open && viewer != null && app != "facebook") leave()
        }
        if (event.eventType != AccessibilityEvent.TYPE_VIEW_SCROLLED) return false
        val source = event.source ?: return false
        if (!fillsScreen(service, source)) return false
        val single = event.fromIndex >= 0 && event.fromIndex == event.toIndex
        if (app == "facebook") {
            // Facebook names nothing: a one-item, full-screen pager is its viewer.
            if (event.fromIndex >= 0 && event.toIndex > event.fromIndex + 1) {
                leave()
                return false
            }
            if (single && viewer == null) return enter(app, pkg).also { index = event.fromIndex }
        }
        if (viewer == null) return false
        if (single) {
            if (event.fromIndex == index) return false
            index = event.fromIndex
            return count()
        }
        if (event.fromIndex >= 0) return false
        // No item positions: tell videos apart by what the page says.
        val text = signature(source)
        if (text.isEmpty() || text == signature) return false
        signature = text
        return count()
    }

    fun leave() {
        viewer = null
        viewerPackage = null
        streak = 0
        index = -1
        signature = null
    }

    private fun enter(app: String, pkg: String): Boolean {
        viewer = app
        viewerPackage = pkg
        streak = 0
        index = -1
        signature = null
        // The video it opens on is watched too.
        return count()
    }

    private fun count(): Boolean {
        streak++
        return true
    }

    private fun viewerOpen(service: AccessibilityService, app: String, pkg: String): Boolean {
        if (app == "tiktok") return true
        if (app == "facebook") return viewer != null
        val root = Browsers.windowOf(service, pkg) ?: return false
        val ids = VIEWER_IDS[app] ?: return false
        return ids.any { id ->
            runCatching { root.findAccessibilityNodeInfosByViewId("$pkg:id/$id") }.getOrNull()
                ?.any { it.isVisibleToUser } == true
        }
    }

    private fun fillsScreen(service: AccessibilityService, node: AccessibilityNodeInfo): Boolean {
        val bounds = Rect()
        node.getBoundsInScreen(bounds)
        val height = service.resources.displayMetrics.heightPixels
        return bounds.height() >= height * 0.6
    }

    private fun signature(node: AccessibilityNodeInfo): String {
        val parts = ArrayList<String>()
        val queue = ArrayDeque<AccessibilityNodeInfo>()
        queue.add(node)
        var visited = 0
        while (queue.isNotEmpty() && visited < 60 && parts.size < 6) {
            val next = queue.removeFirst()
            visited++
            if (next.isVisibleToUser) {
                (next.text ?: next.contentDescription)?.toString()?.trim()
                    ?.takeIf { it.length in 2..200 && !it.all(Char::isDigit) }
                    ?.let(parts::add)
            }
            for (i in 0 until next.childCount) next.getChild(i)?.let(queue::add)
        }
        return parts.joinToString("\u0000")
    }

    companion object {
        private val PACKAGES = mapOf(
            "com.instagram.android" to "instagram", "com.instagram.lite" to "instagram",
            "com.google.android.youtube" to "youtube", "app.revanced.android.youtube" to "youtube",
            "com.zhiliaoapp.musically" to "tiktok", "com.ss.android.ugc.trill" to "tiktok",
            "com.facebook.katana" to "facebook", "com.facebook.lite" to "facebook",
            "com.snapchat.android" to "snapchat",
        )

        /** The view ids each app's short-video viewer has. */
        private val VIEWER_IDS = mapOf(
            "instagram" to listOf("clips_viewer_view_pager", "clips_viewer_container"),
            "youtube" to listOf("reel_recycler", "reel_player_page_container", "reel_watch_player"),
            "snapchat" to listOf("spotlight_container", "spotlight_view_pager"),
        )

        fun appOf(pkg: String): String? = PACKAGES[pkg]

        fun isWholeApp(app: String) = app == "tiktok"

        val packages: Set<String> get() = PACKAGES.keys
    }
}
