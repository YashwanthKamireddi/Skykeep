package io.github.yashwanthkamireddi.skykeep.sync

import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import io.github.yashwanthkamireddi.skykeep.widgets.WidgetIntents
import io.github.yashwanthkamireddi.skykeep.R

/**
 * A reminder's alert at its time, as an iPhone rings one: set from the library after every sync
 * and every change made here, for the next reminder due; when it fires, every reminder due by
 * then is said once, each with Completed, Remind Me in 1 Hour and Remind Me Tomorrow (the iPhone's
 * own), and the next alert set. Reset after a restart (Android
 * forgets alarms). An all-day reminder is said at 9 AM, as Apple's are.
 */
object ReminderAlerts {
  private const val CHANNEL = "reminders"
  private const val PREFS = "reminder-alerts"
  private const val ACTION_FIRE = "io.github.yashwanthkamireddi.skykeep.REMINDER_DUE"
  private const val ACTION_DONE = "io.github.yashwanthkamireddi.skykeep.REMINDER_DONE"
  private const val ACTION_HOUR = "io.github.yashwanthkamireddi.skykeep.REMINDER_SNOOZE_HOUR"
  private const val ACTION_TOMORROW = "io.github.yashwanthkamireddi.skykeep.REMINDER_SNOOZE_TOMORROW"
  private const val ALL_DAY_AT_SECONDS = 9 * 3600L

  /** When a reminder is said: its time, or 9 AM on its day for an all-day one. */
  private fun ringsAt(r: uniffi.quince_mobile.RItem): Long? = r.dueAt?.let { if (r.allDay) it + ALL_DAY_AT_SECONDS else it }

