package dev.dioxus.main

import android.content.res.Configuration
import android.os.Bundle
import android.webkit.WebView
import dev.kofler.zenosyne.opening.Opening
import kotlin.math.roundToInt

// Replaces the one `dx` generates (see `application.android_main_activity` in
// Dioxus.toml). Dioxus's own classes need this name.
typealias BuildConfig = dev.kofler.zenosyne.BuildConfig

class MainActivity : WryActivity() {
    private var page: WebView? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        Opening.dress(this)
        super.onCreate(savedInstanceState)
    }

    override fun onWebViewCreate(webView: WebView) {
        page = webView
        Opening.dress(webView)
    }

    // The phone's dark mode, font size and so on, changed while the app is open.
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        val page = page ?: return
        Opening.dress(page)
        // A WebView only takes this over when it is made.
        page.settings.textZoom = (newConfig.fontScale * 100).roundToInt()
    }
}
