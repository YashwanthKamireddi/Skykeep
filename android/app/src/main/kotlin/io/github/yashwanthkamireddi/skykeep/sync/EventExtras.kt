package io.github.yashwanthkamireddi.skykeep.sync

import org.json.JSONArray
import org.json.JSONObject

/**
 * What an edit made in Skykeep's Calendar says beyond an event row's own columns, kept on the row
 * (SYNC_DATA6) until the change is sent: the alerts set ([alerts], minutes before the start, as
 * Apple counts them), a repeat set ([repeat], its RRULE, empty for Never), a link set ([url], empty
 * for none), Show As set ([free]), and whether the change is for this occurrence and every one
 * after it ([future], "All Future Events"). An iCloud
 * occurrence's row has no column for any of them, and a column left as it was can't tell "not
 * changed" from "cleared", so only what the person changed is ever written here.
 */
internal data class EventExtras(val alerts: List<Int>? = null, val repeat: String? = null, val future: Boolean = false, val url: String? = null, val free: Boolean? = null) {
  val empty get() = alerts == null && repeat == null && !future && url == null && free == null

  /** A later edit laid over this one, both not yet sent: what the later one set wins. */
  fun then(later: EventExtras) = EventExtras(later.alerts ?: alerts, later.repeat ?: repeat, future || later.future, later.url ?: url, later.free ?: free)

  /** As kept on the row; null when there is nothing to keep. */
  fun json(): String? = if (empty) null else JSONObject().apply {
    alerts?.let { a -> put("alerts", JSONArray().apply { a.forEach { put(it) } }) }
    repeat?.let { put("repeat", it) }
    url?.let { put("url", it) }
    free?.let { put("free", it) }
    if (future) put("scope", "future")
  }.toString()

  companion object {
    /** The row's extras; none for a row without (or with unreadable) ones. */
    fun parse(s: String?): EventExtras {
      if (s.isNullOrBlank()) return EventExtras()
      return runCatching {
        val o = JSONObject(s)
        EventExtras(
          alerts = o.optJSONArray("alerts")?.let { a -> (0 until a.length()).map { a.getInt(it) } },
          repeat = if (o.has("repeat") && !o.isNull("repeat")) o.getString("repeat") else null,
          future = o.optString("scope") == "future",
          url = if (o.has("url")) o.getString("url") else null,
          free = if (o.has("free")) o.getBoolean("free") else null,
        )
      }.getOrDefault(EventExtras())
    }
  }
}

/** The series an iCloud occurrence's id belongs to (`<series>__<start>`), or null for an event. */
internal fun seriesOf(guid: String?): String? = guid?.takeIf { "__" in it }?.substringBefore("__")
