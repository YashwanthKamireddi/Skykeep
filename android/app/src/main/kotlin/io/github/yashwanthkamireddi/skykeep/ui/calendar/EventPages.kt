package io.github.yashwanthkamireddi.skykeep.ui.calendar

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.activity.compose.BackHandler
import io.github.yashwanthkamireddi.skykeep.Clock
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.kit.BarText
import io.github.yashwanthkamireddi.skykeep.ui.kit.Chip
import io.github.yashwanthkamireddi.skykeep.ui.kit.DayDialog
import io.github.yashwanthkamireddi.skykeep.ui.kit.GroupLabel
import io.github.yashwanthkamireddi.skykeep.ui.kit.InsetGroup
import io.github.yashwanthkamireddi.skykeep.ui.kit.ListRow
import io.github.yashwanthkamireddi.skykeep.ui.kit.Loading
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalBottomBar
import io.github.yashwanthkamireddi.skykeep.ui.kit.PushedTopBar
import io.github.yashwanthkamireddi.skykeep.ui.kit.TimeDialog
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import java.time.Instant
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.ZoneOffset
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.AccountInterface

/** An event's first and last moments as the phone shows them: an all-day one's days (the last included). */
internal fun shownSpan(allDay: Boolean, start: Long, end: Long, zone: ZoneId): Pair<LocalDateTime, LocalDateTime> =
  if (allDay) {
    val first = Instant.ofEpochMilli(start).atZone(ZoneOffset.UTC).toLocalDate()
    val last = maxOf(Instant.ofEpochMilli(end).atZone(ZoneOffset.UTC).toLocalDate().minusDays(1), first)
    first.atStartOfDay() to last.atStartOfDay()
  } else Instant.ofEpochMilli(start).atZone(zone).toLocalDateTime() to Instant.ofEpochMilli(end).atZone(zone).toLocalDateTime()

/** How Apple's repeat and alerts read for [d], asked of Apple (the phone keeps neither); null offline. */
@Composable
private fun rememberExtras(engine: AccountInterface, d: EventDetail?): uniffi.quince_mobile.EventExtras? {
  val got by produceState<uniffi.quince_mobile.EventExtras?>(null, d?.base?.guid, d?.base?.etag) {
    val base = d?.base ?: return@produceState
    value = withContext(Dispatchers.IO) { runCatching { engine.eventExtras(base) }.getOrNull() }
  }
  return got
}

/** The alerts' words, the second after the first, or None. */
@Composable
private fun alertsText(alerts: List<Int>, allDay: Boolean): String =
  alerts.mapNotNull { alertLabel(it, allDay) }.map { stringResource(it) }.ifEmpty { listOf(stringResource(R.string.calendar_alert_none)) }.joinToString(", ")

/**
 * Asks before a delete, as iPhone's Calendar does: one event, Delete Event; one of a repeating
 * event's, This Event Only or All Future Events.
 */
@Composable
private fun DeleteDialog(repeating: Boolean, onDismiss: () -> Unit, onDelete: (Scope) -> Unit) {
  val red = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error)
  AlertDialog(
    onDismissRequest = onDismiss,
    text = { Text(stringResource(if (repeating) R.string.calendar_repeating else R.string.calendar_delete_confirm)) },
    confirmButton = {
      Column(horizontalAlignment = Alignment.End) {
        if (repeating) {
          TextButton(onClick = { onDismiss(); onDelete(Scope.This) }, colors = red) { Text(stringResource(R.string.calendar_delete_this)) }
          TextButton(onClick = { onDismiss(); onDelete(Scope.Future) }, colors = red) { Text(stringResource(R.string.calendar_delete_future)) }
        } else {
          TextButton(onClick = { onDismiss(); onDelete(Scope.This) }, colors = red) { Text(stringResource(R.string.calendar_delete_event)) }
        }
        TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) }
      }
    },
  )
}

/** A red Delete Event alone in its group at the foot, as iOS sets it. */
@Composable
private fun DeleteRow(onClick: () -> Unit) {
  InsetGroup {
    row {
      Box(Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).heightIn(min = Space.row), contentAlignment = Alignment.Center) {
        Text(stringResource(R.string.calendar_delete_event), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.error)
      }
    }
  }
}

