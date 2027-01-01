package dev.dioxus.main

import android.os.Bundle
import android.webkit.WebView
import dev.kofler.zenosyne.opening.Opening

// Replaces the one `dx` generates (see `application.android_main_activity` in
// Dioxus.toml). Dioxus's own classes need this name.
typealias BuildConfig = dev.kofler.zenosyne.BuildConfig

class MainActivity : WryActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        Opening.dress(this)
        super.onCreate(savedInstanceState)
    }

    override fun onWebViewCreate(webView: WebView) = Opening.dress(webView)
}
