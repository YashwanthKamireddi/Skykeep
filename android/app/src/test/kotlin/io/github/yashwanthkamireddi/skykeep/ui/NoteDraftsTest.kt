package io.github.yashwanthkamireddi.skykeep.ui

import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.util.concurrent.atomic.AtomicInteger

/** A new note is made once, however many saves race to make it; its text keeps the last one. */
class NoteDraftsTest {
  private class Engine : NoteWriter {
    val creates = AtomicInteger()
    val texts = HashMap<String, String>()
    override fun noteSave(guid: String, text: String) { synchronized(texts) { texts[guid] = text } }
    override fun noteCreate(folder: String?, text: String): String {
      Thread.sleep(30) // Apple's answer takes a moment: the race the screen saw.
      val g = "n${creates.incrementAndGet()}"
      synchronized(texts) { texts[g] = text }
      return g
    }
  }

  @Test fun racingSavesOfOneDraftMakeOneNote() = runBlocking {
    val engine = Engine()
    // The pause after typing, leaving the note and the app stopping, all before the first
    // answer: each with no guid yet, as a rotation leaves them.
    val guids = listOf("Hello", "Hello w", "Hello world").map { t ->
      async(kotlinx.coroutines.Dispatchers.Default) { NoteDrafts.persist(engine, "draft-a", null, null, t) }
    }.awaitAll()
    assertEquals(1, engine.creates.get())
    assertEquals(setOf("n1"), guids.toSet())
  }

  @Test fun anEmptyDraftIsNeverMade() = runBlocking {
    val engine = Engine()
    assertNull(NoteDrafts.persist(engine, "draft-b", null, null, "  "))
    assertEquals(0, engine.creates.get())
  }

  @Test fun aNoteAlreadyMadeIsSaved() = runBlocking {
    val engine = Engine()
    assertEquals("x", NoteDrafts.persist(engine, "draft-c", "x", null, "text"))
    assertEquals(0, engine.creates.get())
    assertEquals("text", engine.texts["x"])
  }
}
