package io.github.yashwanthkamireddi.skykeep.ui

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * The screens never read the session while drawing. The engine holds the session for as long as
 * it asks Apple about it (`Account::reopen` on opening, behind Home; `ensure_session` before every
 * background sync: up to 15 s to connect and 60 s to answer), so a call that reads it from a
 * `remember { }` waits for the network on the main thread. Home's Apple ID was read that way:
 * Home froze on every opening on a slow network, long enough for "Skykeep isn't responding".
 */
class SessionOffMainTest {
  /** The engine's calls that wait on the session (quince-mobile's `self.client()`). */
  private val session = listOf(
    "appleId", "accountTag", "hasSession", "accountProfile", "ensureSession", "reopen", "resume",
    "dataAccessStanding", "dataAccessAsk", "dataAccessFollow", "signOut", "forgetAccount",
  )

  @Test fun noScreenReadsTheSessionWhileDrawing() {
    val read = Regex("""remember\s*(\([^)]*\))?\s*\{[^}]*\bengine\.(${session.joinToString("|")})\(""")
    val screens = File("src/main/kotlin/io/github/yashwanthkamireddi/skykeep").walk()
      .filter { it.extension == "kt" && "/sync/" !in it.path }
    val found = screens.flatMap { file -> read.findAll(file.readText()).map { "${file.name}: ${it.value}" } }.toList()
    assertEquals(emptyList<String>(), found)
  }
}
