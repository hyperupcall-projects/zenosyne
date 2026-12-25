package dev.kofler.zenosyne.fitness

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import java.io.File
import java.io.FileNotFoundException

/** Lets another app read a picture or a route that was shared with it, and nothing else. */
class SharedFiles : ContentProvider() {
    private fun file(uri: Uri): File {
        val name = uri.lastPathSegment.orEmpty()
        val file = File(directory(context!!), name)
        if (name.isEmpty() || name.contains('/') || name.startsWith(".") || !file.isFile) throw FileNotFoundException("No such file")
        return file
    }

    override fun onCreate() = true
    override fun getType(uri: Uri) = if (uri.lastPathSegment.orEmpty().endsWith(".png")) "image/png" else "application/octet-stream"
    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        if (mode != "r") throw SecurityException("Shared files are read-only")
        return ParcelFileDescriptor.open(file(uri), ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?, args: Array<out String>?, sort: String?): Cursor {
        val file = file(uri)
        val columns = projection ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        return MatrixCursor(columns).apply {
            addRow(columns.map { when (it) { OpenableColumns.DISPLAY_NAME -> file.name; OpenableColumns.SIZE -> file.length(); else -> null } })
        }
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun delete(uri: Uri, selection: String?, args: Array<out String>?) = 0
    override fun update(uri: Uri, values: ContentValues?, selection: String?, args: Array<out String>?) = 0

    companion object {
        /** Rust writes what is to be shared here: `share_file` in `device.rs`. */
        fun directory(context: Context) = File(context.cacheDir, "zenosyne/fitness-share")

        fun address(context: Context, file: File): Uri {
            require(file.parentFile?.canonicalFile == directory(context).canonicalFile) { "That file is not to be shared." }
            return Uri.Builder().scheme("content").authority("${context.packageName}.fitness").appendPath(file.name).build()
        }
    }
}