  /** Each reminder said once per due time: `guid@due` kept, so a sync never says it again. */
  private fun said(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

  private fun fireIntent(context: Context) = PendingIntent.getBroadcast(
    context, 0, Intent(context, ReminderAlertReceiver::class.java).setAction(ACTION_FIRE),
    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
  )

  /**
   * Signed out: the next alert cancelled and every reminder notification taken down, so one
   * account's reminders are never shown after it leaves the phone. Other notifications stay.
   */
  fun stop(context: Context) {
    context.getSystemService(AlarmManager::class.java).cancel(fireIntent(context))
    val manager = context.getSystemService(NotificationManager::class.java)
    for (n in manager.activeNotifications) if (n.notification.channelId == CHANNEL) manager.cancel(n.tag, n.id)
    said(context).edit().clear().commit()
  }

  /** The next alert set (or none), after saying whatever is due now. Signed out, none. */
  fun schedule(context: Context) {
    val engine = io.github.yashwanthkamireddi.skykeep.Engine.account(context)
    if (!engine.hasSession()) return stop(context)
    val now = System.currentTimeMillis() / 1000
    val soon = runCatching { engine.remindersDueBetween(now - 86_400, now + 14 * 86_400) }.getOrNull() ?: return
    val open = soon.filter { it.completedAt == null }
    sayDue(context, open.filter { (ringsAt(it) ?: Long.MAX_VALUE) <= now })
    val next = open.mapNotNull(::ringsAt).filter { it > now }.minOrNull()
    val alarms = context.getSystemService(AlarmManager::class.java)
    val fire = fireIntent(context)
    alarms.cancel(fire)
    if (next == null) return
    val at = next * 1000
    // On the minute, as an iPhone rings it: USE_EXACT_ALARM (Android 13+, granted to apps whose
    // alarms are reminders) or SCHEDULE_EXACT_ALARM before it. Without it (taken away in
    // Settings on Android 12), within the few minutes Android allows; taken away between the
    // check and the call, Android refuses the exact one, and the inexact one is set instead.
    val exact = exactAllowed(Build.VERSION.SDK_INT) { alarms.canScheduleExactAlarms() } &&
      runCatching { alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, fire) }.isSuccess
    if (!exact) alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, fire)
  }

  /**
   * Whether an alert may be set to the minute: always before Android 12, else when Android says
   * so (`canExact`, AlarmManager.canScheduleExactAlarms), which the permissions above make true.
   */
  internal fun exactAllowed(sdk: Int, canExact: () -> Boolean): Boolean = sdk < Build.VERSION_CODES.S || canExact()

  /** Remind Me later, as an iPhone's alert offers it. */
  internal enum class Snooze {
    /** Remind Me in 1 Hour. */
    Hour,

    /** Remind Me Tomorrow: this time tomorrow. */
    Tomorrow,
  }

  /** When a reminder snoozed at [now] is due again, to the minute (Unix seconds). */
  internal fun snoozedTo(snooze: Snooze, now: java.time.ZonedDateTime): Long {
    val minute = now.truncatedTo(java.time.temporal.ChronoUnit.MINUTES)
    return when (snooze) {
      Snooze.Hour -> minute.plusHours(1)
      Snooze.Tomorrow -> minute.plusDays(1)
    }.toEpochSecond()
  }

  /**
   * Snoozed: the reminder's own date moved to the new time (no longer all day), through the same
   * edit its details sheet sends, so it syncs and every device has it due then, as the iPhone
   * moves it. [edit] is the engine's reminderEdit (a test's in a test).
   */
  internal fun snooze(guid: String, snooze: Snooze, now: java.time.ZonedDateTime, edit: (String, uniffi.quince_mobile.REdit) -> Unit) {
    edit(guid, io.github.yashwanthkamireddi.skykeep.ui.reminders.ReminderActions.change(dueAt = snoozedTo(snooze, now), allDay = false))
  }

  /** What the receiver does with what it is sent. */
  internal enum class Handling {
    /** Completed pressed on an alert. */
    Done,

    /** Remind Me in 1 Hour pressed on an alert. */
    SnoozeHour,

    /** Remind Me Tomorrow pressed on an alert. */
    SnoozeTomorrow,

    /**
     * The alert's time came, or every alert is set again: after a restart or an update of
     * Skykeep (Android forgets alarms on a restart), when the clock or the time zone changed
     * (a reminder at 9:00 rings at 9:00 where the phone is now), or when exact alarms were
     * allowed. Whatever became due meanwhile is said, and the next alert set.
     */
    Alert,

    /** Anything else: nothing. */
    Ignore,
  }

  /** The receiver's actions, as AndroidManifest.xml lists them for it (and the two of its own). */
  internal fun handling(action: String?): Handling = when (action) {
    ACTION_DONE -> Handling.Done
    ACTION_HOUR -> Handling.SnoozeHour
    ACTION_TOMORROW -> Handling.SnoozeTomorrow
    ACTION_FIRE,
    Intent.ACTION_BOOT_COMPLETED,
    Intent.ACTION_MY_PACKAGE_REPLACED,
    Intent.ACTION_TIME_CHANGED,
    Intent.ACTION_TIMEZONE_CHANGED,
    AlarmManager.ACTION_SCHEDULE_EXACT_ALARM_PERMISSION_STATE_CHANGED,
    -> Handling.Alert
    else -> Handling.Ignore
  }

  /**
   * An alert's tap: Reminders, the reminder's own list, its details open, through the same way in
   * as a widget's tap (ui/shell/DeepLink.kt).
   */
  internal fun openIntent(context: Context, guid: String, listGuid: String): Intent =
    WidgetIntents.openReminders(context, viewKind = "list", listGuid = listGuid, reminderGuid = guid)

  private fun sayDue(context: Context, due: List<uniffi.quince_mobile.RItem>) {
    if (due.isEmpty()) return
    val manager = NotificationManagerCompat.from(context)
    if (!manager.areNotificationsEnabled()) return
    channel(context)
    val prefs = said(context)
    val edit = prefs.edit()
    for (r in due) {
      val key = "${r.guid}@${r.dueAt}"
      if (prefs.getBoolean(key, false)) continue
      val id = r.guid.hashCode()
      val open = PendingIntent.getActivity(
        context, id, openIntent(context, r.guid, r.listGuid),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
      )
      val done = PendingIntent.getBroadcast(
        context, id, Intent(context, ReminderAlertReceiver::class.java).setAction(ACTION_DONE).putExtra("guid", r.guid),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
      )
      fun later(action: String) = PendingIntent.getBroadcast(
        context, id, Intent(context, ReminderAlertReceiver::class.java).setAction(action).putExtra("guid", r.guid),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
      )
      val note = NotificationCompat.Builder(context, CHANNEL)
        .setSmallIcon(R.drawable.ic_reminders)
        .setContentTitle(r.title.ifBlank { context.getString(R.string.alert_untitled) })
        .apply { r.notes?.takeIf { it.isNotBlank() }?.let { setContentText(it) } }
        .setCategory(NotificationCompat.CATEGORY_REMINDER)
        .setPriority(NotificationCompat.PRIORITY_HIGH)
        .setContentIntent(open)
        .setAutoCancel(true)
        .addAction(0, context.getString(R.string.alert_completed), done)
        .addAction(0, context.getString(R.string.alert_in_an_hour), later(ACTION_HOUR))
        .addAction(0, context.getString(R.string.alert_tomorrow), later(ACTION_TOMORROW))
        .build()
      runCatching { manager.notify(id, note) }
      edit.putBoolean(key, true)
    }
    edit.apply()
  }

  private fun channel(context: Context) {
    val manager = context.getSystemService(NotificationManager::class.java)
    // Made every time: an existing channel keeps the person's settings and takes only its name
    // and description, so they follow a change of Skykeep's language.
    manager.createNotificationChannel(
      NotificationChannel(CHANNEL, context.getString(R.string.app_reminders), NotificationManager.IMPORTANCE_HIGH).apply {
        description = context.getString(R.string.alert_channel_description)
      },
    )
  }

  internal fun onFire(context: Context) {
    schedule(context)
    io.github.yashwanthkamireddi.skykeep.widgets.WidgetUpdates.scheduleReminders(context)
  }

  /** Completed from the alert: ticked in the library at once, sent with a Reminders sync. */
  internal fun onDone(context: Context, guid: String) {
    val engine = io.github.yashwanthkamireddi.skykeep.Engine.account(context)
    answered(context, guid, "Completed") { engine.reminderTick(guid, true) }
  }

  /** Remind Me later from the alert: the reminder due again then, in the library at once, sent with a Reminders sync. */
  internal fun onSnooze(context: Context, guid: String, snooze: Snooze) {
    val engine = io.github.yashwanthkamireddi.skykeep.Engine.account(context)
    answered(context, guid, "Remind Me later") {
      snooze(guid, snooze, java.time.ZonedDateTime.now()) { g, e -> engine.reminderEdit(g, e) }
    }
  }

  /** An alert's button answered: [write] recorded, the alert taken down, the change sent and the next alert set. */
  private fun answered(context: Context, guid: String, what: String, write: () -> Unit) {
    // A change that can't be recorded leaves the alert up, so it can be pressed again or opened,
    // and says why in the log; it is never dropped quietly.
    runCatching(write).exceptionOrNull()?.let {
      android.util.Log.w("Skykeep", "$what from an alert wasn't recorded: ${(it as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: it}")
      return
    }
    NotificationManagerCompat.from(context).cancel(guid.hashCode())
    val account = io.github.yashwanthkamireddi.skykeep.ui.phoneAccount(context)
    if (account == null) android.util.Log.w("Skykeep", "$what from an alert: no account to sync")
    account?.let {
      ContentResolver.requestSync(it, REMINDERS_AUTHORITY, Bundle().apply {
        putBoolean(ContentResolver.SYNC_EXTRAS_MANUAL, true)
        putBoolean(ContentResolver.SYNC_EXTRAS_EXPEDITED, true)
      })
    }
    schedule(context)
    runCatching {
      kotlinx.coroutines.runBlocking {
        io.github.yashwanthkamireddi.skykeep.widgets.WidgetUpdates.reminders(context)
      }
    }
  }

  internal const val FIRE = ACTION_FIRE
  internal const val DONE = ACTION_DONE
}

/**
 * The alert's time, Completed or Remind Me later pressed on one, or every alert set again (ReminderAlerts.Handling:
 * a restart, an update, the clock or time zone changed, exact alarms allowed).
 */
class ReminderAlertReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    val handling = ReminderAlerts.handling(intent.action)
    if (handling == ReminderAlerts.Handling.Ignore) return
    val pending = goAsync()
    Thread {
      try {
        when (handling) {
          ReminderAlerts.Handling.Done -> intent.getStringExtra("guid")?.let { ReminderAlerts.onDone(context, it) }
          ReminderAlerts.Handling.SnoozeHour -> intent.getStringExtra("guid")?.let { ReminderAlerts.onSnooze(context, it, ReminderAlerts.Snooze.Hour) }
          ReminderAlerts.Handling.SnoozeTomorrow -> intent.getStringExtra("guid")?.let { ReminderAlerts.onSnooze(context, it, ReminderAlerts.Snooze.Tomorrow) }
          ReminderAlerts.Handling.Alert -> ReminderAlerts.onFire(context)
          ReminderAlerts.Handling.Ignore -> Unit
        }
      } finally {
        pending.finish()
      }
    }.start()
  }
}
