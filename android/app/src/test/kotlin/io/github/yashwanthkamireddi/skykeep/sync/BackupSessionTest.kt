package io.github.yashwanthkamireddi.skykeep.sync

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.quince_mobile.SessionState

/**
 * Photo backup takes the session up before it sends, as every sync does. Before, a run went
 * ahead whatever the session was, each photo failed, and each failure counted against the photo:
 * after Tries.MOST runs with a lapsed or ended session, new photos were let go of for good.
 */
class BackupSessionTest {
  private fun before(ended: Boolean, state: SessionState) = runBlocking { PhotoBackup.before(ended) { state } }

  @Test fun onlyALiveSessionSends() {
    assertEquals(PhotoBackup.Before.Send, before(false, SessionState.ALIVE))
    // Out of reach or busy: the run waits, and no photo is counted as failed.
    assertEquals(PhotoBackup.Before.Later, before(false, SessionState.AWAY))
    assertEquals(PhotoBackup.Before.Ended, before(false, SessionState.SIGN_IN))
    assertEquals(PhotoBackup.Before.Ended, before(false, SessionState.CODE))
    assertEquals(PhotoBackup.Before.Stop, before(false, SessionState.SIGNED_OUT))
  }

  /** Ended already: Apple is not asked again, and nothing is sent until a sign-in. */
  @Test fun anEndedSessionAsksNothing() {
    val stop = runBlocking { PhotoBackup.before(ended = true) { error("Apple asked after the session ended") } }
    assertEquals(PhotoBackup.Before.Stop, stop)
  }
}
