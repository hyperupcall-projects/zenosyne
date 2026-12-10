package dev.kofler.zenosyne.input

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.widget.Toast
import org.json.JSONObject
import java.io.File

/** Copies the share while Android still grants this activity access to it. */
class ShareActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState != null || intent.action != Intent.ACTION_SEND) {
            finish()
            return
        }
        val share = intent
        Thread {
            val result = runCatching { receive(share) }
            runOnUiThread {
                if (isFinishing || isDestroyed) return@runOnUiThread
                if (result.isSuccess) {
                    packageManager.getLaunchIntentForPackage(packageName)?.let { launch ->
                        startActivity(launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                    }
                } else {
                    Toast.makeText(this, result.exceptionOrNull()?.message ?: "Cannot open the shared item", Toast.LENGTH_LONG).show()
                }
                finish()
            }
        }.start()
    }

    private fun receive(share: Intent) {
        val clip = share.clipData?.takeIf { it.itemCount > 0 }?.getItemAt(0)
        when (share.type) {
            "text/plain" -> {
                val text = share.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()
                    ?.takeIf { it.isNotBlank() } ?: clip?.text?.toString()
                require(!text.isNullOrBlank()) { "There is no text to share" }
                val title = share.getCharSequenceExtra(Intent.EXTRA_SUBJECT)?.takeIf { it.isNotBlank() }
                    ?: share.getCharSequenceExtra(Intent.EXTRA_TITLE)
                queue("json") { file ->
                    file.writeText(JSONObject().put("text", text).put("title", title?.toString()).toString())
                }
            }
            "image/png", "image/jpeg", "image/webp", "image/*" -> {
                @Suppress("DEPRECATION")
                val uri = share.getParcelableExtra<Uri>(Intent.EXTRA_STREAM) ?: clip?.uri ?: share.data
                require(uri != null && uri.scheme == "content") { "There is no readable picture to share" }
                queue("image") { copyPicture(this, uri, it) }
            }
            else -> error("Share text, a link, or a PNG, JPEG or WebP picture")
        }
    }

    private fun queue(extension: String, write: (File) -> Unit) {
        val directory = File(filesDir, "incoming-shares")
        if (!directory.isDirectory) directory.mkdirs()
        check(directory.isDirectory) { "Cannot open the share folder" }
        val pending = File.createTempFile("share-", ".pending", directory)
        try {
            write(pending)
            // Publish only after writing the whole file for the Rust reader.
            check(pending.renameTo(File(directory, "${pending.nameWithoutExtension}.$extension"))) {
                "Cannot open the shared item"
            }
        } finally {
            pending.delete()
        }
    }
}
