package dev.kofler.zenosyne.sleepalarms

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.RingtoneManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import dev.kofler.zenosyne.R
import org.json.JSONObject
import java.io.File
import dev.kofler.zenosyne.AppLog
import dev.kofler.zenosyne.NotificationIds

/**
 * Temporarily pins Android's alarm stream to full scale while ringing so each
 * alarm's own volume slider is independent of the phone's global alarm volume,
 * then restores the previous alarm volume once playback stops. Alarms may also
 * fade their sound in and vibrate; when several ring at once, the phone
 * vibrates as hard as the strongest of them asks.
 */
class SleepAlarmService : Service() {
    private val players = mutableMapOf<String, MediaPlayer>()
    private val deadlines = mutableMapOf<String, Long>()
    private val vibrations = mutableMapOf<String, SleepAlarmVibration>()
    private var vibrating: SleepAlarmVibration? = null
    private val vibrator: Vibrator? by lazy {
        if (Build.VERSION.SDK_INT >= 31) getSystemService(VibratorManager::class.java)?.defaultVibrator
        else @Suppress("DEPRECATION") getSystemService(Vibrator::class.java)
    }
    private val alarmEndListeners = mutableSetOf<() -> Unit>()
    private val ringing = SleepAlarmRinging()
    /** Whether the latest alarm to ring was a test, for the notification's wording. */
    private var testing = false
    private val handler = Handler(Looper.getMainLooper())
    private val volume by lazy { volumeController(this) }
    private var wakeLock: PowerManager.WakeLock? = null
    private var focus: AudioFocusRequest? = null
    private val attributes = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM)
        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build()

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        synchronized(volumeLock) { current = this }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) { stopAndRecord(); return START_NOT_STICKY }
        if (intent?.action == REPOST) {
            // Android 14 lets a foreground service's notification be swiped
            // away. While the alarm rings it is the way back to Stop, so it
            // returns; a service started only for this has nothing to show.
            if (deadlines.isEmpty()) stopSelf()
            else getSystemService(NotificationManager::class.java).notify(NotificationIds.SLEEP_ALARM, notification())
            return START_NOT_STICKY
        }
        if (intent == null) { stopSelf(); return START_NOT_STICKY }
        SleepAlarms.ensureChannel(this)
        testing = intent.getBooleanExtra("test", false)
        startForeground(NotificationIds.SLEEP_ALARM, notification())
        if (wakeLock == null) {
            wakeLock = getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "zenosyne:sleep-alarm")
                .apply { acquire(10 * 60_000L) }
            val audio = getSystemService(AudioManager::class.java)
            if (Build.VERSION.SDK_INT >= 26) {
                focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
                    .setAudioAttributes(attributes).setOnAudioFocusChangeListener { }.build()
                audio.requestAudioFocus(focus!!)
            }
        }
        val alarm = runCatching { JSONObject(intent.getStringExtra("alarm").orEmpty()) }.getOrNull()
        if (alarm != null) {
            val id = alarm.getString("id") + if (intent.getBooleanExtra("test", false)) ":test" else ""
            ringing.start(id, if (intent.getBooleanExtra("test", false)) null else intent.getStringExtra("date"))
            play(alarm, id)
            // Vibration is separate from the sound, so a silent alarm can still buzz.
            SleepAlarmVibration.from(alarm.optString("vibration"))
                ?.let { vibrations[id] = it } ?: vibrations.remove(id)
            updateVibration()
            val duration = if (intent.getBooleanExtra("test", false)) 10_000L else 10 * 60_000L
            val deadline = android.os.SystemClock.uptimeMillis() + duration
            deadlines[id] = deadline
            publishRinging()
            wakeLock?.let { if (it.isHeld) it.release(); it.acquire(10 * 60_000L) }
            handler.postDelayed({
                if (deadlines[id] == deadline) {
                    deadlines.remove(id)
                    ringing.finish(id)
                    players.remove(id)?.release()
                    if (players.isEmpty()) releaseVolume()
                    vibrations.remove(id)
                    updateVibration()
                    publishRinging()
                    if (deadlines.isEmpty()) stopSelf()
                }
            }, duration)
        } else { stopSelf() }
        return START_NOT_STICKY
    }

    /** The ringing notification: Stop, and the way back to the alarm screen. */
    private fun notification(): Notification {
        val stop = PendingIntent.getService(this, 0,
            Intent(this, SleepAlarmService::class.java).setAction(STOP), PendingIntent.FLAG_IMMUTABLE)
        val repost = PendingIntent.getService(this, 1,
            Intent(this, SleepAlarmService::class.java).setAction(REPOST), PendingIntent.FLAG_IMMUTABLE)
        val showAlarm = PendingIntent.getActivity(this, 0,
            Intent(this, SleepAlarmActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE)
        val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, SleepAlarms.CHANNEL)
            else @Suppress("DEPRECATION") Notification.Builder(this).setPriority(Notification.PRIORITY_MAX)
        builder.setSmallIcon(R.drawable.zenosyne_reminder)
            .setContentTitle(if (testing) "Test sleep alarm" else "Wake up")
            .setContentText(if (testing) "Tap Stop to silence this test."
                else "Tap Stop to silence sleep alarms and record your wake-up time.")
            .setCategory(Notification.CATEGORY_ALARM).setOngoing(true)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setContentIntent(showAlarm)
            .setFullScreenIntent(showAlarm, true)
            .setDeleteIntent(repost)
            .addAction(Notification.Action.Builder(null, "Stop", stop).build())
        if (Build.VERSION.SDK_INT >= 31) builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        return builder.build()
    }

    /**
     * Tells the app, through a file, until when something is ringing, so its
     * Test and Stop button follows the real state. A service that dies leaves
     * only a time that passes, never a stuck "ringing".
     */
    private fun publishRinging() {
        val until = deadlines.values.maxOrNull()
        if (until == null) { clearRinging(this); return }
        val at = System.currentTimeMillis() + (until - android.os.SystemClock.uptimeMillis())
        runCatching {
            val temporary = File(filesDir, "$RINGING.tmp")
            temporary.writeText(JSONObject().put("until", at).toString())
            temporary.renameTo(File(filesDir, RINGING))
        }.onFailure { AppLog.w(this, "SleepAlarms", "Could not publish the ringing state", it) }
    }

    private fun stopAndRecord() {
        val at = System.currentTimeMillis()
        try {
            SleepAlarms.recordWakeups(this, ringing.stop(), at)
        } catch (error: Exception) {
            AppLog.e(this, "SleepAlarms", "Could not record wake-up time", error)
        }
        stopSelf()
    }

    private fun acquireVolume(): Boolean = synchronized(volumeLock) { volume.acquire() }

    private fun releaseVolume() = synchronized(volumeLock) { volume.release() }

    private fun play(alarm: JSONObject, id: String) {
        players.remove(id)?.release()
        val sound = alarm.getJSONObject("sound")
        val percent = alarm.optInt("volume", 80).coerceIn(0, 100)
        val fadeMs = alarm.optLong("fade_in_ms", 0).coerceIn(0, MAX_FADE_MS)
        if (sound.getString("kind") == "silent" || percent == 0) {
            if (players.isEmpty()) releaseVolume()
            return
        }
        val fallback = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM)
        val uri = when (sound.getString("kind")) {
            "tone" -> Uri.parse("android.resource://$packageName/raw/${sound.getString("resource")}")
            "device" -> Uri.parse(sound.getString("uri"))
            else -> fallback
        }
        fun prepare(uri: Uri): MediaPlayer? {
            val player = MediaPlayer()
            return try {
                player.setAudioAttributes(attributes)
                player.setDataSource(this, uri)
                player.isLooping = true
                player.setOnErrorListener { failed, _, _ ->
                    if (players[id] === failed) players.remove(id)
                    failed.release()
                    if (players.isEmpty()) releaseVolume()
                    true
                }
                player.prepare()
                val independent = acquireVolume()
                val gain = SleepAlarmVolume.fadedGain(percent, independent, 0, fadeMs)
                player.setVolume(gain, gain)
                player.start()
                if (fadeMs > 0) fadeIn(id, player, percent, independent, fadeMs)
                player
            } catch (error: Exception) {
                AppLog.w(this, "SleepAlarms", "Could not play alarm sound", error)
                player.release(); null
            }
        }
        (prepare(uri) ?: if (uri != fallback) prepare(fallback) else null)?.let { players[id] = it }
        if (players.isEmpty()) releaseVolume()
    }

    /**
     * Raises [player] from silence to the alarm's volume over [fadeMs]. The
     * first step runs after [play] has registered the player, and the fade
     * gives up as soon as the player is stopped or replaced.
     */
    private fun fadeIn(id: String, player: MediaPlayer, percent: Int, independent: Boolean, fadeMs: Long) {
        val start = SystemClock.uptimeMillis()
        handler.postDelayed(object : Runnable {
            override fun run() {
                if (players[id] !== player) return
                val elapsed = SystemClock.uptimeMillis() - start
                val gain = SleepAlarmVolume.fadedGain(percent, independent, elapsed, fadeMs)
                runCatching { player.setVolume(gain, gain) }
                    .onFailure { AppLog.w(this@SleepAlarmService, "SleepAlarms", "Could not fade in alarm sound", it); return }
                if (elapsed < fadeMs) handler.postDelayed(this, FADE_STEP_MS)
            }
        }, FADE_STEP_MS)
    }

    /** Vibrates as hard as the strongest ringing alarm asks, or stops once none does. */
    private fun updateVibration() {
        val wanted = vibrations.values.maxOrNull()
        if (wanted == vibrating) return
        val vibrator = vibrator ?: return
        vibrating = wanted
        vibrator.cancel()
        if (wanted == null || !vibrator.hasVibrator()) return
        runCatching {
            if (Build.VERSION.SDK_INT >= 26) {
                // Without amplitude control any strength is simply "on"; the
                // patterns' rhythm still tells Less, Standard and More apart.
                val amplitudes = if (vibrator.hasAmplitudeControl()) wanted.amplitudes
                    else wanted.amplitudes.map { if (it == 0) 0 else VibrationEffect.DEFAULT_AMPLITUDE }.toIntArray()
                val effect = VibrationEffect.createWaveform(wanted.timings, amplitudes, 0)
                if (Build.VERSION.SDK_INT >= 33) {
                    vibrator.vibrate(effect, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_ALARM))
                } else {
                    @Suppress("DEPRECATION") vibrator.vibrate(effect, attributes)
                }
            } else {
                @Suppress("DEPRECATION") vibrator.vibrate(wanted.timings, 0, attributes)
            }
        }.onFailure { AppLog.w(this, "SleepAlarms", "Could not vibrate", it) }
    }

    override fun onDestroy() {
        handler.removeCallbacksAndMessages(null)
        vibrations.clear()
        updateVibration()
        ringing.stop()
        deadlines.clear()
        clearRinging(this)
        synchronized(volumeLock) {
            players.values.forEach { it.release() }; players.clear()
            volume.release()
            if (current === this) current = null
        }
        wakeLock?.let { if (it.isHeld) it.release() }; wakeLock = null
        if (Build.VERSION.SDK_INT >= 26) focus?.let { getSystemService(AudioManager::class.java).abandonAudioFocusRequest(it) }
        stopForeground(STOP_FOREGROUND_REMOVE)
        alarmEndListeners.forEach { it() }
        alarmEndListeners.clear()
        super.onDestroy()
    }

    companion object {
        const val STOP = "dev.kofler.zenosyne.sleepalarms.STOP"
        private const val REPOST = "dev.kofler.zenosyne.sleepalarms.REPOST"
        const val RINGING = "sleep-alarm-ringing.json"
        private const val FADE_STEP_MS = 50L
        private const val MAX_FADE_MS = 10_000L
        private const val VOLUME_PREFS = "sleep-alarm-volume"
        private const val SAVED_VOLUME = "saved"
        private val volumeLock = Any()
        @Volatile private var current: SleepAlarmService? = null

        private fun volumeController(context: android.content.Context): SleepAlarmVolumeController {
            val app = context.applicationContext
            val audio = app.getSystemService(AudioManager::class.java)
            val prefs = app.getSharedPreferences(VOLUME_PREFS, android.content.Context.MODE_PRIVATE)
            return SleepAlarmVolumeController(
                readVolume = { audio.getStreamVolume(AudioManager.STREAM_ALARM) },
                minVolume = {
                    if (Build.VERSION.SDK_INT >= 28) audio.getStreamMinVolume(AudioManager.STREAM_ALARM) else 0
                },
                maxVolume = { audio.getStreamMaxVolume(AudioManager.STREAM_ALARM) },
                isFixed = { audio.isVolumeFixed },
                writeVolume = { level ->
                    runCatching { audio.setStreamVolume(AudioManager.STREAM_ALARM, level, 0); true }
                        .onFailure { AppLog.w(app, "SleepAlarms", "Could not set alarm stream volume", it) }
                        .getOrDefault(false)
                },
                loadSaved = { if (prefs.contains(SAVED_VOLUME)) prefs.getInt(SAVED_VOLUME, 0) else null },
                saveSaved = { value ->
                    prefs.edit().apply {
                        if (value == null) remove(SAVED_VOLUME) else putInt(SAVED_VOLUME, value)
                    }.commit()
                },
            )
        }

        internal fun restoreVolumeIfIdle(context: android.content.Context) {
            synchronized(volumeLock) {
                if (current != null) return
                volumeController(context).restorePending()
            }
        }

        fun clearRinging(context: android.content.Context) { File(context.filesDir, RINGING).delete() }

        // The alarm screen and the service run on the same main thread.
        internal fun watchForAlarmEnd(listener: () -> Unit): Boolean {
            val service = current ?: return false
            if (service.deadlines.isEmpty()) return false
            service.alarmEndListeners.add(listener)
            return true
        }

        /** Whether the alarm ringing now is a test, which records no wake-up. */
        internal fun testing(): Boolean = current?.let { it.testing && it.deadlines.isNotEmpty() } == true

        internal fun unwatchForAlarmEnd(listener: () -> Unit) {
            current?.alarmEndListeners?.remove(listener)
        }

        fun stop(context: android.content.Context) {
            val service = current
            if (service != null) {
                service.handler.post { service.stopAndRecord() }
            } else {
                context.stopService(Intent(context, SleepAlarmService::class.java))
                clearRinging(context)
                restoreVolumeIfIdle(context)
            }
        }
    }
}
