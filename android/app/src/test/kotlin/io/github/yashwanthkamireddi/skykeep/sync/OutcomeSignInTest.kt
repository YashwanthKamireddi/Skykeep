package io.github.yashwanthkamireddi.skykeep.sync

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Apple ending the session in the background is said on Home as "Sign in again", in every
 * language, and never as the phone's battery saver holding syncing back. Before, the background
 * work stopped without a word: each card kept its last sync ("Up to date, 3 days ago"), and two
 * days on Home told the person to change a battery setting.
 */
class OutcomeSignInTest {
  private val hour = 3_600_000L
  private val now = 1_000 * hour

  private fun synced(at: Long) = Outcome.Last(at = at, ok = true, said = "12 notes", okAt = at)

  /** Recorded in German, where the words say nothing a match on English could find. */
  private fun ended(okAt: Long) =
    Outcome.Last(at = now, ok = false, said = "Melde dich erneut bei Skykeep an", okAt = okAt, signIn = true)

  @Test fun anEndedSessionAsksForSignInInAnyLanguage() {
    assertTrue(ended(okAt = now - 72 * hour).asksSignIn())
    // The engine's own English words for it still count.
    assertTrue(Outcome.Last(now, false, "Sign in to see your notes.", 0).asksSignIn())
    assertFalse(Outcome.Last(now, false, "Apple’s servers are busy.", 0).asksSignIn())
    assertFalse(synced(now).asksSignIn())
  }

  @Test fun theBatterySaverIsNotBlamedForAnEndedSession() {
    val stale = synced(now - 72 * hour)
    assertTrue(Outcome.pausedByPhone(listOf(stale, null), now))
    assertFalse(Outcome.pausedByPhone(listOf(stale, ended(okAt = now - 72 * hour)), now))
  }

  @Test fun theBatterySaverIsNamedOnlyAfterTwoDays() {
    assertFalse(Outcome.pausedByPhone(listOf(synced(now - 47 * hour)), now))
    assertFalse(Outcome.pausedByPhone(listOf(null, null), now))
    assertTrue(Outcome.pausedByPhone(listOf(synced(now - 49 * hour)), now))
  }
}
