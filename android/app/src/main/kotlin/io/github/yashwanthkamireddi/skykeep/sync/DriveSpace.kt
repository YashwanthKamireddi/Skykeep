package io.github.yashwanthkamireddi.skykeep.sync

import android.content.Context
import io.github.yashwanthkamireddi.skykeep.Engine

/**
 * iCloud's storage, used and total, as Apple last said it: kept on the phone so the Files app's
 * root and Drive's meter show it at once, without asking Apple first, and asked again at most
 * every few minutes. Per account (its tag), so another account's never shows.
 */
object DriveSpace {
  private const val EVERY_MS = 5 * 60_000L
  private fun prefs(context: Context) = context.getSharedPreferences("drive-space", Context.MODE_PRIVATE)

  /** Used and total bytes, as last known for [tag]; null when never asked. */
  fun known(context: Context, tag: String?): Pair<Long, Long>? {
    tag ?: return null
    val p = prefs(context)
    if (p.getString("tag", null) != tag) return null
    val total = p.getLong("total", -1)
    return if (total > 0) p.getLong("used", 0) to total else null
  }

  /** Asked of Apple now (unless asked lately and [force] isn't set); true when it changed. */
  fun refresh(context: Context, engine: uniffi.quince_mobile.AccountInterface = Engine.account(context), force: Boolean = false): Boolean {
    val tag = runCatching { engine.accountTag() }.getOrNull() ?: return false
    val p = prefs(context)
    val now = System.currentTimeMillis()
    if (!force && p.getString("tag", null) == tag && now - p.getLong("at", 0) < EVERY_MS) return false
    val space = runCatching { engine.driveSpace() }.getOrNull()?.takeIf { it.size == 2 } ?: return false
    val (used, total) = space[0].toLong() to space[1].toLong()
    val changed = known(context, tag) != (used to total)
    p.edit().putString("tag", tag).putLong("used", used).putLong("total", total).putLong("at", now).apply()
    return changed
  }
}
