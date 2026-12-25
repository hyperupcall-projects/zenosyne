package dev.kofler.zenosyne.fitness

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import dev.kofler.zenosyne.AppLog
import org.json.JSONObject

/** What Rust asks of the phone (`dioxus/src/fitness/device.rs`). */
object Fitness {
    @JvmStatic fun run(context: Context, input: String): String = try {
        val request = JSONObject(input)
        (answer(context, request) ?: JSONObject()).toString()
    } catch (error: Exception) {
        AppLog.w(context, Engine.TAG, "Android could not do what the fitness page asked", error)
        JSONObject().put("error", error.message ?: "Android could not do that.").toString()
    }

    private fun answer(context: Context, request: JSONObject): JSONObject? {
        when (val op = request.getString("op")) {
            "status" -> return Access.status(context)
            "record" -> FitnessService.start(context, FitnessService.RECORD)
            "recover" -> FitnessService.start(context, FitnessService.RECOVER)
            "poke" -> FitnessService.poke()
            "steps" -> FitnessService.count(context)
            "ask" -> {
                Asked.begin(request.getString("token"))
                context.startActivity(Intent(context, FitnessActivity::class.java)
                    .putExtra("token", request.getString("token")).putExtra("request", request.toString())
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
            "poll" -> return Asked.poll(request.getString("token"))
            "scan" -> HeartScan.start(context)
            "scanned" -> return HeartScan.state()
            "stop_scan" -> HeartScan.stop(context)
            "pair" -> FitnessService.pair(request.getString("address"))
            "screen" -> (context as? Activity)?.let {
                Screen.set(it, request.getBoolean("lock"), request.getBoolean("volume"))
            }
            "exports" -> Exports.sync(context, request.getBoolean("wanted"))
            "export_soon" -> Exports.soon(context)
            "write" -> Exports.write(context, request)
            "tile" -> return OfflineMaps.tile(context, request)
            "maps" -> return OfflineMaps.look(context, request.getString("folder"))
            else -> error("Unknown request $op")
        }
        return null
    }
}

/** Goes on counting steps after the phone was restarted or the app updated. */
class FitnessReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        try {
            FitnessService.count(context)
        } catch (error: Exception) {
            AppLog.e(context, Engine.TAG, "Could not go on counting steps", error)
        }
    }
}
