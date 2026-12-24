package io.github.yashwanthkamireddi.skykeep.widgets

import android.appwidget.AppWidgetManager
import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.datastore.preferences.core.Preferences
import androidx.glance.ColorFilter
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.Image
import androidx.glance.ImageProvider
import androidx.glance.LocalContext
import androidx.glance.LocalSize
import androidx.glance.action.Action
import androidx.glance.action.ActionParameters
import androidx.glance.action.actionParametersOf
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.SizeMode
import androidx.glance.appwidget.action.ActionCallback
import androidx.glance.appwidget.action.actionRunCallback
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.appwidget.appWidgetBackground
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.provideContent
import androidx.glance.appwidget.state.updateAppWidgetState
import androidx.glance.background
import androidx.glance.currentState
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.size
import androidx.glance.layout.width
import androidx.glance.state.GlanceStateDefinition
import androidx.glance.state.PreferencesGlanceStateDefinition
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import kotlinx.coroutines.delay
import uniffi.quince_mobile.RItem

private val KEY_REMINDER_GUID = ActionParameters.Key<String>("reminder_guid")

/** The widget's three layouts, from the size the launcher gives it (spec F.1). */
internal enum class WidgetLayout(val most: Int, val rowHeight: Dp, val ticks: Boolean, val dueTimes: Boolean) {
  /** 2×2: the list's name and count, its next two reminders. */
  Small(most = 2, rowHeight = 20.dp, ticks = false, dueTimes = false),

  /** 4×2: up to four, each ticked in place. */
  Medium(most = 4, rowHeight = 30.dp, ticks = true, dueTimes = false),

  /** 4×4: up to eight, ticked in place, with their due times. */
  Large(most = 8, rowHeight = 40.dp, ticks = true, dueTimes = true);

  companion object {
    fun of(size: DpSize): WidgetLayout = when {
      size.width < 220.dp -> Small
      size.height >= 260.dp -> Large
      else -> Medium
    }
  }
}

private val PAD_H = 16.dp
private val PAD_V = 14.dp
private val HEADER = 34.dp
private val SMALL_HEADER = 48.dp

/**
 * Reminders on the home screen, as the iPhone's Reminders widget: one list (chosen when it is
 * added, or All), its name and open count in the list's colour, and its next reminders. Ticked in
 * place: the circle fills, and a moment later the reminder leaves. "+" opens Quick Add; a
 * reminder opens it in the app; the name opens the list.
 */
class RemindersWidget : GlanceAppWidget() {
  override val stateDefinition: GlanceStateDefinition<*> = PreferencesGlanceStateDefinition

  override val sizeMode = SizeMode.Exact
  override val previewSizeMode = SizeMode.Responsive(setOf(DpSize(300.dp, 180.dp)))

  override suspend fun provideGlance(context: Context, id: GlanceId) {
    provideContent {
      val prefs = currentState<Preferences>()
      val tick by WidgetUpdates.remindersTick.collectAsState()
      val viewKind = prefs[WidgetPrefs.VIEW_KIND]
      val listGuid = prefs[WidgetPrefs.LIST_GUID]
      val revision = prefs[WidgetPrefs.REVISION] ?: 0L
      val snapshot = remember(viewKind, listGuid, revision, tick) {
        WidgetData.loadReminders(context, prefs)
      }
      SkykeepWidgetTheme {
        RemindersWidgetContent(snapshot, ticked = prefs[WidgetPrefs.TICKED].orEmpty())
      }
    }
  }

  override suspend fun providePreview(context: Context, widgetCategory: Int) {
    val today5pm = java.time.LocalDate.now().atTime(17, 30).atZone(java.time.ZoneId.systemDefault()).toEpochSecond()
    val sample = RemindersSnapshot(
      signedIn = true,
      viewKind = SmartPlace.ALL.key,
      listGuid = null,
      defaultTargetListGuid = null,
      title = context.getString(R.string.widget_list_all),
      accentColor = Color(Palette.Smart.ALL),
      counts = null,
      lists = emptyList(),
      items = listOf(
        RItem("preview-1", "list", context.getString(R.string.widget_preview_groceries), null, today5pm, false, false, 0L, null, null, false),
        RItem("preview-2", "list", context.getString(R.string.widget_preview_project), context.getString(R.string.widget_preview_project_note), null, false, true, 5L, null, null, false),
        RItem("preview-3", "list", context.getString(R.string.widget_preview_dentist), null, null, false, false, 0L, null, null, false),
      ),
      subItemGuids = emptySet(),
    )
    provideContent {
      SkykeepWidgetTheme {
        RemindersWidgetContent(sample, ticked = emptySet(), isPreview = true)
      }
    }
  }
}

