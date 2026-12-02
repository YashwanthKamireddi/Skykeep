package io.github.yashwanthkamireddi.skykeep.sync

import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

/**
 * Every DocumentsProvider entry point that asks the engine hands its refusal to the Files app as
 * "file not found" (engineCall), or reads past it (runCatching): an engine error reaching another
 * app as an unknown failure, or a fault inside the engine as a crash, is never an answer.
 */
class DriveProviderGuardTest {
  @Test fun everyEntryPointThatAsksTheEngineIsGuarded() {
    val src = listOf("app/src/main/kotlin", "src/main/kotlin").map { File(it) }.first { it.exists() }
      .resolve("io/github/yashwanthkamireddi/skykeep/sync/DriveProvider.kt").readText()
    val unguarded = Regex("""\n  override fun (\w+)\(""").findAll(src).mapNotNull { m ->
      val start = m.range.first
      val next = Regex("""\n  (override |private |fun |/\*\*)""").find(src, m.range.last)?.range?.first ?: src.length
      val body = src.substring(start, next)
      val signature = body.lineSequence().drop(1).take(2).joinToString(" ")
      val guardedWhole = "= engineCall" in signature
      val bare = body.lineSequence().drop(2).filter { "engine." in it && "runCatching" !in it }.toList()
      m.groupValues[1].takeIf { !guardedWhole && bare.isNotEmpty() }
    }.toList()
    assertEquals("entry points asking the engine unguarded", emptyList<String>(), unguarded)
  }
}
