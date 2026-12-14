package dev.kofler.zenosyne

import android.content.Context
import android.util.Log
import java.io.PrintWriter
import java.io.StringWriter

/** Keeps Android receiver and service diagnostics alongside the Rust app log. */
internal object AppLog {
    fun i(context: Context, tag: String, message: String) = record(context, Log.INFO, tag, message, null)
    fun w(context: Context, tag: String, message: String, error: Throwable? = null) =
        record(context, Log.WARN, tag, message, error)
    fun e(context: Context, tag: String, message: String, error: Throwable) =
        record(context, Log.ERROR, tag, message, error)

    private fun record(context: Context, priority: Int, tag: String, message: String, error: Throwable?) {
        val trace = error?.let { exception ->
            StringWriter().apply { exception.printStackTrace(PrintWriter(this)) }.toString()
        }.orEmpty()
        Log.println(priority, tag, if (trace.isEmpty()) message else "$message\n$trace")
        try {
            System.loadLibrary("main")
            nativeRecord(context.filesDir.absolutePath, priority, tag, message, trace)
        } catch (failure: LinkageError) {
            Log.w("Zenosyne", "Could not load the file logger", failure)
        }
    }

    private external fun nativeRecord(filesDir: String, priority: Int, tag: String, message: String, trace: String)
}