@Composable
private fun RemindersWidgetContent(
  snapshot: RemindersSnapshot,
  ticked: Set<String>,
  isPreview: Boolean = false,
) {
  val context = LocalContext.current
  val size = LocalSize.current
  val layout = WidgetLayout.of(size)
  val accent = ColorProvider(snapshot.accentColor)
  val openList = actionStartActivity(
    WidgetIntents.openReminders(context, viewKind = snapshot.viewKind, listGuid = snapshot.listGuid, listTitle = snapshot.title),
  )
  val quickAdd = actionStartActivity(
    WidgetIntents.openQuickAdd(context, listGuid = snapshot.defaultTargetListGuid, defaultToday = snapshot.viewKind == SmartPlace.TODAY.key),
  )
  val openApp = actionStartActivity(WidgetIntents.openApp(context))
  val header = if (layout == WidgetLayout.Small) SMALL_HEADER else HEADER
  // As many rows as the size allows and the launcher's cells fit, never a row cut in half.
  val fits = ((size.height - PAD_V * 2 - header - 4.dp) / layout.rowHeight).toInt().coerceAtLeast(1)
  val rows = snapshot.items.take(minOf(layout.most, fits))
  val count = snapshot.items.size + snapshot.more

  Column(
    modifier = GlanceModifier
      .fillMaxSize()
      .appWidgetBackground()
      .background(GlanceTheme.colors.widgetBackground)
      .cornerRadius(R.dimen.widget_bg_radius)
      .let { m ->
        when {
          isPreview -> m
          !snapshot.signedIn -> m.clickable(openApp)
          layout == WidgetLayout.Small -> m.clickable(openList)
          else -> m
        }
      }
      .padding(horizontal = PAD_H, vertical = PAD_V),
  ) {
    if (!snapshot.signedIn) {
      SignedOut()
      return@Column
    }
    if (layout == WidgetLayout.Small) {
      SmallHeader(snapshot, accent, count)
    } else {
      Header(snapshot, accent, count, if (isPreview) null else openList, if (isPreview) null else quickAdd)
    }
    Spacer(GlanceModifier.height(4.dp))
    if (rows.isEmpty()) {
      Box(GlanceModifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Text(
          text = context.getString(if (snapshot.viewKind == SmartPlace.TODAY.key) R.string.widget_nothing_due_today else R.string.widget_no_reminders),
          maxLines = 1,
          style = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = 14.sp),
        )
      }
      return@Column
    }
    for (item in rows) {
      if (layout == WidgetLayout.Small) {
        SmallRow(item)
      } else {
        ReminderRow(
          item = item,
          layout = layout,
          accent = accent,
          done = item.guid in ticked,
          indented = item.guid in snapshot.subItemGuids,
          tick = if (isPreview) null else actionRunCallback<ToggleReminderAction>(actionParametersOf(KEY_REMINDER_GUID to item.guid)),
          open = if (isPreview) null else actionStartActivity(
            WidgetIntents.openReminders(
              context, viewKind = snapshot.viewKind, listGuid = snapshot.listGuid, listTitle = snapshot.title, reminderGuid = item.guid,
            ),
          ),
        )
      }
    }
  }
}

