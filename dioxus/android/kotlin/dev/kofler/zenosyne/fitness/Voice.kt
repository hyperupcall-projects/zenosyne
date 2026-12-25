package dev.kofler.zenosyne.fitness

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import dev.kofler.zenosyne.AppLog
import dev.kofler.zenosyne.sleepalarms.SleepAlarmService
import org.json.JSONObject
import java.io.File

/**
 * Reads announcements out over whatever is playing, which gets quieter
 * meanwhile. Whether it may at all depends on the headphones, on a call and
 * on a sleep alarm that is ringing.
 */
internal class Voice(private val context: Context) {
    private val audio = context.getSystemService(AudioManager::class.java)
    private var speech: TextToSpeech? = null
    private var ready = false
    /** What there was to say before the phone's voice was ready. */
    private val waiting = mutableListOf<String>()
    private var speaking = 0
    private var focus: AudioFocusRequest? = null
    private val attributes = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_ASSISTANCE_NAVIGATION_GUIDANCE)
        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build()

    fun open() {
        if (speech != null) return
        speech = TextToSpeech(context) { status -> synchronized(this) { opened(status) } }
    }

    private fun opened(status: Int) {
        ready = status == TextToSpeech.SUCCESS
        if (!ready) AppLog.w(context, Engine.TAG, "This phone has no voice to announce with")
        speech?.setAudioAttributes(attributes)
        speech?.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(id: String?) = Unit
            override fun onDone(id: String?) = said()
            @Deprecated("Android calls it on old versions")
            override fun onError(id: String?) = said()
            override fun onError(id: String?, code: Int) = said()
            override fun onStop(id: String?, interrupted: Boolean) = said()
        })
        if (ready) waiting.forEach(::speak)
        waiting.clear()
    }

    @Synchronized fun say(text: String, plan: Plan) {
        if (!may(plan)) return
        if (ready) speak(text) else if (waiting.size < 5) waiting.add(text)
    }

    /** A step of the countdown, which is felt whatever may be heard. */
    @Synchronized fun count(text: String, plan: Plan) {
        buzz()
        if (!may(plan)) return
        if (ready) speak(text) else tap()
    }

    private fun speak(text: String) {
        if (speaking++ == 0) duck()
        val said = speech?.speak(text, TextToSpeech.QUEUE_ADD, Bundle(), "fitness-${System.nanoTime()}")
        if (said != TextToSpeech.SUCCESS) said()
    }

    @Synchronized private fun said() {
        speaking = maxOf(0, speaking - 1)
        if (speaking > 0) return
        if (Build.VERSION.SDK_INT >= 26) focus?.let(audio::abandonAudioFocusRequest)
        else @Suppress("DEPRECATION") audio.abandonAudioFocus(null)
        focus = null
    }

    private fun duck() {
        if (Build.VERSION.SDK_INT >= 26) {
            focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK)
                .setAudioAttributes(attributes).setOnAudioFocusChangeListener { }.build()
                .also(audio::requestAudioFocus)
        } else @Suppress("DEPRECATION") {
            audio.requestAudioFocus(null, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK)
        }
    }

    private fun may(plan: Plan): Boolean = when {
        plan.aloud == "never" || alarmRings() -> false
        plan.quietInCalls && audio.mode != AudioManager.MODE_NORMAL -> false
        else -> plan.aloud == "always" || headphones()
    }

    private fun headphones() = audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS).any { it.type in HEADPHONES }

    /** Nothing may talk over a sleep alarm. */
    private fun alarmRings(): Boolean = runCatching {
        val until = JSONObject(File(context.filesDir, SleepAlarmService.RINGING).readText()).getLong("until")
        until > System.currentTimeMillis()
    }.getOrDefault(false)

    private fun buzz() {
        val vibrator = if (Build.VERSION.SDK_INT >= 31) context.getSystemService(VibratorManager::class.java)?.defaultVibrator
            else @Suppress("DEPRECATION") context.getSystemService(Vibrator::class.java)
        if (Build.VERSION.SDK_INT >= 26)
            vibrator?.vibrate(VibrationEffect.createOneShot(50, VibrationEffect.DEFAULT_AMPLITUDE))
        else @Suppress("DEPRECATION") vibrator?.vibrate(50)
    }

    /** A soft tone, for a phone without a voice. */
    private fun tap() {
        val tone = context.resources.getIdentifier("zenosyne_tone_soft_pulse", "raw", context.packageName)
        if (tone == 0) return
        val player = MediaPlayer.create(context, tone, attributes, audio.generateAudioSessionId()) ?: return
        player.setVolume(0.5f, 0.5f)
        player.setOnCompletionListener { it.release() }
        player.start()
    }

    @Synchronized fun close() {
        // The last thing to say is that the workout was stopped.
        speech?.let { voice ->
            Handler(Looper.getMainLooper()).postDelayed({ voice.shutdown(); synchronized(this) { speaking = 0; said() } }, if (speaking > 0) 8_000L else 0L)
        }
        speech = null
        ready = false
        waiting.clear()
    }

    private companion object {
        val HEADPHONES = setOf(
            AudioDeviceInfo.TYPE_WIRED_HEADPHONES, AudioDeviceInfo.TYPE_WIRED_HEADSET,
            AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
            22 /* TYPE_USB_HEADSET */, 23 /* TYPE_HEARING_AID */,
            26 /* TYPE_BLE_HEADSET */, 30 /* TYPE_BLE_BROADCAST */,
        )
    }
}
