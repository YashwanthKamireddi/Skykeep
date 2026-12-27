package io.github.yashwanthkamireddi.skykeep.ui

import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Coming back to Skykeep fetches a service only when its last sync is old ([dueForSync]): a tab
 * shown no longer syncs, so this is what keeps the library current, and what keeps a phone that
 * flips between apps from syncing on every return.
 */
class SyncGateTest {
  private val now = 10 * 60 * 60_000L
  private val minute = 60_000L

  private fun due(last: Map<String, Long?>, busy: Set<String> = emptySet()) =
    dueForSync(last.keys.toList(), { last[it] }, { it in busy }, now)

  @Test fun aServiceSyncedMinutesAgoIsLeftAlone() {
    assertEquals(emptyList<String>(), due(mapOf("notes" to now - 2 * minute)))
  }

  @Test fun aServiceNotSyncedForMoreThanFiveMinutesSyncs() {
    assertEquals(listOf("notes"), due(mapOf("notes" to now - 6 * minute)))
  }

  @Test fun aServiceNeverSyncedSyncs() {
    assertEquals(listOf("photos"), due(mapOf("photos" to null)))
  }

  @Test fun oneAlreadySyncingOrWaitingIsNotAskedAgain() {
    assertEquals(emptyList<String>(), due(mapOf("reminders" to null), busy = setOf("reminders")))
  }

  @Test fun aLastSyncAfterNowAfterTheClockWentBackSyncs() {
    assertEquals(listOf("notes"), due(mapOf("notes" to now + 60 * minute)))
  }

  @Test fun eachServiceIsJudgedOnItsOwn() {
    val last = mapOf("notes" to now - minute, "reminders" to now - 30 * minute, "photos" to null)
    assertEquals(listOf("reminders", "photos"), due(last))
  }
}