/** The list's name, then its count, then "+", in one line. */
@Composable
private fun Header(snapshot: RemindersSnapshot, accent: ColorProvider, count: Int, open: Action?, add: Action?) {
  val context = LocalContext.current
  Row(GlanceModifier.fillMaxWidth().height(HEADER), verticalAlignment = Alignment.CenterVertically) {
    Row(
      GlanceModifier.defaultWeight().height(HEADER).let { if (open != null) it.clickable(open) else it },
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Text(
        text = snapshot.title,
        maxLines = 1,
        modifier = GlanceModifier.defaultWeight(),
        style = TextStyle(color = accent, fontSize = 16.sp, fontWeight = FontWeight.Bold),
      )
      if (count > 0) {
        Spacer(GlanceModifier.width(8.dp))
        Text(
          text = count.toString(),
          maxLines = 1,
          style = TextStyle(color = accent, fontSize = 20.sp, fontWeight = FontWeight.Bold),
        )
      }
    }
    Spacer(GlanceModifier.width(4.dp))
    Box(
      GlanceModifier.size(HEADER).cornerRadius(HEADER / 2).let { if (add != null) it.clickable(add) else it },
      contentAlignment = Alignment.Center,
    ) {
      Image(
        provider = ImageProvider(R.drawable.ic_add),
        contentDescription = context.getString(R.string.widget_new_reminder),
        colorFilter = ColorFilter.tint(accent),
        modifier = GlanceModifier.size(22.dp),
      )
    }
  }
}

/** 2×2: the list's mark and count on top, its name under them. */
@Composable
private fun SmallHeader(snapshot: RemindersSnapshot, accent: ColorProvider, count: Int) {
  val icon = when (snapshot.viewKind) {
    SmartPlace.ALL.key -> R.drawable.ic_inbox
    SmartPlace.TODAY.key -> R.drawable.ic_today
    SmartPlace.SCHEDULED.key -> R.drawable.ic_calendar
    SmartPlace.FLAGGED.key -> R.drawable.ic_flag
    else -> R.drawable.ic_list
  }
  Column(GlanceModifier.fillMaxWidth().height(SMALL_HEADER)) {
    Row(GlanceModifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
      Image(
        provider = ImageProvider(icon),
        contentDescription = null,
        colorFilter = ColorFilter.tint(accent),
        modifier = GlanceModifier.size(20.dp),
      )
      Spacer(GlanceModifier.defaultWeight())
      Text(
        text = count.toString(),
        maxLines = 1,
        style = TextStyle(color = accent, fontSize = 22.sp, fontWeight = FontWeight.Bold),
      )
    }
    Text(
      text = snapshot.title,
      maxLines = 1,
      style = TextStyle(color = accent, fontSize = 14.sp, fontWeight = FontWeight.Bold),
    )
  }
}

@Composable
private fun SmallRow(item: RItem) {
  val context = LocalContext.current
  Row(GlanceModifier.fillMaxWidth().height(WidgetLayout.Small.rowHeight), verticalAlignment = Alignment.CenterVertically) {
    Image(
      provider = ImageProvider(R.drawable.widget_checkbox_ring),
      contentDescription = null,
      colorFilter = ColorFilter.tint(GlanceTheme.colors.outline),
      modifier = GlanceModifier.size(11.dp),
    )
    Spacer(GlanceModifier.width(6.dp))
    Text(
      text = item.title.ifBlank { context.getString(R.string.widget_untitled_reminder) },
      maxLines = 1,
      style = TextStyle(color = GlanceTheme.colors.onSurface, fontSize = 13.sp),
    )
  }
}

