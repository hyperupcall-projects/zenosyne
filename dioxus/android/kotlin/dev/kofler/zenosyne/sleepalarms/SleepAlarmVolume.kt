package dev.kofler.zenosyne.sleepalarms

/**
 * Keeps sleep alarm playback independent of the phone's global alarm volume by
 * temporarily raising the alarm stream to full scale and restoring the saved
 * level once playback ends (or on recovery after a crash or reboot).
 */
class SleepAlarmVolumeController(
    private val readVolume: () -> Int,
    private val minVolume: () -> Int,
    private val maxVolume: () -> Int,
    private val isFixed: () -> Boolean,
    private val writeVolume: (Int) -> Boolean,
    private val loadSaved: () -> Int?,
    private val saveSaved: (Int?) -> Unit,
) {
    private var active = false

    /**
     * Raises the alarm stream to full scale, remembering the phone's original
     * volume once until [release] restores it. Returns true when the stream is
     * at full scale and independent of the prior global alarm volume.
     */
    fun acquire(): Boolean {
        if (isFixed()) return false
        val max = maxVolume()
        if (max <= 0) return false
        val current = readVolume()
        val hadSaved = loadSaved() != null
        if (!hadSaved) saveSaved(current)
        if (current != max) writeVolume(max)
        val after = readVolume()
        if (after == max) {
            active = true
            return true
        }
        if (!hadSaved && after == current) {
            saveSaved(null)
        } else if (after != current) {
            active = true
        }
        return false
    }

    /** Restores the saved global alarm volume if this controller holds one. */
    fun release() {
        if (!active && loadSaved() == null) return
        active = false
        restorePending()
    }

    /** Restores any saved volume left behind by an interrupted ringing service. */
    fun restorePending() {
        val saved = loadSaved() ?: return
        if (!isFixed()) {
            val min = minVolume().coerceAtLeast(0)
            val max = maxVolume()
            val target = if (max >= min) saved.coerceIn(min, max) else saved
            if (readVolume() != target) writeVolume(target)
        }
        saveSaved(null)
    }
}

object SleepAlarmVolume {
    /**
     * Maps a 0..100 slider percentage to a linear MediaPlayer gain. When the
     * alarm stream is pinned to full scale, a quadratic taper matches human
     * loudness perception (80% stays loud, 50% feels around half, low settings
     * stay gentle). If stream control is unavailable, fall back to linear gain
     * relative to the system alarm stream.
     */
    fun gain(percent: Int, independent: Boolean = true): Float = taper(percent.coerceIn(0, 100) / 100f, independent)

    /**
     * The gain [elapsedMs] into a fade-in lasting [fadeMs]. The slider position
     * rises evenly from silence to [percent] and goes through the same taper as
     * [gain], so the alarm grows steadily louder instead of jumping up early
     * and then creeping.
     */
    fun fadedGain(percent: Int, independent: Boolean, elapsedMs: Long, fadeMs: Long): Float {
        if (fadeMs <= 0 || elapsedMs >= fadeMs) return gain(percent, independent)
        val progress = elapsedMs.coerceAtLeast(0).toFloat() / fadeMs
        return taper(percent.coerceIn(0, 100) / 100f * progress, independent)
    }

    private fun taper(normalized: Float, independent: Boolean): Float =
        if (independent) normalized * normalized else normalized
}

/**
 * How a ringing sleep alarm vibrates. Pure data, so the JVM tests can check it
 * without Android.
 */
internal enum class SleepAlarmVibration(
    /** Off and on durations in milliseconds, starting with off, repeated until stopped. */
    val timings: LongArray,
    /** Strength of each step, from 0 (still) to 255. */
    val amplitudes: IntArray,
) {
    /** A light tap every two seconds. */
    LESS(longArrayOf(0, 250, 1_750), intArrayOf(0, 90, 0)),
    /** A firm half-second buzz every one and a half seconds. */
    STANDARD(longArrayOf(0, 500, 1_000), intArrayOf(0, 180, 0)),
    /** Two long buzzes at full strength with short gaps. */
    MORE(longArrayOf(0, 800, 200, 800, 600), intArrayOf(0, 255, 0, 255, 0));

    companion object {
        /** Reads the plan's `vibration`; anything else, including null, means no vibration. */
        fun from(name: String?): SleepAlarmVibration? = when (name) {
            "less" -> LESS
            "standard" -> STANDARD
            "more" -> MORE
            else -> null
        }
    }
}
