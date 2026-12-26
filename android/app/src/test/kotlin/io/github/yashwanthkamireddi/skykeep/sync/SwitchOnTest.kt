package io.github.yashwanthkamireddi.skykeep.sync

import android.provider.CalendarContract
import android.provider.ContactsContract
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * The account's services switched on at every start (switchOn). Each service's own switch is the
 * person's: before, every start turned "Sync Contacts" back on, and contacts were read and
 * written again against their choice.
 */
class SwitchOnTest {
  /** An account's sync settings as Android keeps them: never set until written. */
  private class Switches : SyncSwitches {
    val syncable = HashMap<String, Int>()
    val automatic = HashMap<String, Boolean>()
    override fun syncable(authority: String) = syncable[authority] ?: -1
    override fun setSyncable(authority: String, on: Boolean) { syncable[authority] = if (on) 1 else 0 }
    override fun setAutomatic(authority: String, on: Boolean) { automatic[authority] = on }
  }

  private val contacts = ContactsContract.AUTHORITY
  private val calendar = CalendarContract.AUTHORITY
  private val all: (String) -> Boolean = { true }

  @Test fun aNewAccountSyncsEverything() {
    val s = Switches()
    switchOn(s, all)
    assertEquals(SYNCED.associateWith { 1 }, s.syncable)
    assertEquals(SYNCED.associateWith { true }, s.automatic)
  }

  @Test fun anOffStaysOffAtTheNextStart() {
    val s = Switches()
    switchOn(s, all)
    s.automatic[contacts] = false
    s.automatic[NOTES_AUTHORITY] = false
    switchOn(s, all)
    assertEquals(false, s.automatic[contacts])
    assertEquals(false, s.automatic[NOTES_AUTHORITY])
    assertEquals(1, s.syncable[contacts])
  }

  /** "Not now": the rest syncs, and Contacts and Calendar wait, already on, until allowed. */
  @Test fun withoutAccessContactsAndCalendarWait() {
    val s = Switches()
    var allowed = emptySet<String>()
    switchOn(s) { it !in ACCESS || it in allowed }
    assertEquals(0, s.syncable[contacts])
    assertEquals(0, s.syncable[calendar])
    assertEquals(1, s.syncable[REMINDERS_AUTHORITY])
    allowed = setOf(contacts)
    switchOn(s) { it !in ACCESS || it in allowed }
    assertEquals(1, s.syncable[contacts])
    assertEquals(0, s.syncable[calendar])
    assertEquals(true, s.automatic[contacts])
  }

  /** Stopped as another Apple Account's (every switch off, nothing syncable), then signed in again. */
  @Test fun anAccountStoppedAsAnothersStartsOverWhenBack() {
    val s = Switches()
    for (a in SYNCED) { s.syncable[a] = 0; s.automatic[a] = false }
    switchOn(s, all)
    assertEquals(SYNCED.associateWith { 1 }, s.syncable)
    assertEquals(SYNCED.associateWith { true }, s.automatic)
  }

  /**
   * An iCloud app switched off doesn't sync even when asked (a pull, a change made, a widget's
   * tick); Contacts and Calendar asked for still do, as Android has it, and Android's own
   * Auto-sync off holds back only the syncs on the interval.
   */
  @Test fun anICloudAppSwitchedOffNeverSyncs() {
    for (app in ICLOUD_APPS) {
      assertEquals(false, runs(app, periodic = false, automatic = false, master = true))
      assertEquals(false, runs(app, periodic = true, automatic = false, master = true))
      assertEquals(true, runs(app, periodic = false, automatic = true, master = false))
      assertEquals(false, runs(app, periodic = true, automatic = true, master = false))
    }
    assertEquals(true, runs(contacts, periodic = false, automatic = false, master = true))
    assertEquals(false, runs(contacts, periodic = true, automatic = false, master = true))
  }
}