@Composable
private fun ReminderRow(
  item: RItem,
  layout: WidgetLayout,
  accent: ColorProvider,
  done: Boolean,
  indented: Boolean,
  tick: Action?,
  open: Action?,
) {
  val context = LocalContext.current
  val due = if (layout.dueTimes) WidgetFormat.reminderDue(DayWords.of(context), item.dueAt, item.allDay, item.completedAt) else null
  val title = WidgetFormat.priorityMarks(item.priority) + item.title.ifBlank { context.getString(R.string.widget_untitled_reminder) }
  Row(
    GlanceModifier.fillMaxWidth().height(layout.rowHeight).padding(start = if (indented) 20.dp else 0.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    // The circle, a target the height of the row; filled once ticked, until the reminder leaves.
    Box(
      GlanceModifier.size(layout.rowHeight).cornerRadius(layout.rowHeight / 2).let { if (tick != null && !done) it.clickable(tick) else it },
      contentAlignment = Alignment.CenterStart,
    ) {
      if (done) {
        Box(GlanceModifier.size(20.dp).cornerRadius(10.dp).background(accent), contentAlignment = Alignment.Center) {
          Image(
            provider = ImageProvider(R.drawable.ic_check),
            contentDescription = context.getString(R.string.reminders_completed),
            colorFilter = ColorFilter.tint(ColorProvider(Color.White)),
            modifier = GlanceModifier.size(13.dp),
          )
        }
      } else {
        Image(
          provider = ImageProvider(R.drawable.widget_checkbox_ring),
          contentDescription = context.getString(R.string.widget_complete_reminder, item.title),
          colorFilter = ColorFilter.tint(GlanceTheme.colors.outline),
          modifier = GlanceModifier.size(20.dp),
        )
      }
    }
    Column(
      GlanceModifier.defaultWeight().let { if (open != null) it.clickable(open) else it },
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Text(
        text = title,
        maxLines = 1,
        style = TextStyle(color = if (done) GlanceTheme.colors.onSurfaceVariant else GlanceTheme.colors.onSurface, fontSize = 14.sp),
      )
      if (due != null) {
        Text(
          text = if (item.repeats) context.getString(R.string.widget_due_repeats, due.text) else due.text,
          maxLines = 1,
          style = TextStyle(color = if (due.overdue) GlanceTheme.colors.error else GlanceTheme.colors.onSurfaceVariant, fontSize = 12.sp),
        )
      }
    }
    if (item.flagged) {
      Spacer(GlanceModifier.width(6.dp))
      Image(
        provider = ImageProvider(R.drawable.ic_flag),
        contentDescription = context.getString(R.string.widget_list_flagged),
        colorFilter = ColorFilter.tint(ColorProvider(Color(Palette.Smart.FLAGGED))),
        modifier = GlanceModifier.size(14.dp),
      )
    }
  }
}

@Composable
private fun SignedOut() {
  val context = LocalContext.current
  Column(
    GlanceModifier.fillMaxSize(),
    verticalAlignment = Alignment.CenterVertically,
    horizontalAlignment = Alignment.CenterHorizontally,
  ) {
    Image(
      provider = ImageProvider(R.drawable.ic_reminders),
      contentDescription = null,
      colorFilter = ColorFilter.tint(GlanceTheme.colors.primary),
      modifier = GlanceModifier.size(24.dp),
    )
    Spacer(GlanceModifier.height(8.dp))
    Text(
      text = context.getString(R.string.widget_sign_in_title),
      maxLines = 2,
      style = TextStyle(color = GlanceTheme.colors.onSurface, fontSize = 14.sp, fontWeight = FontWeight.Medium),
    )
  }
}

/**
 * A tick on the widget: the circle fills at once, the tick is written to the library through the
 * engine (and sent with a Reminders sync), and a moment later every widget is drawn again without
 * it. A tick the library refuses leaves the reminder as it was.
 */
class ToggleReminderAction : ActionCallback {
  override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
    val guid = parameters[KEY_REMINDER_GUID] ?: return
    updateAppWidgetState(context, glanceId) { it[WidgetPrefs.TICKED] = it[WidgetPrefs.TICKED].orEmpty() + guid }
    RemindersWidget().update(context, glanceId)
    val ok = WidgetData.toggleReminder(context, guid, currentlyDone = false)
    if (ok) delay(TICK_LINGER_MS)
    updateAppWidgetState(context, glanceId) { it[WidgetPrefs.TICKED] = it[WidgetPrefs.TICKED].orEmpty() - guid }
    WidgetUpdates.reminders(context)
  }

  private companion object {
    /** How long a ticked reminder stays, filled, before it leaves: about an iPhone's. */
    const val TICK_LINGER_MS = 1_200L
  }
}

class RemindersWidgetReceiver : GlanceAppWidgetReceiver() {
  override val glanceAppWidget: GlanceAppWidget = RemindersWidget()

  override fun onReceive(context: Context, intent: android.content.Intent) {
    // Just after midnight (WidgetUpdates.armMidnight): "Today" has moved, so each is drawn again.
    if (intent.action == WidgetUpdates.MIDNIGHT) {
      val pending = goAsync()
      WidgetUpdates.scheduleReminders(context) { pending.finish() }
      return
    }
    super.onReceive(context, intent)
  }

  override fun onUpdate(context: Context, appWidgetManager: AppWidgetManager, appWidgetIds: IntArray) {
    WidgetUpdates.bumpRemindersTick()
    WidgetUpdates.armMidnight(context, true)
    super.onUpdate(context, appWidgetManager, appWidgetIds)
  }

  override fun onDisabled(context: Context) {
    WidgetUpdates.armMidnight(context, false)
    super.onDisabled(context)
  }
}
