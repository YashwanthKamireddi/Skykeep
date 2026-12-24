package io.github.yashwanthkamireddi.skykeep.widgets

import android.app.AlarmManager
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import androidx.compose.ui.graphics.Color
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.longPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.core.stringSetPreferencesKey
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.state.updateAppWidgetState
import io.github.yashwanthkamireddi.skykeep.Engine
import io.github.yashwanthkamireddi.skykeep.Clock
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.REMINDERS_AUTHORITY
import io.github.yashwanthkamireddi.skykeep.sync.ReminderAlerts
import io.github.yashwanthkamireddi.skykeep.sync.currentAccount
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import java.time.ZonedDateTime
import uniffi.quince_mobile.RCounts
import uniffi.quince_mobile.RItem
import uniffi.quince_mobile.RList
import uniffi.quince_mobile.RView

/** Preferences keys stored per widget instance in Glance's DataStore. */
object WidgetPrefs {
  val VIEW_KIND = stringPreferencesKey("view_kind")
  val LIST_GUID = stringPreferencesKey("list_guid")
  val REVISION = longPreferencesKey("revision")

  /** Reminders ticked on this widget a moment ago: drawn ticked until they leave, as an iPhone does. */
  val TICKED = stringSetPreferencesKey("ticked")
}

/** Snapshot rendered by [RemindersWidget]. */
data class RemindersSnapshot(
  val signedIn: Boolean,
  val viewKind: String,
  val listGuid: String?,
  val defaultTargetListGuid: String?,
  val title: String,
  val accentColor: Color,
  val counts: RCounts?,
  val lists: List<RList>,
  val items: List<RItem>,
  val subItemGuids: Set<String>,
  /** Open reminders past [WidgetUpdates.MOST_ROWS], not drawn; the header counts them. */
  val more: Int = 0,
)

/**
 * The widgets' date words in the language Skykeep is shown in, and times on the phone's own clock.
 */
fun DayWords.Companion.of(context: Context): DayWords {
  val locale = context.resources.configuration.locales[0]
  return DayWords(
    today = context.getString(R.string.day_today),
    tomorrow = context.getString(R.string.day_tomorrow),
    yesterday = context.getString(R.string.day_yesterday),
    dayAndTime = context.getString(R.string.widget_day_and_time),
    time = Clock.time(context, locale),
  )
}

object WidgetData {
  fun loadReminders(context: Context, prefs: Preferences? = null): RemindersSnapshot {
    val engine = Engine.account(context)
    if (!engine.hasSession()) {
      return RemindersSnapshot(
        signedIn = false,
        viewKind = SmartPlace.ALL.key,
        listGuid = null,
        defaultTargetListGuid = null,
        title = context.getString(SmartPlace.ALL.title),
        accentColor = Color(SmartPlace.ALL.accentArgb),
        counts = null,
        lists = emptyList(),
        items = emptyList(),
        subItemGuids = emptySet(),
      )
    }

    val lists = runCatching { engine.reminderLists() }.getOrDefault(emptyList())
    val counts = runCatching { engine.reminderCounts() }.getOrNull()

    val requestedKind = prefs?.get(WidgetPrefs.VIEW_KIND) ?: SmartPlace.ALL.key
    val requestedGuid = prefs?.get(WidgetPrefs.LIST_GUID)
    val chosenList = if (requestedKind == "list" && requestedGuid != null) {
      lists.firstOrNull { it.guid == requestedGuid }
    } else {
      null
    }

    val effectiveKind: String
    val title: String
    val accent: Color
    val rView: RView
    if (chosenList != null) {
      effectiveKind = "list"
      title = chosenList.title
      accent = parseHexColour(chosenList.colour)
      rView = RView.List(chosenList.guid, completed = false)
    } else {
      val smart = SmartPlace.fromKey(requestedKind) ?: SmartPlace.ALL
      effectiveKind = smart.key
      title = context.getString(smart.title)
      accent = Color(smart.accentArgb)
      rView = when (smart) {
        SmartPlace.ALL -> RView.All
        SmartPlace.TODAY -> RView.Today
        SmartPlace.SCHEDULED -> RView.Scheduled
        SmartPlace.FLAGGED -> RView.Flagged
      }
    }

    val raw = runCatching { engine.reminders(rView) }.getOrDefault(emptyList())
      .filter { it.completedAt == null }
    // Group sub-tasks immediately under their parent, matching Reminders.kt.
    val listed = raw.mapTo(HashSet(raw.size)) { it.guid }
    val children = raw.filter { it.parentGuid != null && it.parentGuid in listed }.groupBy { it.parentGuid }
    val ordered = raw.filter { it.parentGuid == null || it.parentGuid !in listed }
      .flatMap { listOf(it) + children[it.guid].orEmpty() }
    val subGuids = ordered.filter { it.parentGuid != null && it.parentGuid in listed }.mapTo(HashSet()) { it.guid }

    // The largest size draws eight; the rest are counted in the header.
    val shown = ordered.take(WidgetUpdates.MOST_ROWS)
    return RemindersSnapshot(
      signedIn = true,
      viewKind = effectiveKind,
      listGuid = chosenList?.guid,
      defaultTargetListGuid = chosenList?.guid ?: lists.firstOrNull()?.guid,
      title = title,
      accentColor = accent,
      counts = counts,
      lists = lists,
      items = shown,
      subItemGuids = subGuids,
      more = ordered.size - shown.size,
    )
  }

