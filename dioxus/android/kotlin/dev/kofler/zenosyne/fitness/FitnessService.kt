package dev.kofler.zenosyne.fitness

import android.annotation.SuppressLint
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.location.GnssStatus
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.PowerManager
import dev.kofler.zenosyne.AppLog
import dev.kofler.zenosyne.NotificationIds
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * Listens to the phone's sensors while a workout is recorded, and to its step
 * counter all day if that is on. It keeps nothing itself: what it hears goes
 * to [Engine], and it shows and says what comes back.
 *
 * One service does both, since a service that already runs may begin to use
 * the position, while a new one may not be started from the background.
 */
class FitnessService : Service() {
    private lateinit var thread: HandlerThread
    /** Everything but Android's own calls happens on its thread. */
    private lateinit var handler: Handler
    private val sensors by lazy { getSystemService(SensorManager::class.java) }
    private val voice by lazy { Voice(applicationContext) }
    @Volatile private var recording: Recording? = null
    private var counting = false
    private var steps = Triple(0, 10_000, 0)

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        thread = HandlerThread("fitness").apply { start() }
        handler = Handler(thread.looper)
        Notices.ensureChannels(this)
        current = this
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Without an intent, Android ended the app and brings the service back.
        val action = intent?.action ?: RESTART
        // Android wants to see a notification at once.
        val position = recording != null || action == RECORD || action == RECOVER ||
            (action == RESTART && Access.background(this))
        if (!(foreground(position) || (position && foreground(false)))) { stopSelf(); return START_NOT_STICKY }
        handler.post {
            try {
                when (action) {
                    RECORD -> begin()
                    PAUSE -> recording?.feed(Engine.event("pause"))
                    RESUME -> recording?.feed(Engine.event("resume"))
                    RECOVER -> recover()
                    RESTART -> if (Access.background(this)) recover() else if (File(filesDir, "fitness/recording.jsonl").exists())
                        Notices.done(this, "Your workout was interrupted", "Open Zenosyne to go on with it.")
                }
                countSteps()
            } catch (error: Exception) {
                AppLog.e(this, Engine.TAG, "The fitness service failed at $action", error)
            }
            settle()
        }
        return START_STICKY
    }

    override fun onDestroy() {
        current = null
        handler.post {
            recording?.close()
            recording = null
            if (counting) sensors.unregisterListener(dayListener)
            voice.close()
            thread.quitSafely()
        }
        super.onDestroy()
    }

    /** Shows the notification, with the kinds of work that go on. Returns whether Android let it. */
    private fun foreground(position: Boolean): Boolean {
        val notification = recording?.notification() ?: if (position) Notices.recording(this, "Fitness Tracker", "Getting ready", "")
            else Notices.steps(this, steps.first, steps.second, steps.third)
        val location = position && Access.location(this)
        val health = Build.VERSION.SDK_INT >= 34 && Access.steps(this)
        val type = (if (location) ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION else 0) or
            (if (health) ServiceInfo.FOREGROUND_SERVICE_TYPE_HEALTH else 0)
        return try {
            if (Build.VERSION.SDK_INT >= 29 && type != 0) startForeground(NotificationIds.FITNESS, notification, type)
            else startForeground(NotificationIds.FITNESS, notification)
            true
        } catch (error: Exception) {
            AppLog.w(this, Engine.TAG, "Android does not let the fitness service run now", error)
            false
        }
    }

    /** Ends the service once there is nothing left for it to do. */
    private fun settle() {
        if (recording != null) return
        if (counting) {
            foreground(false)
            return
        }
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun begin() {
        if (recording == null) recording = Recording()
    }

    /** Android ended the app in the middle of something, or the phone was restarted. */
    private fun recover() {
        if (recording != null || !Access.location(this)) return
        val reply = Engine.ask(this, JSONObject().put("do", "recover").put("at", Engine.now()))
        if (reply.has("phase")) {
            begin()
            recording?.feed()
        }
    }

    // --------------------------------------------------------------- recording

    /** Everything that listens while there is a recording. */
    @SuppressLint("MissingPermission") // Each is checked in Access.
    private inner class Recording : LocationListener {
        private val locations = getSystemService(LocationManager::class.java)
        private val plan = Engine.plan(this@FitnessService)
        private val lock = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "zenosyne:workout").apply { setReferenceCounted(false) }
        private var pressure: Float? = null
        private var counted = -1L
        private var open = true
        private var shown = Triple("Fitness Tracker", "Getting ready", "")
        private var satellites = -1

        private val heart = HeartSensor(applicationContext,
            onState = { state -> handler.post { feed(Engine.event("heart_sensor").put("state", state)) } },
            onBeat = { bpm -> handler.post { feed(Engine.event("heart").put("bpm", bpm)) } })

        private val listener = object : SensorEventListener {
            override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit
            override fun onSensorChanged(event: SensorEvent) {
                when (event.sensor.type) {
                    Sensor.TYPE_PRESSURE -> pressure = event.values[0]
                    Sensor.TYPE_STEP_COUNTER -> {
                        val total = event.values[0].toLong()
                        val new = if (counted < 0 || total < counted) 0 else total - counted
                        counted = total
                        if (new > 0) feed(Engine.event("steps").put("n", new), Engine.at(event.timestamp))
                    }
                }
            }
        }

        private val gnss = object : GnssStatus.Callback() {
            override fun onSatelliteStatusChanged(status: GnssStatus) {
                val used = (0 until status.satelliteCount).count(status::usedInFix)
                if (used == satellites) return
                satellites = used
                feed(Engine.event("satellites").put("used", used))
            }
        }

        private val tick = object : Runnable {
            override fun run() {
                if (!open) return
                feed(Engine.event("tick"))
                if (open) handler.postDelayed(this, 1000)
            }
        }

        init {
            lock.acquire(24 * 3_600_000L)
            foreground(true)
            voice.open()
            if (Access.location(this@FitnessService)) {
                runCatching {
                    locations.getLastKnownLocation(LocationManager.GPS_PROVIDER)
                        ?.takeIf { Engine.now() - Engine.at(it.elapsedRealtimeNanos) <= 10_000 }?.let(::onLocationChanged)
                    locations.requestLocationUpdates(LocationManager.GPS_PROVIDER, 1000L, 0f, this, thread.looper)
                    locations.registerGnssStatusCallback(gnss, handler)
                }.onFailure { AppLog.w(this@FitnessService, Engine.TAG, "Could not listen to the position", it) }
            }
            sensors.getDefaultSensor(Sensor.TYPE_PRESSURE)
                ?.let { sensors.registerListener(listener, it, SensorManager.SENSOR_DELAY_NORMAL, handler) }
            if (Access.steps(this@FitnessService)) sensors.getDefaultSensor(Sensor.TYPE_STEP_COUNTER)
                ?.let { sensors.registerListener(listener, it, SensorManager.SENSOR_DELAY_NORMAL, handler) }
            if (plan.heartSensor.isNotEmpty() && Access.bluetooth(this@FitnessService)) heart.connect(plan.heartSensor)
            handler.post(tick)
        }

        override fun onLocationChanged(location: Location) {
            val fix = Engine.event("fix").put("lat", location.latitude).put("lon", location.longitude)
            if (location.hasAltitude()) fix.put("alt", location.altitude)
            if (location.hasAccuracy()) fix.put("acc", location.accuracy.toDouble())
            if (location.hasSpeed()) fix.put("speed", location.speed.toDouble())
            pressure?.let { fix.put("hpa", it.toDouble()) }
            feed(fix, Engine.at(location.elapsedRealtimeNanos))
        }

        // Android 10 and older call these, and fail without them.
        @Deprecated("Unused by Android since 10")
        override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) = Unit
        override fun onProviderEnabled(provider: String) = Unit
        override fun onProviderDisabled(provider: String) = Unit

        fun pair(address: String) {
            if (Access.bluetooth(this@FitnessService)) heart.connect(address)
        }

        /** Tells the engine what happened, and does what it asks for. */
        fun feed(event: JSONObject? = null, at: Long = Engine.now()) {
            if (!open) return
            val events = JSONArray()
            if (event != null) events.put(JSONArray().put(at).put(event))
            val reply = try {
                Engine.feed(this@FitnessService, events)
            } catch (error: Exception) {
                AppLog.e(this@FitnessService, Engine.TAG, "The recording could not take a measurement", error)
                return
            }
            val said = reply.optJSONArray("out") ?: JSONArray()
            for (index in 0 until said.length()) {
                val say = said.getJSONObject(index)
                if (say.has("count")) voice.count(say.getString("count"), plan) else voice.say(say.getString("say"), plan)
            }
            when (val phase = reply.optString("phase")) {
                "" -> end()
                "stopped" -> { keep(); end() }
                else -> show(reply.getString("title"), reply.getString("text"), phase)
            }
        }

        private fun show(title: String, text: String, phase: String) {
            val now = Triple(title, text, phase)
            if (now == shown) return
            shown = now
            getSystemService(NotificationManager::class.java).notify(NotificationIds.FITNESS, notification())
        }

        fun notification() = Notices.recording(this@FitnessService, shown.first, shown.second, shown.third)

        /** The app may have kept it already, and then there is nothing to tell. */
        private fun keep() {
            try {
                val kept = Engine.ask(this@FitnessService, JSONObject().put("do", "save"))
                if (kept.has("saved")) {
                    if (kept.optBoolean("alone") || !Notices.watched())
                        Notices.done(this@FitnessService, kept.getString("title"), kept.getString("text"))
                    Exports.soon(this@FitnessService)
                }
            } catch (error: Exception) {
                // It stays in its journal, for the app to find.
                AppLog.e(this@FitnessService, Engine.TAG, "Could not keep the workout yet", error)
            }
        }

        private fun end() {
            close()
            recording = null
            voice.close()
            settle()
        }

        fun close() {
            open = false
            handler.removeCallbacks(tick)
            runCatching { locations.removeUpdates(this) }
            runCatching { locations.unregisterGnssStatusCallback(gnss) }
            sensors.unregisterListener(listener)
            heart.close()
            if (lock.isHeld) lock.release()
        }
    }

    // ------------------------------------------------------------------- steps

    private val dayListener = object : SensorEventListener {
        override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit
        override fun onSensorChanged(event: SensorEvent) {
            try {
                counted(event.values[0].toLong(), Engine.at(event.timestamp))
            } catch (error: Exception) {
                AppLog.e(this@FitnessService, Engine.TAG, "Could not count steps", error)
            }
        }
    }

    /** Begins or ends counting, as the settings have it. */
    private fun countSteps() {
        val plan = Engine.plan(this)
        val wanted = plan.countSteps && Access.steps(this)
        sensors.unregisterListener(dayListener)
        counting = false
        if (!wanted) return
        val sensor = sensors.getDefaultSensor(Sensor.TYPE_STEP_COUNTER, true) ?: sensors.getDefaultSensor(Sensor.TYPE_STEP_COUNTER) ?: return
        // The sensor may collect them for a while and let the phone sleep.
        val late = if (plan.recordAlone) 15_000_000 else 60_000_000
        counting = sensors.registerListener(dayListener, sensor, SensorManager.SENSOR_DELAY_NORMAL, late, handler)
    }

    private fun counted(total: Long, at: Long) {
        val told = Engine.ask(this, JSONObject().put("do", "steps").put("at", at).put("total", total))
        val now = Triple(told.getInt("steps"), told.getInt("goal"), told.getInt("active"))
        if (now != steps) {
            steps = now
            if (recording == null) getSystemService(NotificationManager::class.java)
                .notify(NotificationIds.FITNESS, Notices.steps(this, now.first, now.second, now.third))
        }
        if (told.optBoolean("set_off") && recording == null && Access.background(this)) {
            val reply = Engine.ask(this, JSONObject().put("do", "alone").put("at", Engine.now()))
            if (reply.has("phase")) begin()
        }
    }

    companion object {
        const val RECORD = "dev.kofler.zenosyne.fitness.RECORD"
        const val PAUSE = "dev.kofler.zenosyne.fitness.PAUSE"
        const val RESUME = "dev.kofler.zenosyne.fitness.RESUME"
        const val RECOVER = "dev.kofler.zenosyne.fitness.RECOVER"
        private const val RESTART = "dev.kofler.zenosyne.fitness.RESTART"
        const val SETTINGS = "dev.kofler.zenosyne.fitness.SETTINGS"

        @Volatile private var current: FitnessService? = null

        /** The page pressed a button of the recording, or closed it. */
        fun poke() {
            val service = current ?: return
            service.handler.post { service.recording?.feed() }
        }

        fun pair(address: String) {
            val service = current ?: return
            service.handler.post { service.recording?.pair(address) }
        }

        /** Starts it from the app, which is on screen. */
        fun start(context: Context, action: String) {
            context.startService(Intent(context, FitnessService::class.java).setAction(action))
        }

        /** Starts it for the steps alone, from wherever, if it has any to count. */
        fun count(context: Context) {
            if (!Engine.plan(context).countSteps || !Access.steps(context)) {
                current?.let { it.handler.post { it.countSteps(); it.settle() } }
                return
            }
            val intent = Intent(context, FitnessService::class.java).setAction(SETTINGS)
            if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(intent) else context.startService(intent)
        }
    }
}
