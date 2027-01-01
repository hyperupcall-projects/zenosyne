package dev.kofler.zenosyne.screentime

import android.accessibilityservice.AccessibilityService
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityWindowInfo

/**
 * Reads the address a browser shows. Browsers name their address bar in
 * their own way; most Chromium browsers call it `url_bar` under their own
 * package, Firefox has its own names, and the rest are found by looking
 * for an address-like text near the top of the window.
 */
internal object Browsers {
    val KNOWN = listOf(
        "com.android.chrome", "com.chrome.beta", "com.chrome.dev", "com.chrome.canary",
        "org.chromium.chrome", "com.brave.browser", "com.microsoft.emmx", "com.vivaldi.browser",
        "com.kiwibrowser.browser", "app.vanadium.browser", "com.opera.browser", "com.opera.mini.native",
        "com.sec.android.app.sbrowser", "org.mozilla.firefox", "org.mozilla.firefox_beta", "org.mozilla.fenix",
        "org.mozilla.focus", "org.mozilla.klar", "com.duckduckgo.mobile.android", "com.ecosia.android",
        "org.mozilla.fennec_fdroid", "io.github.forkmaintainers.iceraven",
    )

    /** Address bar ids, tried with the browser's own package in front. */
    private val OWN_IDS = listOf(
        "url_bar", "url_field", "location_bar_edit_text", "mozac_browser_toolbar_url_view",
        "omnibarTextInput", "search_box", "address_bar_edit_text",
    )

    /** Ids some browsers give without a package (Firefox's newer toolbar). */
    private val BARE_IDS = listOf("ADDRESSBAR_URL_BOX")

    /** What the address bar of [pkg] shows. Typing in it is not visiting a site. */
    fun read(service: AccessibilityService, pkg: String): Bar {
        val root = windowOf(service, pkg) ?: return Bar.Hidden
        var empty = false
        for (id in OWN_IDS.map { "$pkg:id/$it" } + BARE_IDS) {
            val nodes = runCatching { root.findAccessibilityNodeInfosByViewId(id) }.getOrNull() ?: continue
            for (node in nodes) {
                if (node.isFocused) return Bar.Hidden
                address(node)?.let { return it }
                if (node.isVisibleToUser) empty = true
            }
        }
        return search(root) ?: if (empty) Bar.Empty else Bar.Hidden
    }

    private fun address(node: AccessibilityNodeInfo): Bar.At? =
        node.text?.toString()?.let(Sites::split)?.let { (host, path) -> Bar.At(host, path) }

    /** The root of [pkg]'s own window, not an overlay drawn over it. */
    fun windowOf(service: AccessibilityService, pkg: String): AccessibilityNodeInfo? {
        runCatching {
            for (window in service.windows) {
                if (window.type != AccessibilityWindowInfo.TYPE_APPLICATION) continue
                val root = window.root ?: continue
                if (root.packageName?.toString() == pkg) return root
            }
        }
        return service.rootInActiveWindow?.takeIf { it.packageName?.toString() == pkg }
    }

    /** An address-looking text in the top quarter of the window, breadth first. */
    private fun search(root: AccessibilityNodeInfo): Bar? {
        val bounds = android.graphics.Rect()
        root.getBoundsInScreen(bounds)
        val top = bounds.top + bounds.height() / 4
        val queue = ArrayDeque<AccessibilityNodeInfo>()
        queue.add(root)
        var visited = 0
        while (queue.isNotEmpty() && visited < 120) {
            val node = queue.removeFirst()
            visited++
            val id = node.viewIdResourceName.orEmpty().lowercase()
            if (id.contains("url") || id.contains("address") || id.contains("omnibox") || id.contains("location")) {
                node.getBoundsInScreen(bounds)
                if (bounds.top <= top) {
                    if (node.isFocused) return Bar.Hidden
                    address(node)?.let { return it }
                }
            }
            for (i in 0 until node.childCount) node.getChild(i)?.let(queue::add)
        }
        return null
    }
}
