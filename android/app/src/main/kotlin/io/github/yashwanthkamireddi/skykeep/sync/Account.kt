package io.github.yashwanthkamireddi.skykeep.sync

import android.accounts.Account
import android.Manifest
import android.accounts.AccountManager
import android.content.ContentResolver
import android.content.Context
import android.content.pm.PackageManager
import android.provider.CalendarContract
import android.provider.ContactsContract
import androidx.core.content.ContextCompat

/** The account type Android files Skykeep's contacts and calendars under. */
val ACCOUNT_TYPE = "${io.github.yashwanthkamireddi.skykeep.BuildConfig.APPLICATION_ID}.account"

/** How often Android syncs on its own unless chosen in Settings: hourly, gentle on the battery. */
const val SYNC_EVERY_SECONDS = 60L * 60

/** The interval chosen in Settings, in seconds. */
fun syncEvery(context: Context): Long =
  context.getSharedPreferences("settings", Context.MODE_PRIVATE).getLong("syncEvery", SYNC_EVERY_SECONDS)

/** What the account syncs: Contacts, Calendar, and Reminders, Notes and Photos (the engine's own library). */
val SYNCED = listOf(ContactsContract.AUTHORITY, CalendarContract.AUTHORITY, REMINDERS_AUTHORITY, NOTES_AUTHORITY, PHOTOS_AUTHORITY)

/**
 * iCloud's apps that Skykeep shows itself. Each one's switch (Account › iCloud, or Android's own
 * account settings: the same setting, syncAutomatically) is the whole of its sync, as on iPhone's
 * Settings › iCloud: off, nothing of it is fetched or sent, not even when asked for. Its library
 * stays on the phone as it is, and changes made meanwhile wait in the outbox until it is back on.
 */
val ICLOUD_APPS = listOf(NOTES_AUTHORITY, REMINDERS_AUTHORITY, PHOTOS_AUTHORITY)

/**
 * Whether a pass of `authority` runs. One on the interval only while the account syncs it on its
 * own (`automatic`, under Android's `master` switch). One asked for (a pull, a change made, Sync
 * Now) runs too, except for an iCloud app switched off; Contacts and Calendar keep Android's
 * rule, where a sync asked for runs whatever the switch says.
 */
internal fun runs(authority: String, periodic: Boolean, automatic: Boolean, master: Boolean): Boolean =
  if (periodic) master && automatic else automatic || authority !in ICLOUD_APPS

/** Whether `authority` is an iCloud app the person switched off on `account` ([ICLOUD_APPS]). */
fun switchedOff(account: Account, authority: String): Boolean =
  !runs(authority, periodic = false, automatic = ContentResolver.getSyncAutomatically(account, authority), master = true)

/** Whether `authority` is switched off for the signed-in account (false with none). */
fun switchedOff(context: Context, authority: String): Boolean =
  currentAccount(context)?.let { switchedOff(it, authority) } ?: false

/**
 * The services that write into the phone's own Contacts and Calendar, and the access each needs.
 * Each syncs only once the person allows it; the others never need anything from the phone.
 */
val ACCESS = mapOf(
  ContactsContract.AUTHORITY to arrayOf(Manifest.permission.READ_CONTACTS, Manifest.permission.WRITE_CONTACTS),
  CalendarContract.AUTHORITY to arrayOf(Manifest.permission.READ_CALENDAR, Manifest.permission.WRITE_CALENDAR),
)

/** Whether `authority` has the access it needs on this phone now (always, for one that needs none). */
fun permitted(context: Context, authority: String): Boolean =
  ACCESS[authority].orEmpty().all { ContextCompat.checkSelfPermission(context, it) == PackageManager.PERMISSION_GRANTED }

/** A new interval: kept, and given to the account's periodic work (SyncWork.every). */
fun setSyncEvery(context: Context, account: Account?, seconds: Long) {
  context.getSharedPreferences("settings", Context.MODE_PRIVATE).edit().putLong("syncEvery", seconds).apply()
  if (account == null) return
  val tag = Work.tagOf(context, account) ?: return
  SyncWork.every(context, account, tag, seconds)
}

/** Where an account keeps the tag of the Apple Account it syncs for (the engine's account tag). */
internal const val ACCOUNT_OWNER = "account"

/** The phone account syncing now, by name: set when the signed-in Apple Account's is made. */
private const val CURRENT = "phoneAccount"

/**
 * The Skykeep account for an Apple Account, created once, marked with the Apple Account's tag and
 * its services switched on ([switchOn]). No password is kept in it: the session lives sealed in
 * the Keystore. Made right after signing in, whatever the person answered about Contacts and
 * Calendar: Reminders, Notes, Photos and Drive work without them. Run again on every start, so an
 * account made before a service synced gains it, and Contacts and Calendar follow their access.
 *
 * Any other Skykeep account on the phone (an earlier Apple Account's, kept when someone else
 * signed in) stops syncing here: its contacts and calendars stay as they are, and nothing of
 * this account's iCloud is ever written into them, nor theirs sent to it.
 */
