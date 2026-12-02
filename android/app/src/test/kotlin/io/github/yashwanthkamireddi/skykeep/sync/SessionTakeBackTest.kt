package io.github.yashwanthkamireddi.skykeep.sync

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.quince_mobile.Reopened
import uniffi.quince_mobile.SessionState

/** A "session ended" mark is taken back only on Apple's own word that the session is alive. */
class SessionTakeBackTest {
  @Test fun aliveAfterTheLibraryOpenedTakesTheMarkBack() {
    assertTrue(SessionEnded.canTakeBack(true, Reopened.LIBRARY, SessionState.ALIVE))
  }

  @Test fun offlineOrAskingProvesNothing() {
    assertFalse(SessionEnded.canTakeBack(true, Reopened.LIBRARY, SessionState.AWAY))
    assertFalse(SessionEnded.canTakeBack(true, Reopened.LIBRARY, SessionState.SIGN_IN))
    assertFalse(SessionEnded.canTakeBack(true, Reopened.LIBRARY, SessionState.CODE))
    assertFalse(SessionEnded.canTakeBack(true, Reopened.LIBRARY, null))
  }

  @Test fun aSignInOrCodeAskedKeepsTheMark() {
    assertFalse(SessionEnded.canTakeBack(true, Reopened.SIGN_IN, SessionState.ALIVE))
    assertFalse(SessionEnded.canTakeBack(true, Reopened.CODE, SessionState.ALIVE))
    assertFalse(SessionEnded.canTakeBack(true, null, SessionState.ALIVE))
  }

  @Test fun nothingMarkedNothingTaken() {
    assertFalse(SessionEnded.canTakeBack(false, Reopened.LIBRARY, SessionState.ALIVE))
  }
}
