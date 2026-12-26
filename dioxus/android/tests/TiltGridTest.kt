package dev.kofler.zenosyne.assist

import dev.kofler.zenosyne.assist.TiltGrid.Outcome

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

private class Phone(
    val held: Quaternion,
    wait: Long = 800,
    scale: Float = 1f,
    turns: Int = 0,
) {
    val grid = TiltGrid(wait, scale, turns)
    var now = 5_000L

    /** Holds it like this for [millis], or until the menu is done. */
    fun hold(reading: Quaternion, millis: Long): Outcome {
        val until = now + millis
        while (now <= until) {
            val outcome = grid.update(now, reading)
            now += 5
            if (outcome != Outcome.OPEN) return outcome
        }
        return Outcome.OPEN
    }

    /** Tilts it there over [millis], as a wrist does. */
    fun swing(right: Float, up: Float, millis: Long): Outcome {
        val began = now
        while (now <= began + millis) {
            val share = (now - began).toFloat() / millis
            val outcome = grid.update(now, held.tilted(right * share, up * share))
            now += 5
            if (outcome != Outcome.OPEN) return outcome
        }
        return Outcome.OPEN
    }
}

fun main() {
    // Toward the middle of each button, from flat on a table and in the hand.
    val angles = listOf(18f, 7f, -7f, -18f)
    for (held in listOf(FLAT, IN_HAND)) {
        for ((row, up) in angles.withIndex()) {
            for ((column, right) in listOf(-10f, 10f).withIndex()) {
                val button = row * TiltGrid.COLUMNS + column
                val phone = Phone(held)
                phone.hold(held, 200)
                phone.swing(right, up, 150)
                check("toward $button", Outcome.CHOSEN, phone.hold(held.tilted(right, up), 400))
                check("chosen", button, phone.grid.lit)
                check("$button is quick", true, phone.now - 5_200 < 450)
            }
        }
    }

    // Turning it clockwise lowers its right edge too.
    val turning = Phone(IN_HAND)
    turning.hold(IN_HAND, 200)
    val clockwise = IN_HAND * about(0f, 0f, 1f, -12f) * about(1f, 0f, 0f, -6f)
    check("clockwise", Outcome.CHOSEN, turning.hold(clockwise, 400))
    check("clockwise is right", 3, turning.grid.lit)

    // On a screen turned on its side, its own right and up are what count. At a
    // quarter turn the phone's top edge is the screen's left one.
    for ((turns, right, up) in listOf(
        Triple(0, 10f, 18f),
        Triple(1, 18f, -10f),
        Triple(2, -10f, -18f),
        Triple(3, -18f, 10f),
    )) {
        val phone = Phone(FLAT, turns = turns)
        phone.hold(FLAT, 200)
        check("turned $turns", Outcome.CHOSEN, phone.hold(FLAT.tilted(right, up), 400))
        check("turned $turns up and right", 1, phone.grid.lit)
    }

    // Kept still, it gives way after the wait and not before.
    val still = Phone(IN_HAND)
    check("still", Outcome.OPEN, still.hold(IN_HAND, 780))
    check("still for long enough", Outcome.STILL, still.hold(IN_HAND, 60))
    check("nothing lit", null, still.grid.lit)

    // A hand is never quite still, and the press shakes it at first.
    val shaken = Phone(IN_HAND)
    shaken.hold(IN_HAND.tilted(8f, 8f), 60)
    shaken.hold(IN_HAND, 100)
    var outcome = Outcome.OPEN
    for (step in 0 until 40) {
        val sway = if (step % 2 == 0) 2f else -2f
        outcome = shaken.hold(IN_HAND.tilted(sway, -sway), 20)
        check("sways", null, shaken.grid.lit)
        if (outcome != Outcome.OPEN) break
    }
    check("sways and gives way", Outcome.STILL, outcome)

    // Back from a button without choosing it, the wait starts again.
    val back = Phone(IN_HAND)
    back.hold(IN_HAND, 700)
    check("lit", Outcome.OPEN, back.hold(IN_HAND.tilted(10f, 7f), 150))
    check("lit", 3, back.grid.lit)
    check("back", Outcome.OPEN, back.hold(IN_HAND, 700))
    check("back", null, back.grid.lit)
    check("back for long enough", Outcome.STILL, back.hold(IN_HAND, 200))

    // Part of the way to a button is not still, but it does not go on for ever.
    val part = Phone(IN_HAND)
    part.hold(IN_HAND, 200)
    check("straight up", Outcome.OPEN, part.hold(IN_HAND.tilted(0f, 15f), 3_000))
    check("straight up", null, part.grid.lit)
    check("in a pocket", Outcome.STILL, part.hold(IN_HAND.tilted(0f, 15f), 4_000))

    // Passing an inner button on the way out does not choose it.
    val past = Phone(IN_HAND)
    past.hold(IN_HAND, 200)
    check("passing", Outcome.OPEN, past.swing(18f, 18f, 200))
    check("past", Outcome.CHOSEN, past.hold(IN_HAND.tilted(18f, 18f), 300))
    check("the outer one", 1, past.grid.lit)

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
    for ((scale, chosen) in listOf(0.65f to Outcome.CHOSEN, 1.5f to Outcome.OPEN)) {
        val phone = Phone(IN_HAND, scale = scale)
        phone.hold(IN_HAND, 200)
        check("scaled by $scale", chosen, phone.hold(IN_HAND.tilted(5f, 5f), 500))
    }

    // The same turn the long way round, which a sensor may give.
    val long = Phone(IN_HAND)
    long.hold(IN_HAND, 200)
    val there = IN_HAND.tilted(10f, 18f)
    val negated = Quaternion(-there.w, -there.x, -there.y, -there.z)
    check("the long way round", Outcome.CHOSEN, long.hold(negated, 400))
    check("the long way round", 1, long.grid.lit)

    println("Passed $checks tilt checks")
}