/**
 * An event, as iPhone's Calendar shows one: its name and place, when (on the phone's clock), its
 * calendar, repeat and alerts, its notes; Edit and Delete Event where its calendar can be changed.
 */
@Composable
internal fun EventPage(engine: AccountInterface, source: CalendarSource, key: Key.CalendarEvent, nav: Nav) {
  val context = LocalContext.current
  val locale = LocalConfiguration.current.locales[0]
  val zone = ZoneId.systemDefault()
  val scope = rememberCoroutineScope()
  val generation = rememberGeneration(source, true)
  var detail by remember { mutableStateOf<EventDetail?>(null) }
  var calendar by remember { mutableStateOf<CalendarInfo?>(null) }
  var read by remember { mutableStateOf(false) }
  var deleting by remember { mutableStateOf(false) }
  LaunchedEffect(generation, key.id) {
    val (d, cals) = withContext(Dispatchers.IO) { runCatching { source.event(key.id) }.getOrNull() to runCatching { source.calendars() }.getOrDefault(emptyList()) }
    // Gone (deleted here, in another app, or from iCloud): back to the calendar.
    if (d == null && read) { nav.back(); return@LaunchedEffect }
    detail = d; calendar = cals.firstOrNull { it.id == d?.calendarId }; read = true
  }
  val extras = rememberExtras(engine, detail)
  Scaffold(
    topBar = {
      PushedTopBar("", onBack = nav::back) {
        if (detail?.writable == true) BarText(stringResource(R.string.action_edit), { nav.push(Key.EventEdit(id = key.id, begin = key.begin)) })
      }
    },
    containerColor = Color.Transparent,
    contentWindowInsets = WindowInsets(0),
  ) { inner ->
    val d = detail
    if (d == null) { Box(Modifier.padding(inner)) { Loading() }; return@Scaffold }
    // A series made here shows the occurrence tapped; every other row is one occurrence already.
    val (startMs, endMs) = if (d.rule != null && key.begin != 0L) key.begin to key.end else d.start to d.end
    val (from, to) = shownSpan(d.allDay, startMs, endMs, zone)
    val longDate = pattern("yMMMMEEEEd", locale)
    val time = Clock.time(context, locale)
    val lines = when {
      d.allDay && from.toLocalDate() == to.toLocalDate() -> listOf(from.format(longDate), stringResource(R.string.calendar_all_day))
      d.allDay -> listOf(stringResource(R.string.calendar_from, from.format(longDate)), stringResource(R.string.calendar_to, to.format(longDate)))
      from.toLocalDate() == to.toLocalDate() -> listOf(from.format(longDate), stringResource(R.string.calendar_from_to, from.format(time), to.format(time)))
      else -> {
        val both = Clock.dateAndTime(context, "yMMMEd", locale)
        listOf(stringResource(R.string.calendar_from, from.format(both)), stringResource(R.string.calendar_to, to.format(both)))
      }
    }
    val repeat = when {
      d.rule != null -> repeatShown(d.rule)
      d.occurrence -> extras?.let { repeatShown(it.repeat) }
      else -> null
    }
    val alerts = extras?.alerts?.map { it.toInt() } ?: d.alerts
    Column(
      Modifier.fillMaxSize().padding(inner).verticalScroll(rememberScrollState()).padding(bottom = LocalBottomBar.current + Space.x8),
      verticalArrangement = Arrangement.spacedBy(Space.x2),
    ) {
      SelectionContainer {
        Column(Modifier.padding(horizontal = Space.inset).padding(top = Space.x2, bottom = Space.x4), verticalArrangement = Arrangement.spacedBy(Space.x1)) {
          Text(d.title.ifBlank { stringResource(R.string.calendar_new_event) }, style = MaterialTheme.typography.headlineMedium)
          d.location?.let { Text(it, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant) }
          Spacer(Modifier.height(Space.x2))
          for (l in lines) Text(l, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
      }
      InsetGroup {
        calendar?.let { c ->
          row { ListRow(stringResource(R.string.calendar_calendar), value = c.name, trailing = { Box(Modifier.size(Space.x3).background(Color(c.colour), CircleShape)) }) }
        }
        repeat?.takeIf { it.choice != RepeatChoice.Never }?.let { r ->
          row { ListRow(stringResource(R.string.calendar_repeat), value = stringResource(r.choice.label)) }
        }
        if (alerts.isNotEmpty()) row { ListRow(stringResource(R.string.calendar_alert), value = alertsText(alerts, d.allDay)) }
      }
      d.notes?.let { notes ->
        GroupLabel(stringResource(R.string.app_notes))
        InsetGroup {
          row { SelectionContainer { Text(notes, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.fillMaxWidth().padding(Space.x4)) } }
        }
      }
      if (d.writable) {
        Spacer(Modifier.height(Space.x4))
        DeleteRow { deleting = true }
      }
    }
    if (deleting) DeleteDialog(d.occurrence, onDismiss = { deleting = false }) { s ->
      scope.launch {
        withContext(Dispatchers.IO) { runCatching { source.delete(d, s) } }
        nav.back()
      }
    }
  }
}

/** A field inside a form group: no outline, the hint in the quiet colour, as iOS's forms have it. */
@Composable
internal fun FormField(value: String, onChange: (String) -> Unit, hint: String, style: TextStyle, minLines: Int = 1, singleLine: Boolean = false, keyboard: KeyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences)) {
  BasicTextField(
    value = value, onValueChange = onChange, minLines = minLines, singleLine = singleLine,
    textStyle = style.copy(color = MaterialTheme.colorScheme.onSurface),
    cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
    keyboardOptions = keyboard,
    modifier = Modifier.fillMaxWidth().heightIn(min = Space.row).padding(horizontal = Space.x4, vertical = 14.dp).semantics { contentDescription = hint },
    decorationBox = { field ->
      if (value.isEmpty()) Text(hint, style = style, color = MaterialTheme.colorScheme.onSurfaceVariant)
      field()
    },
  )
}

/** A row whose value is one of a few choices (Repeat, Calendar, Alert): its menu opens from the value. */
@Composable
internal fun ChoiceRow(title: String, value: String, enabled: Boolean = true, leading: (@Composable () -> Unit)? = null, choices: List<Pair<String, () -> Unit>>) {
  var open by remember { mutableStateOf(false) }
  Box {
    ListRow(
      title, value = value, chevron = enabled, leading = leading,
      titleColor = if (enabled) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant,
      onClick = if (enabled) ({ open = true }) else null,
    )
    DropdownMenu(expanded = open, onDismissRequest = { open = false }, shape = MaterialTheme.shapes.medium, modifier = Modifier.align(Alignment.TopEnd)) {
      for ((label, pick) in choices) DropdownMenuItem(text = { Text(label) }, onClick = { open = false; pick() })
    }
  }
}

/** A row with a switch, the whole row toggling. */
@Composable
private fun SwitchLine(title: String, on: Boolean, onChange: (Boolean) -> Unit) {
  ListRow(title, modifier = Modifier.clickable(role = Role.Switch) { onChange(!on) }) { Switch(on, onCheckedChange = null) }
}

/** The calendar a new event goes in: the one last used, else iCloud's first that can take it. */
private fun lastCalendar(context: Context): Long = context.getSharedPreferences("calendar", Context.MODE_PRIVATE).getLong("last", -1)

/**
 * New Event and Edit Event, as iPhone's sheet lays them out: title and location; all-day, starts
 * and ends (the app's date and time chips, on the phone's clock); repeat and when it ends; the
 * calendar; two alerts; notes; and, editing, Delete Event. Cancel with changes asks first. One of
 * a repeating event's asks which events the change is for; a repeat changed is for the rest.
 */
@Composable
internal fun EventEditor(engine: AccountInterface, source: CalendarSource, key: Key.EventEdit, nav: Nav) {
  val context = LocalContext.current
  val locale = LocalConfiguration.current.locales[0]
  val zone = ZoneId.systemDefault()
  val scope = rememberCoroutineScope()
  var detail by remember { mutableStateOf<EventDetail?>(null) }
  var calendars by remember { mutableStateOf(emptyList<CalendarInfo>()) }
  var form by remember { mutableStateOf<EventForm?>(null) }
  var original by remember { mutableStateOf<EventForm?>(null) }
  var repeat by remember { mutableStateOf(RepeatShown(RepeatChoice.Never, null)) }
  var repeatKnown by remember { mutableStateOf(true) }
  var alertsChanged by remember { mutableStateOf(false) }
  var repeatChanged by remember { mutableStateOf(false) }
  var pick by remember { mutableStateOf<String?>(null) }
  var asking by remember { mutableStateOf(false) }
  var leaving by remember { mutableStateOf(false) }
  var deleting by remember { mutableStateOf(false) }

  LaunchedEffect(key) {
    val (d, cals) = withContext(Dispatchers.IO) {
      (key.id?.let { runCatching { source.event(it) }.getOrNull() }) to runCatching { source.calendars() }.getOrDefault(emptyList())
    }
    calendars = cals.filter { it.writable }
    if (key.id != null && d == null) { nav.back(); return@LaunchedEffect }
    val f = if (d == null) {
      val day = LocalDate.ofEpochDay(key.day)
      val (s, e) = key.from?.let { day.atStartOfDay().plusMinutes(it.toLong()) to day.atStartOfDay().plusMinutes((key.to ?: (it + 60)).toLong()) }
        ?: newEventTimes(day, LocalDateTime.now(zone))
      val last = lastCalendar(context)
      EventForm("", "", false, s, e, calendars.firstOrNull { it.id == last }?.id ?: calendars.firstOrNull()?.id ?: -1, null, emptyList(), "")
    } else {
      val (s, e) = shownSpan(d.allDay, d.start, d.end, zone)
      repeat = repeatShown(d.rule)
      // An iCloud occurrence's repeat is in iCloud: asked for below, unknown until then.
      repeatKnown = !d.occurrence
      EventForm(d.title, d.location.orEmpty(), d.allDay, s, e, d.calendarId, d.rule, d.alerts, d.notes.orEmpty())
    }
    detail = d; form = f; original = f
  }
  // Apple's repeat and alerts for an iCloud event, shown unless changed meanwhile.
  val extras = rememberExtras(engine, detail)
  LaunchedEffect(extras) {
    val x = extras ?: return@LaunchedEffect
    if (!repeatChanged) { repeat = repeatShown(x.repeat); repeatKnown = true }
    if (!alertsChanged) {
      val a = x.alerts.map { it.toInt() }
      form = form?.copy(alerts = a); original = original?.copy(alerts = a)
    }
  }

  val f = form
  val changed = f != null && (f != original || alertsChanged || repeatChanged)
  fun cancel() { if (changed) leaving = true else nav.back() }
  BackHandler(enabled = changed) { leaving = true }

  fun save(s: Scope) {
    val now = form ?: return
    val done = now.fixed().copy(repeat = if (repeat.choice == RepeatChoice.Custom) detail?.rule else ruleOf(repeat.choice, repeat.until, now.allDay, zone))
    scope.launch {
      withContext(Dispatchers.IO) {
        runCatching {
          val d = detail
          if (d == null) {
            source.create(done)
            context.getSharedPreferences("calendar", Context.MODE_PRIVATE).edit().putLong("last", done.calendarId).apply()
          } else source.update(d, done, s, alertsChanged, repeatChanged)
        }
      }
      nav.back()
    }
  }
  fun done() {
    val d = detail
    when {
      d == null -> save(Scope.This)
      !changed -> nav.back()
      d.occurrence -> asking = true
      else -> save(Scope.This)
    }
  }

  Scaffold(
    topBar = {
      PushedTopBar(
        stringResource(if (key.id == null) R.string.calendar_new_event else R.string.calendar_edit_event),
        onBack = ::cancel, backIcon = R.drawable.ic_close, backLabel = stringResource(R.string.action_cancel), cancel = true,
      ) {
        BarText(stringResource(if (key.id == null) R.string.action_add else R.string.action_done), ::done, enabled = f != null && f.title.isNotBlank() && f.calendarId >= 0)
      }
    },
    containerColor = Color.Transparent,
    contentWindowInsets = WindowInsets(0),
  ) { inner ->
    if (f == null) { Box(Modifier.padding(inner)) { Loading() }; return@Scaffold }
    fun set(change: EventForm.() -> EventForm) { form = form?.change() }
    val date = pattern("yMMMd", locale)
    val time = Clock.time(context, locale)
    val presets = if (f.allDay) ALL_DAY_ALERTS else TIMED_ALERTS
    val none = stringResource(R.string.calendar_alert_none)
    val occurrence = detail?.occurrence == true
    Column(
      Modifier.fillMaxSize().padding(inner).imePadding().verticalScroll(rememberScrollState()).padding(top = Space.x2, bottom = LocalBottomBar.current + Space.x8),
      verticalArrangement = Arrangement.spacedBy(Space.group - Space.x2),
    ) {
      InsetGroup {
        row { FormField(f.title, { v -> set { copy(title = v) } }, stringResource(R.string.calendar_title), MaterialTheme.typography.titleMedium, singleLine = true) }
        row { FormField(f.location, { v -> set { copy(location = v) } }, stringResource(R.string.calendar_location), MaterialTheme.typography.bodyLarge, singleLine = true) }
      }
      InsetGroup {
        row {
          SwitchLine(stringResource(R.string.calendar_all_day), f.allDay) { on ->
            // Alerts are counted differently all-day; one that has no place there goes, as on iOS.
            val kept = f.alerts.filter { it in (if (on) ALL_DAY_ALERTS else TIMED_ALERTS) }
            if (kept != f.alerts) alertsChanged = true
            set { copy(allDay = on, alerts = kept) }
          }
        }
        for ((label, isStart) in listOf(R.string.calendar_starts to true, R.string.calendar_ends to false)) row {
          val at = if (isStart) f.start else f.end
          Row(Modifier.fillMaxWidth().heightIn(min = Space.row).padding(start = Space.x4, end = Space.x3), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.x2)) {
            Text(stringResource(label), style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
            Chip(at.format(date)) { pick = if (isStart) "startDay" else "endDay" }
            if (!f.allDay) Chip(at.format(time)) { pick = if (isStart) "startTime" else "endTime" }
          }
        }
      }
      InsetGroup {
        val choices = RepeatChoice.entries.filter { it != RepeatChoice.Custom }
        row {
          ChoiceRow(
            stringResource(R.string.calendar_repeat), if (repeatKnown) stringResource(repeat.choice.label) else "…", enabled = repeatKnown,
            choices = choices.map { c -> stringResource(c.label) to { repeat = RepeatShown(c, repeat.until.takeIf { c != RepeatChoice.Never }); repeatChanged = true } },
          )
        }
        if (repeat.choice != RepeatChoice.Never && repeatKnown) row {
          Row(Modifier.fillMaxWidth().heightIn(min = Space.row).padding(start = Space.x4, end = Space.x3), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.x2)) {
            Text(stringResource(R.string.calendar_end_repeat), style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
            Chip(repeat.until?.format(date) ?: stringResource(R.string.calendar_repeat_never)) { pick = "until" }
            if (repeat.until != null) {
              Icon(
                painterResource(R.drawable.ic_close), contentDescription = stringResource(R.string.calendar_repeat_never),
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(36.dp).clickable(role = Role.Button) { repeat = repeat.copy(until = null); repeatChanged = true }.padding(Space.x2),
              )
            }
          }
        }
      }
      if (calendars.size > 1 || calendars.none { it.id == f.calendarId }) InsetGroup {
        row {
          val c = calendars.firstOrNull { it.id == f.calendarId }
          ChoiceRow(
            stringResource(R.string.calendar_calendar), c?.name.orEmpty(), enabled = !occurrence,
            leading = c?.let { { Box(Modifier.size(Space.x3).background(Color(it.colour), CircleShape)) } },
            choices = calendars.map { k -> k.name to { set { copy(calendarId = k.id) } } },
          )
        }
      }
      InsetGroup {
        val firstAlert = f.alerts.getOrNull(0)
        val secondAlert = f.alerts.getOrNull(1)
        fun label(m: Int?) = m?.let { alertLabel(it, f.allDay) }
        row {
          ChoiceRow(
            stringResource(R.string.calendar_alert), label(firstAlert)?.let { stringResource(it) } ?: none,
            choices = listOf(none to { alertsChanged = true; set { copy(alerts = emptyList()) } }) +
              presets.map { m -> stringResource(alertLabel(m, f.allDay)!!) to { alertsChanged = true; set { copy(alerts = listOfNotNull(m, secondAlert).distinct()) } } },
          )
        }
        if (firstAlert != null) row {
          ChoiceRow(
            stringResource(R.string.calendar_second_alert), label(secondAlert)?.let { stringResource(it) } ?: none,
            choices = listOf(none to { alertsChanged = true; set { copy(alerts = listOf(firstAlert)) } }) +
              presets.filter { it != firstAlert }.map { m -> stringResource(alertLabel(m, f.allDay)!!) to { alertsChanged = true; set { copy(alerts = listOf(firstAlert, m)) } } },
          )
        }
      }
      InsetGroup {
        row { FormField(f.notes, { v -> set { copy(notes = v) } }, stringResource(R.string.app_notes), MaterialTheme.typography.bodyLarge, minLines = 3) }
      }
      if (detail?.writable == true) DeleteRow { deleting = true }
    }
  }

  when (pick) {
    "startDay" -> DayDialog(f!!.start.toLocalDate(), { pick = null }) { d ->
      // The end moves with the start, keeping the event as long, as iOS moves it.
      val length = java.time.Duration.between(f.start, f.end)
      form = f.copy(start = d.atTime(f.start.toLocalTime()), end = d.atTime(f.start.toLocalTime()).plus(length))
    }
    "startTime" -> TimeDialog(f!!.start.toLocalTime(), { pick = null }) { t ->
      val length = java.time.Duration.between(f.start, f.end)
      form = f.copy(start = f.start.with(t), end = f.start.with(t).plus(length))
    }
    "endDay" -> DayDialog(f!!.end.toLocalDate(), { pick = null }) { d -> form = f.copy(end = d.atTime(f.end.toLocalTime())).fixed() }
    "endTime" -> TimeDialog(f!!.end.toLocalTime(), { pick = null }) { t -> form = f.copy(end = f.end.with(t)).fixed() }
    "until" -> DayDialog(repeat.until ?: f!!.start.toLocalDate().plusMonths(1), { pick = null }) { d -> repeat = repeat.copy(until = maxOf(d, f!!.start.toLocalDate())); repeatChanged = true }
  }
  if (asking) {
    AlertDialog(
      onDismissRequest = { asking = false },
      text = { Text(stringResource(R.string.calendar_repeating)) },
      confirmButton = {
        Column(horizontalAlignment = Alignment.End) {
          // A repeat can't change for one occurrence alone: for it and the ones after it only.
          if (!repeatChanged) TextButton(onClick = { asking = false; save(Scope.This) }) { Text(stringResource(R.string.calendar_save_this)) }
          TextButton(onClick = { asking = false; save(Scope.Future) }) { Text(stringResource(R.string.calendar_save_future)) }
          TextButton(onClick = { asking = false }) { Text(stringResource(R.string.action_cancel)) }
        }
      },
    )
  }
  if (leaving) DiscardDialog(onDismiss = { leaving = false }) { nav.back() }
  detail?.let { d ->
    if (deleting) DeleteDialog(d.occurrence, onDismiss = { deleting = false }) { s ->
      scope.launch {
        withContext(Dispatchers.IO) { runCatching { source.delete(d, s) } }
        // The event's own page goes too: there is nothing left to show.
        nav.backOut(2)
      }
    }
  }
}

/** Cancel with changes, as iOS asks: Discard Changes, or Keep Editing. */
@Composable
internal fun DiscardDialog(onDismiss: () -> Unit, onDiscard: () -> Unit) {
  AlertDialog(
    onDismissRequest = onDismiss,
    text = { Text(stringResource(R.string.edit_discard_question)) },
    confirmButton = {
      TextButton(onClick = { onDismiss(); onDiscard() }, colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error)) {
        Text(stringResource(R.string.edit_discard))
      }
    },
    dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.edit_keep)) } },
  )
}
