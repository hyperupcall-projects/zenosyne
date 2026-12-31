package dev.kofler.zenosyne.assist

/** Run with scripts/test-tilt-grid.sh; no Android runtime or sensor needed. */
private var checks = 0

private fun <T> check(what: String, expected: T, actual: T) {
    checks++
    if (expected != actual) throw AssertionError("$what: expected $expected, got $actual")
}

/** A turn of [degrees] about one of the phone's axes. */
private fun about(x: Float, y: Float, z: Float, degrees: Float): Quaternion {
    val half = Math.toRadians(degrees / 2.0)
    val sine = Math.sin(half).toFloat()
    return Quaternion(Math.cos(half).toFloat(), x * sine, y * sine, z * sine)
}

private val FLAT = Quaternion(1f, 0f, 0f, 0f)

/** Held up in front of someone, facing north-east. */
private val IN_HAND = about(0f, 0f, 1f, -45f) * about(1f, 0f, 0f, 50f)

/** The phone turned so that its right edge and its top edge go down by this much. */
private fun Quaternion.tilted(right: Float, up: Float): Quaternion {
    val degrees = Math.hypot(right.toDouble(), up.toDouble()).toFloat()
    if (degrees == 0f) return this
    return this * about(-up / degrees, right / degrees, 0f, degrees)
}

private const val HOLD = 700L

private class Phone(
    scale: Float = 1f,
    turns: Int = 0,
) {
    val grid = TiltGrid(scale, turns, HOLD)
    private var now = 5_000L

    /** Holds it like this for [millis] and returns the highlighted button. */
    fun hold(reading: Quaternion, millis: Long): Int? {
        val until = now + millis
        while (now <= until) {
            grid.update(now, reading)
            now += 5
        }
        return grid.lit
    }
}

fun main() {
    // Toward the middle of each button, from flat on a table and in the hand.
    val angles = listOf(18f, 7f, -7f, -18f)
    for (held in listOf(FLAT, IN_HAND)) {
        for ((row, up) in angles.withIndex()) {
            for ((column, right) in listOf(-10f, 10f).withIndex()) {
                val button = row * TiltGrid.COLUMNS + column
                val phone = Phone()
                phone.hold(held, 200)
                check("toward $button", button, phone.hold(held.tilted(right, up), 0))
            }
        }
    }

    // Turning it clockwise lowers its right edge too.
    val turning = Phone()
    turning.hold(IN_HAND, 200)
    val clockwise = IN_HAND * about(0f, 0f, 1f, -12f) * about(1f, 0f, 0f, -6f)
    check("clockwise is right", 3, turning.hold(clockwise, 0))

    // On a screen turned on its side, its own right and up are what count. At a
    // quarter turn the phone's top edge is the screen's left one.
    for ((turns, right, up) in listOf(
        Triple(0, 10f, 18f),
        Triple(1, 18f, -10f),
        Triple(2, -10f, -18f),
        Triple(3, -18f, 10f),
    )) {
        val phone = Phone(turns = turns)
        phone.hold(FLAT, 200)
        check("turned $turns up and right", 1, phone.hold(FLAT.tilted(right, up), 0))
    }

    // Keeping it tilted toward one fills its ring, and nothing else does.
    val kept = Phone()
    val toward = IN_HAND.tilted(10f, 7f)
    kept.hold(IN_HAND, 10_000)
    check("still fills nothing", 0f, kept.grid.filled)
    kept.hold(toward, 0)
    check("starts empty", 0f, kept.grid.filled)
    kept.hold(toward, HOLD / 2)
    check("half way", true, kept.grid.filled in 0.45f..0.55f)
    kept.hold(IN_HAND.tilted(10f, 18f), 0)
    check("another starts over", 0f, kept.grid.filled)
    kept.hold(IN_HAND.tilted(10f, 18f), HOLD - 50)
    check("not chosen yet", true, kept.grid.filled < 1f)
    kept.hold(IN_HAND, 0)
    check("tilting back stops it", 0f, kept.grid.filled)
    kept.hold(toward, HOLD - 50)
    kept.grid.restart()
    kept.hold(toward, HOLD - 50)
    check("a touch starts it over", true, kept.grid.filled < 1f)
    kept.hold(toward, 100)
    check("chosen", 1f, kept.grid.filled)
    check("the one it was toward", 3, kept.grid.lit)

    // Waiting never changes the highlighted shortcut.
    val still = Phone()
    check("still", null, still.hold(IN_HAND, 10_000))
    check("held on a shortcut", 3, still.hold(IN_HAND.tilted(10f, 7f), 10_000))
    check("back to center", null, still.hold(IN_HAND, 10_000))
    check("can still highlight another shortcut", 0, still.hold(IN_HAND.tilted(-10f, 18f), 0))

    // A hand is never quite still, and the press shakes it at first.
    val shaken = Phone()
    shaken.hold(IN_HAND.tilted(8f, 8f), 60)
    shaken.hold(IN_HAND, 100)
    for (step in 0 until 40) {
        val sway = if (step % 2 == 0) 2f else -2f
        check("sways", null, shaken.hold(IN_HAND.tilted(sway, -sway), 20))
    }
    check("straight up stays between shortcuts", null, shaken.hold(IN_HAND.tilted(0f, 15f), 10_000))

    // At the edge of two buttons the one that is lit stays lit.
    var lit = TiltGrid.aim(8f, 7f, null)
    check("inner", 3, lit)
    for (up in listOf(12.5f, 13.5f, 11.5f, 13f)) lit = TiltGrid.aim(8f, up, lit)
    check("stays inner", 3, lit)
    lit = TiltGrid.aim(8f, 15f, lit)
    check("goes outer", 1, lit)
    for (up in listOf(11.5f, 10.5f, 12f)) lit = TiltGrid.aim(8f, up, lit)
    check("stays outer", 1, lit)
    check("stays to the side", 1, TiltGrid.aim(4.5f, 14f, lit))
    check("lets go", null, TiltGrid.aim(3f, 14f, lit))
    check("straight across", null, TiltGrid.aim(12f, 0f, null))
    check("the other side", 0, TiltGrid.aim(-8f, 14f, lit))

    // More or less of a tilt, as Settings has it.
    for ((scale, threshold) in listOf(0.65f to 4f, 1f to 6f, 1.5f to 9f)) {
        val phone = Phone(scale = scale)
        phone.hold(IN_HAND, 200)
        check("below the threshold for $scale", null, phone.hold(IN_HAND.tilted(threshold - 0.5f, 5f), 0))
        check("above the threshold for $scale", 3, phone.hold(IN_HAND.tilted(threshold + 0.5f, 5f), 0))
    }

    // The same turn the long way round, which a sensor may give.
    val long = Phone()
    long.hold(IN_HAND, 200)
    val there = IN_HAND.tilted(10f, 18f)
    val negated = Quaternion(-there.w, -there.x, -there.y, -there.z)
    check("the long way round", 1, long.hold(negated, 0))

    println("Passed $checks tilt checks")
}
