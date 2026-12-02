package io.github.yashwanthkamireddi.skykeep

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test
import uniffi.quince_mobile.EngineException
import uniffi.quince_mobile.InternalException

/**
 * A sign-in step that fails is said under the fields, whatever failed in the engine. A panic in
 * Rust reaches Kotlin as an InternalException, which the sign-in screen didn't catch: it closed
 * Skykeep mid sign-in.
 */
class SignInProblemTest {
  private val fault = "Skykeep couldn't finish signing in. Try again."

  @Test fun applesWordsAreSaid() {
    assertEquals("Your Apple Account or password was entered incorrectly.", signInProblem(EngineException.Failed("Your Apple Account or password was entered incorrectly."), fault))
  }

  @Test fun aFaultInsideTheEngineIsSaidNotThrown() {
    assertEquals(fault, signInProblem(InternalException("called `Option::unwrap()` on a `None` value"), fault))
  }

  @Test fun anythingElseIsThrownOn() {
    assertThrows(IllegalStateException::class.java) { signInProblem(IllegalStateException("not the engine"), fault) }
  }
}
