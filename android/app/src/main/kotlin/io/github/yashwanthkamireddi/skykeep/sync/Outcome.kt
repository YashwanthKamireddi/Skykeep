package io.github.yashwanthkamireddi.skykeep.sync

import android.content.Context
import android.content.SharedPreferences
import androidx.annotation.PluralsRes
import io.github.yashwanthkamireddi.skykeep.R

/**
 * What the last sync of Contacts and of Calendar did, kept for the app's screen: Android runs
 * the syncs (the adapters in Services.kt) and says only whether one is running, never how it
 * went. The adapters write it here; the screen reads it and is told when it changes.
 */
object Outcome {
  private const val FILE = "sync-outcome"

  /**
   * `okAt`: the last time it synced cleanly, which the error wording names. `onlyHere`: how many
   * items iCloud couldn't take stay on this phone alone, and `why` (the first one's reason): said
   * for as long as it is true, not only by the sync that found it.
   */
  data class Last(
    val at: Long, val ok: Boolean, val said: String, val okAt: Long, val onlyHere: Int = 0, val why: String? = null,
    /** Advanced Data Protection holds it until the person approves: waiting, not failed. */
    val paused: Boolean = false,
    /** Apple ended the session: nothing syncs until the person signs in again. */
    val signIn: Boolean = false,
  ) {
    /**
     * Whether Account says "Sign in again" for it: Apple ended the session (as the background work
     * found it), or the engine's own words say a sign-in is what failed.
     */
    fun asksSignIn(): Boolean =
      !ok && (signIn || said.contains("session", ignoreCase = true) || said.contains("sign in", ignoreCase = true))
  }

