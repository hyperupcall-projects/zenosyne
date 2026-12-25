package dev.kofler.zenosyne.fitness

/** Run with scripts/test-heart-rate.sh; no Android runtime or sensor needed. */
fun main() {
    var checks = 0
    fun check(expected: Int?, vararg sent: Int) {
        checks++
        val read = HeartRate.of(ByteArray(sent.size) { sent[it].toByte() })
        if (read != expected) throw AssertionError("${sent.toList()} was read as $read, not $expected")
    }

    // The lowest bit of the first byte says whether the rate takes two bytes.
    check(72, 0x00, 72)
    check(200, 0x00, 200)
    check(72, 0x01, 72, 0)
    check(300, 0x01, 0x2c, 0x01)
    // Contact, energy and beat intervals change nothing about it.
    check(148, 0x16, 148, 0x10, 0x03)
    check(148, 0x1f, 148, 0, 0x20, 0x01, 0x10, 0x03)
    // Cut short.
    check(null)
    check(null, 0x00)
    check(null, 0x01, 72)
    println("Passed $checks heart rate checks")
}
