package dev.loma.probe

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class BuildArgsTest {
    private val str = String::class.java
    private val int = Int::class.javaPrimitiveType!!
    private val payload = StringBuilder("clip") // แทน ClipData ที่ไม่มีใน JVM

    @Test fun android15Read() = assertArrayEquals(
        arrayOf<Any?>("pkg", null, 0, 0), buildArgs(arrayOf(str, str, int, int), "pkg", null))

    @Test fun olderRead() = assertArrayEquals(
        arrayOf<Any?>("pkg", 0), buildArgs(arrayOf(str, int), "pkg", null))

    @Test fun writeWithPayload() = assertArrayEquals(
        arrayOf<Any?>(payload, "pkg", null, 0, 0),
        buildArgs(arrayOf(StringBuilder::class.java, str, str, int, int), "pkg", payload))

    @Test fun missingPayloadSlotFails() {
        assertThrows(IllegalArgumentException::class.java) { buildArgs(arrayOf(str, int), "pkg", payload) }
    }

    @Test fun unknownTypeFails() {
        assertThrows(IllegalArgumentException::class.java) { buildArgs(arrayOf(str, List::class.java), "pkg", null) }
    }
}
