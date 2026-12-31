package dev.kofler.zenosyne.assist

import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.sqrt

/**
 * Which button of the power button's menu the phone is tilted toward: two
 * across and four down, numbered row by row from the top left.
 *
 * What counts is how the phone has turned since the menu appeared, however it
 * was being held. Lowering its right edge, or turning it clockwise, goes to
 * the right. Lowering its top edge goes up.
 *
 * Give [update] every reading of how the phone is held. No Android in here, so
 * that scripts/test-tilt-grid.sh can run it.
 */
class TiltGrid(
    /** What the angles below are multiplied by. */
    private val scale: Float,
    /** How the screen is turned, as `Display.getRotation` says it. */
    private val quarterTurns: Int = 0,
    /** For how many milliseconds a button is tilted toward before it is chosen. */
    private val hold: Long,
) {
    /** The button it is tilted toward. */
    var lit: Int? = null
        private set

    /** How much of [hold] the lit button has been lit for, up to 1, when it is chosen. */
    var filled = 0f
        private set

    /** Since when, or null until the next reading. */
    private var since: Long? = null

    private var held: Quaternion? = null
    private var began = 0L

    /** The highlighted button after a sensor reading at [now], in milliseconds. */
    fun update(now: Long, reading: Quaternion): Int? {
        val before = held
        if (before == null) began = now
        // The press itself shakes the phone, so how it is held is what it
        // comes to rest at just after.
        if (before == null || now - began < SETTLE) {
            held = reading
            return null
        }
        val (right, up) = turned(before, reading)
        val next = aim(right / scale, up / scale, lit)
        if (next != lit) since = null
        lit = next
        val start = since ?: now.also { since = it }
        filled = if (next == null) 0f else ((now - start).toFloat() / hold).coerceIn(0f, 1f)
        return lit
    }

    /** Starts the wait for the lit button over, as while the screen is touched. */
    fun restart() {
        since = null
        filled = 0f
    }

    /** How far the screen has turned from [from] to [to], in degrees to the right and up. */
    private fun turned(from: Quaternion, to: Quaternion): Pair<Float, Float> {
        val (x, y, z) = (from.inverse() * to).degrees()
        // About the screen's own axes, which are the phone's turned with it.
        val (across, along) = when (quarterTurns.mod(4)) {
            0 -> x to y
            1 -> -y to x
            2 -> -x to -y
            else -> y to -x
        }
        return (along - z) to -across
    }

    companion object {
        const val COLUMNS = 2
        const val ROWS = 4

        /** How long how it is held is still being found, in milliseconds. */
        const val SETTLE = 120L

        /** How far to the side a button is reached, and how far back it is let go, in degrees. */
        const val SIDE = 6f
        const val SIDE_BACK = 4f

        /** How far up or down the two middle rows start, and the outer two. */
        const val INNER = 2f
        const val OUTER = 12f

        /** How far past its edge the button already lit reaches. */
        const val STICK = 2f

        /** The button this many degrees to the right and up. [lit] is the one it was at before. */
        fun aim(right: Float, up: Float, lit: Int?): Int? {
            val column = if (right > 0) 1 else 0
            val stays = lit != null && lit % COLUMNS == column
            if (abs(right) < if (stays) SIDE_BACK else SIDE) return null
            if (lit != null && stays) {
                val row = lit / COLUMNS
                // The rows' edges from the top, in degrees up.
                val (top, bottom) = when (row) {
                    0 -> Float.POSITIVE_INFINITY to OUTER
                    1 -> OUTER to 0f
                    2 -> 0f to -OUTER
                    else -> -OUTER to Float.NEGATIVE_INFINITY
                }
                if (up <= top + STICK && up >= bottom - STICK) return lit
            }
            val row = when {
                up >= OUTER -> 0
                up >= INNER -> 1
                up <= -OUTER -> 3
                up <= -INNER -> 2
                // Straight to the side lies between two rows.
                else -> return null
            }
            return row * COLUMNS + column
        }
    }
}

/** How the phone is held, as Android's rotation sensors give it. */
data class Quaternion(val w: Float, val x: Float, val y: Float, val z: Float) {
    fun inverse() = Quaternion(w, -x, -y, -z)

    operator fun times(o: Quaternion) = Quaternion(
        w * o.w - x * o.x - y * o.y - z * o.z,
        w * o.x + x * o.w + y * o.z - z * o.y,
        w * o.y - x * o.z + y * o.w + z * o.x,
        w * o.z + x * o.y - y * o.x + z * o.w,
    )

    /** How far it turns about each axis, the shorter way round. */
    fun degrees(): Triple<Float, Float, Float> {
        val sine = sqrt(x * x + y * y + z * z)
        if (sine < 1e-6f) return Triple(0f, 0f, 0f)
        val sign = if (w < 0) -1f else 1f
        val angle = Math.toDegrees(2.0 * atan2(sine, w * sign)).toFloat()
        val by = sign * angle / sine
        return Triple(x * by, y * by, z * by)
    }
}