  fun toggleReminder(context: Context, guid: String, currentlyDone: Boolean): Boolean {
    val engine = Engine.account(context)
    if (!engine.hasSession()) return false
    val ok = runCatching { engine.reminderTick(guid, !currentlyDone) }.isSuccess
    if (!ok) return false
    runCatching { ReminderAlerts.schedule(context) }
    requestRemindersSync(context)
    return true
  }

  fun requestRemindersSync(context: Context) {
    currentAccount(context)?.let { account ->
      ContentResolver.requestSync(
        account,
        REMINDERS_AUTHORITY,
        Bundle().apply {
          putBoolean(ContentResolver.SYNC_EXTRAS_MANUAL, true)
          putBoolean(ContentResolver.SYNC_EXTRAS_EXPEDITED, true)
        },
      )
    }
  }
}

/**
 * When the widget is drawn again. Never on a clock of its own: after every change to the library
 * (a sync pass, a change made in the app, a tick, Quick Add, sign-in or out), when the clock or
 * the time zone changes (ReminderAlerts' receiver), and once just after midnight, when "Today" and
 * "Tomorrow" move: an inexact alarm that doesn't wake the phone, so it is drawn when the phone
 * next wakes. No alarm is kept while no widget is on the home screen.
 */
object WidgetUpdates {

  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

  /** The most reminders one widget draws (the 4×4 size). */
  const val MOST_ROWS = 8

  internal const val MIDNIGHT = "io.github.yashwanthkamireddi.skykeep.WIDGET_MIDNIGHT"

  private val _remindersTick = MutableStateFlow(0L)
  val remindersTick = _remindersTick.asStateFlow()

  fun bumpRemindersTick() {
    _remindersTick.value = System.nanoTime()
  }

  private suspend fun <T : GlanceAppWidget> refreshAll(context: Context, widgetClass: Class<T>, factory: () -> T) {
    val app = context.applicationContext
    val manager = GlanceAppWidgetManager(app)
    val rev = System.nanoTime()
    val ids = manager.getGlanceIds(widgetClass)
    armMidnight(app, ids.isNotEmpty())
    val widget = factory()
    for (id in ids) {
      updateAppWidgetState(app, id) { it[WidgetPrefs.REVISION] = rev }
      widget.update(app, id)
    }
  }

  private fun midnightIntent(context: Context) = PendingIntent.getBroadcast(
    context, 0, Intent(context, RemindersWidgetReceiver::class.java).setAction(MIDNIGHT),
    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
  )

  /** The start of the day after [now], where [now] is (a day of 23 or 25 hours included). */
  internal fun nextMidnight(now: ZonedDateTime): Long =
    now.toLocalDate().plusDays(1).atStartOfDay(now.zone).toInstant().toEpochMilli()

  /**
   * The midnight redraw set (RTC, not RTC_WAKEUP: a sleeping phone isn't woken for it; within a
   * 15-minute window, so no exact-alarm permission), or cancelled once no widget is left.
   */
  internal fun armMidnight(context: Context, widgets: Boolean) {
    val alarms = context.getSystemService(AlarmManager::class.java) ?: return
    val pending = midnightIntent(context)
    if (!widgets) return alarms.cancel(pending)
    runCatching { alarms.setWindow(AlarmManager.RTC, nextMidnight(ZonedDateTime.now()), 15 * 60_000L, pending) }
  }

  suspend fun reminders(context: Context) {
    bumpRemindersTick()
    runCatching { refreshAll(context, RemindersWidget::class.java, ::RemindersWidget) }
  }

  fun scheduleReminders(context: Context, then: () -> Unit = {}) {
    val app = context.applicationContext
    scope.launch {
      try { reminders(app) } finally { then() }
    }
  }

  /** The preview's design: raised when the widget's look changes, so the picker shows the new one. */
  private const val PREVIEW_DESIGN = 2

  /**
   * The widget picker's preview (Android 15+), drawn by the widget itself: published when the
   * system holds none, or one of an older design. Checked on each opening; Android rate-limits it.
   */
  suspend fun publishPreviewsIfNeeded(context: Context) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM) return
    val app = context.applicationContext
    val appWidgetManager = app.getSystemService(AppWidgetManager::class.java) ?: return
    val receiver = RemindersWidgetReceiver::class
    val info = appWidgetManager.installedProviders.firstOrNull {
      it.provider.packageName == app.packageName && it.provider.className == receiver.java.name
    }
    val kept = app.getSharedPreferences("widgets", Context.MODE_PRIVATE)
    if (info != null && info.generatedPreviewCategories != 0 && kept.getInt("preview", 0) >= PREVIEW_DESIGN) return
    val result = runCatching { GlanceAppWidgetManager(app).setWidgetPreviews(receiver) }.getOrNull()
    if (result == GlanceAppWidgetManager.SET_WIDGET_PREVIEWS_RESULT_SUCCESS) kept.edit().putInt("preview", PREVIEW_DESIGN).apply()
  }
}
