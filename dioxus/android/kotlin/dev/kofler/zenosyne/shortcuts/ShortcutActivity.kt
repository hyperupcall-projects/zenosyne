package dev.kofler.zenosyne.shortcuts

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import org.json.JSONObject
import java.io.File

/**
 * What the launcher's shortcuts start: holding Zenosyne's icon offers New
 * event, New task, New time block and Record workout (res/xml/shortcuts.xml).
 * This records which one was picked, then brings the app forward, and
 * `dioxus/src/app/shortcut.rs` opens the creation sheet on that tab, or the
 * Fitness Tracker. The Fitness Tracker's notifications open it this way too.
 */
class ShortcutActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null) {
            request()?.let { request -> runCatching { record(request) } }
            packageManager.getLaunchIntentForPackage(packageName)?.let { launch ->
                // The launcher's own intent, so this resumes the task the app is in.
                startActivity(launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
        }
        finish()
        @Suppress("DEPRECATION")
        overridePendingTransition(0, 0)
    }

    private fun request(): JSONObject? {
        val kind = intent.getStringExtra(EXTRA_KIND) ?: return null
        if (kind !in KINDS) return null
        val request = JSONObject().put("kind", kind).put("at", System.currentTimeMillis())
        for (key in listOf("day", "id", "calendar")) {
            intent.getStringExtra(key)?.let { request.put(key, it) }
        }
        return request
    }

    private fun record(request: JSONObject) {
        val pending = File(filesDir, "$REQUEST_FILE.pending")
        pending.writeText(request.toString())
        // Publish only after writing the whole file for the Rust reader.
        check(pending.renameTo(File(filesDir, REQUEST_FILE)))
    }

    companion object {
        const val EXTRA_KIND = "kind"
        /** Read and deleted by Rust. */
        const val REQUEST_FILE = "create-shortcut"
        private val KINDS = setOf("event", "task", "block", "workout", "fitness", "widget-day", "widget-event")
    }
}