  private fun prefs(context: Context): SharedPreferences =
    context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE)

  fun record(
    context: Context, authority: String, ok: Boolean, said: String, held: Int = 0,
    onlyHere: Int = 0, why: String? = null, paused: Boolean = false,
  ) {
    prefs(context).edit()
      .putLong("$authority.at", System.currentTimeMillis())
      .putBoolean("$authority.ok", ok)
      .putString("$authority.said", said)
      .putInt("$authority.held", held)
      .putInt("$authority.onlyHere", onlyHere)
      .putString("$authority.why", why)
      .putBoolean("$authority.paused", paused)
      .putBoolean("$authority.signIn", false)
      // Waiting on an approval read nothing: the last clean sync stays the one before it.
      .apply { if (ok && !paused) putLong("$authority.okAt", System.currentTimeMillis()) }
      .apply()
  }

  /**
   * Apple ended the session, found before `authority`'s pass (SyncWork): nothing was read, and
   * nothing will be until the person signs in again. Recorded as that, so Account says "Sign in
   * again" rather than the last sync's words, and a Sync Now asked meanwhile is answered. What
   * the last sync found held or only on this phone stays as it was.
   */
  fun signInNeeded(context: Context, authority: String, said: String) {
    prefs(context).edit()
      .putLong("$authority.at", System.currentTimeMillis())
      .putBoolean("$authority.ok", false)
      .putString("$authority.said", said)
      .putBoolean("$authority.paused", false)
      .putBoolean("$authority.signIn", true)
      .apply()
  }

  /**
   * Signed in again: no service says "Sign in again" any more; each is not synced yet until its
   * first sync since, which the sign-in asks for. Its last clean sync is kept.
   */
  fun signedInAgain(context: Context) {
    val p = prefs(context)
    val edit = p.edit()
    for (key in p.all.keys.filter { it.endsWith(".signIn") && p.getBoolean(it, false) }) {
      val authority = key.removeSuffix(".signIn")
      for (part in listOf("at", "ok", "said", "signIn")) edit.remove("$authority.$part")
    }
    edit.commit()
  }

  /** How many cards the last sync held back (iCloud listed far fewer than the phone has). */
  fun held(context: Context, authority: String): Int = prefs(context).getInt("$authority.held", 0)

  /** The person confirmed those removals: the next sync makes them, once. */
  fun confirmMassRemoval(context: Context, authority: String) {
    prefs(context).edit().putBoolean("$authority.confirmed", true).apply()
  }

  /** Whether removals were confirmed — and, asked, the confirmation is spent. */
  fun massRemovalConfirmed(context: Context, authority: String): Boolean {
    val p = prefs(context)
    val yes = p.getBoolean("$authority.confirmed", false)
    if (yes) p.edit().putBoolean("$authority.confirmed", false).apply()
    return yes
  }

  fun last(context: Context, authority: String): Last? {
    val p = prefs(context)
    val said = p.getString("$authority.said", null) ?: return null
    return Last(
      p.getLong("$authority.at", 0), p.getBoolean("$authority.ok", false), said, p.getLong("$authority.okAt", 0),
      p.getInt("$authority.onlyHere", 0), p.getString("$authority.why", null),
      p.getBoolean("$authority.paused", false), p.getBoolean("$authority.signIn", false),
    )
  }

  /**
   * Whether Account says the phone's battery saver held syncing back: nothing synced cleanly for
   * two days, though something has before. Not when Apple ended the session: background syncing
   * stopped for that, and signing in again, not a battery setting, is what brings it back.
   */
  fun pausedByPhone(last: Collection<Last?>, now: Long): Boolean {
    if (last.any { it?.asksSignIn() == true }) return false
    val lastGood = last.mapNotNull { it?.okAt?.takeIf { t -> t > 0 } }.maxOrNull() ?: return false
    return now - lastGood > 48 * 3_600_000L
  }

  /** Told of every new outcome until the returned function is called. */
  fun watch(context: Context, changed: () -> Unit): () -> Unit {
    val listener = SharedPreferences.OnSharedPreferenceChangeListener { _, _ -> changed() }
    val p = prefs(context)
    p.registerOnSharedPreferenceChangeListener(listener)
    return { p.unregisterOnSharedPreferenceChangeListener(listener) }
  }

  /**
   * A reason fit to show a person: words, not a token. A run of 24 letters, digits or base64
   * signs with no space is an identifier or encoded data (Apple's answers carry both), which
   * says nothing to anyone reading it (#310): such a reason is not shown.
   */
  fun readable(reason: String?): String? {
    val text = reason?.trim()?.takeIf { it.isNotEmpty() } ?: return null
    if (Regex("[A-Za-z0-9+/=_-]{24,}").containsMatchIn(text)) return null
    return text.takeIf { ' ' in it }
  }

  /**
   * A reason as a sentence of its own: a capital first, a full stop last ("this needs a fresh
   * sign-in"). A name that starts small stays as it is: "iCloud", never "ICloud".
   */
  fun sentence(reason: String): String {
    val trimmed = reason.trim()
    val text = if (trimmed.getOrNull(1)?.isUpperCase() == true) trimmed else trimmed.replaceFirstChar { it.uppercaseChar() }
    return if (text.last() in ".!?。") text else "$text."
  }
}

/**
 * A sync's summary is kept as words and shown as they are: written in the person's language
 * (the screen shows its first part, before " · "), so the parts are joined with " · " in code.
 */
internal const val SAID_JOIN = " · "

/** "3 notes", "1 Notiz": a count in the person's language, for a sync's summary. */
internal fun Context.count(@PluralsRes id: Int, n: Number, vararg more: Any): String =
  resources.getQuantityString(id, n.toInt(), n.toInt(), *more)

/** "12 notes in 3 folders": what was read, then where, in the order each language puts them. */
internal fun Context.countIn(@PluralsRes what: Int, n: Number, @PluralsRes where: Int, m: Number): String =
  getString(R.string.sync_count_in, count(what, n), count(where, m))

/** What the changes made on this phone did: sent, left to send again, refused, held. */
internal fun Context.sentParts(sent: Int, later: Int, failed: Int, reason: String?, held: Int): List<String> = buildList {
  if (sent > 0) add(count(R.plurals.sync_sent, sent))
  if (later > 0) add(count(R.plurals.sync_to_send_again, later))
  if (failed > 0) add(count(R.plurals.sync_refused, failed, reason ?: ""))
  if (held > 0) add(count(R.plurals.sync_held_here, held))
}