fun ensureAccount(context: Context, appleId: String, tag: String): Account {
  val account = Account(appleId, ACCOUNT_TYPE)
  val manager = AccountManager.get(context)
  val all = manager.getAccountsByType(ACCOUNT_TYPE)
  if (all.none { it == account }) manager.addAccountExplicitly(account, null, null)
  manager.setUserData(account, ACCOUNT_OWNER, tag)
  context.getSharedPreferences("settings", Context.MODE_PRIVATE).edit().putString(CURRENT, appleId).commit()
  for (other in all) if (other != account) stopSyncing(context, other, tag)
  switchOn(context, account)
  // iCloud sends no push a third-party app can receive, so the account syncs on a schedule:
  // WorkManager batches it with other apps' work, waits for a network, and skips a low battery.
  SyncWork.every(context, account, tag, syncEvery(context))
  // New photos noticed as they are taken, when backup is on.
  PhotoBackup.schedule(context)
  // The Files app shows this account's iCloud Drive now.
  DriveProvider.rootsChanged(context)
  return account
}

/**
 * The account's services made syncable here, Contacts and Calendar only while they have access,
 * and each one's own switch (Skykeep's, or Settings › Accounts) turned on the first time only.
 * Safe to run at any time; run again when access is given, the person's own "off" stays off.
 */
fun switchOn(context: Context, account: Account) = switchOn(ResolverSwitches(account)) { permitted(context, it) }

/** The account's sync settings as [switchOn] reads and writes them: Android's own, or a test's. */
internal interface SyncSwitches {
  /** Android's isSyncable: negative when never set, 0 when not synced here, positive when it is. */
  fun syncable(authority: String): Int
  fun setSyncable(authority: String, on: Boolean)
  fun setAutomatic(authority: String, on: Boolean)
}

private class ResolverSwitches(val account: Account) : SyncSwitches {
  override fun syncable(authority: String) = ContentResolver.getIsSyncable(account, authority)
  override fun setSyncable(authority: String, on: Boolean) = ContentResolver.setIsSyncable(account, authority, if (on) 1 else 0)
  override fun setAutomatic(authority: String, on: Boolean) = ContentResolver.setSyncAutomatically(account, authority, on)
}

/**
 * Whether a service syncs here (isSyncable) is Skykeep's to say: its access, and the account
 * being the signed-in Apple Account's. Whether it syncs on its own (syncAutomatically) is the
 * person's: set on once, when the service is new to the account, and never written over after.
 * Before, every start set it on again, so "Sync Contacts" turned off lasted until the app was
 * next opened. An account that was stopped as another's ([stopSyncing] set its own services to
 * not syncable and their switches off) starts over as new when its Apple Account is back.
 */
internal fun switchOn(switches: SyncSwitches, permitted: (String) -> Boolean) {
  val back = SYNCED.filter { it !in ACCESS }.any { switches.syncable(it) == 0 }
  for (authority in SYNCED) {
    val fresh = back || switches.syncable(authority) < 0
    switches.setSyncable(authority, permitted(authority))
    if (fresh) switches.setAutomatic(authority, true)
  }
}

/**
 * An account no longer synced on its own nor offered a sync: its rows stay, untouched, and its
 * background work stops (never the signed-in account's, should both carry its tag).
 */
private fun stopSyncing(context: Context, account: Account, current: String) {
  Work.tagOf(context, account)?.takeIf { it != current }?.let { Work.cancelAll(context, it) }
  for (authority in SYNCED) {
    ContentResolver.cancelSync(account, authority)
    ContentResolver.removePeriodicSync(account, authority, android.os.Bundle.EMPTY)
    ContentResolver.setSyncAutomatically(account, authority, false)
    ContentResolver.setIsSyncable(account, authority, 0)
  }
}

/**
 * The phone account of the Apple Account signed in, if it has one here: the one last made by
 * [ensureAccount]; an account from before that was kept is taken when it is the only one.
 */
fun currentAccount(context: Context): Account? {
  val all = AccountManager.get(context).getAccountsByType(ACCOUNT_TYPE)
  val name = context.getSharedPreferences("settings", Context.MODE_PRIVATE).getString(CURRENT, null)
  return if (name != null) all.firstOrNull { it.name == name } else all.singleOrNull()
}

/**
 * Whether a sync Android asks for on `account` is for the Apple Account signed in now: its tag
 * the engine's. Every adapter asks first, so a second account's contacts and calendars are
 * never read with this session, nor this session's changes sent from them. An account made
 * before accounts were tagged is this one's when its name is the Apple ID signed in, and is
 * marked so. With no session, nothing is anyone's.
 */
fun syncsFor(context: Context, engine: uniffi.quince_mobile.AccountInterface, account: Account): Boolean {
  // Android's sync services can be asked about any account; only Skykeep's own are read.
  if (account.type != ACCOUNT_TYPE) return false
  val tag = engine.accountTag() ?: return false
  val manager = AccountManager.get(context)
  val owner = runCatching { manager.getUserData(account, ACCOUNT_OWNER) }.getOrElse { return false }
  if (owner != null) return owner == tag
  if (engine.appleId()?.equals(account.name, ignoreCase = true) != true) return false
  manager.setUserData(account, ACCOUNT_OWNER, tag)
  return true
}

/** The adapters' first step: a sync for another account's phone account is refused and stopped. */
fun refuseOthers(context: Context, engine: uniffi.quince_mobile.AccountInterface, account: Account, authority: String): Boolean {
  if (syncsFor(context, engine, account)) return false
  if (account.type == ACCOUNT_TYPE) ContentResolver.setIsSyncable(account, authority, 0)
  return true
}
