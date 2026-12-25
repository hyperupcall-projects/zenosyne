package dev.kofler.zenosyne.fitness

import android.content.Context
import android.os.SystemClock
import dev.kofler.zenosyne.AppLog
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * The Rust side of the Fitness Tracker (`core/src/fitness/service.rs`), which
 * knows what the numbers mean. The service and the app's page share it, as
 * both are in one process.
 */
internal object Engine {
    /** Times are the clock's as it was when the process began, so that setting the clock leaves a recording alone. */
    private val epoch = System.currentTimeMillis() - SystemClock.elapsedRealtime()

    fun now(): Long = epoch + SystemClock.elapsedRealtime()

    /** The time of a measurement, which Android gives in nanoseconds since the phone started. */
    fun at(elapsedNanos: Long): Long {
        val at = epoch + elapsedNanos / 1_000_000
        // Some sensors count from something else.
        return if (at in now() - 3_600_000..now()) at else now()
    }

    fun ask(context: Context, request: JSONObject): JSONObject {
        System.loadLibrary("main")
        val answer = JSONObject(nativeAnswer(context.filesDir.absolutePath, request.toString()))
        answer.optString("error").takeIf { it.isNotEmpty() }?.let { error(it) }
        return answer
    }

    fun feed(context: Context, events: JSONArray): JSONObject =
        ask(context, JSONObject().put("do", "feed").put("events", events))

    fun event(kind: String): JSONObject = JSONObject().put("k", kind)

    private external fun nativeAnswer(files: String, request: String): String

    /** The settings, as Rust published them. */
    fun plan(context: Context): Plan = Plan(
        runCatching { JSONObject(File(context.filesDir, "fitness/plan.json").readText()) }
            .onFailure { AppLog.w(context, TAG, "Could not read the fitness plan", it) }
            .getOrDefault(JSONObject()),
    )

    const val TAG = "ZenosyneFitness"
}

/** What of the settings is the phone's to keep. */
internal class Plan(json: JSONObject) {
    private val device = json.optJSONObject("device") ?: JSONObject()
    private val voice = json.optJSONObject("settings")?.optJSONObject("voice") ?: JSONObject()

    val countSteps = device.optBoolean("count_steps")
    val recordAlone = device.optBoolean("record_alone")
    val heartSensor: String = device.optString("heart_sensor")
    val aloud: String = voice.optString("aloud", "headphones")
    val quietInCalls = voice.optBoolean("quiet_in_calls", true)
}
