package dev.kofler.zenosyne.fitness

/** What a sensor sends, as Bluetooth's Heart Rate Service has it. */
internal object HeartRate {
    fun of(value: ByteArray): Int? {
        fun byte(index: Int) = value.getOrNull(index)?.let { it.toInt() and 0xff }
        val long = (byte(0) ?: return null) and 1 != 0
        return if (long) (byte(1) ?: return null) or ((byte(2) ?: return null) shl 8) else byte(1)
    }
}
