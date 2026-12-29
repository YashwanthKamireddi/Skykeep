package io.github.yashwanthkamireddi.skykeep.ui.calendar

import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.kit.BarButton
import io.github.yashwanthkamireddi.skykeep.ui.kit.BarText
import io.github.yashwanthkamireddi.skykeep.ui.kit.EmptyState
import io.github.yashwanthkamireddi.skykeep.ui.kit.GroupFooter
import io.github.yashwanthkamireddi.skykeep.ui.kit.GroupLabel
import io.github.yashwanthkamireddi.skykeep.ui.kit.InsetGroup
import io.github.yashwanthkamireddi.skykeep.ui.kit.ListRow
import io.github.yashwanthkamireddi.skykeep.ui.kit.SkySheet
import io.github.yashwanthkamireddi.skykeep.ui.kit.Tone
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Apple's seven calendar colours, in its picker's order (the engine's own list), each with its name for TalkBack. */
private val CALENDAR_COLOURS = listOf(
  0xFFFF2D55.toInt() to R.string.reminders_colour_red, 0xFFFF9500.toInt() to R.string.reminders_colour_orange,
  0xFFFFCC00.toInt() to R.string.reminders_colour_yellow, 0xFF65DB39.toInt() to R.string.reminders_colour_green,
  0xFF34AADC.toInt() to R.string.reminders_colour_blue, 0xFFCC73E1.toInt() to R.string.reminders_colour_purple,
  0xFFA2845E.toInt() to R.string.reminders_colour_brown,
)

/**
 * Calendars, as iPhone's sheet lists them: each with a check in its own colour while it is shown,
 * iCloud's own with an info button (its name, its colour, Delete Calendar) and Add Calendar under
 * them; then the phone's other accounts', and Birthdays, Holidays and Reminders.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
internal fun CalendarsSheet(source: CalendarSource, calendars: List<CalendarInfo>, onDismiss: () -> Unit, onShow: (CalendarInfo, Boolean) -> Unit) {
  // The calendar whose info is shown in place of the list, by its row; -1 for a new one.
  var editing by rememberSaveable { mutableStateOf<Long?>(null) }
  SkySheet(onDismissRequest = onDismiss) {
    editing?.let { e -> CalendarEditor(source, calendars.firstOrNull { it.id == e && it.ours }, calendars.filter { it.ours }) { editing = null }; return@SkySheet }
    Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = Space.x8)) {
      Text(
        stringResource(R.string.calendar_calendars), style = MaterialTheme.typography.titleLarge,
        modifier = Modifier.padding(horizontal = Space.inset).padding(bottom = Space.x2).semantics { heading() },
      )
      if (calendars.isEmpty()) EmptyState(R.drawable.ic_calendar, stringResource(R.string.calendar_none))
      for ((account, group) in calendars.groupBy { if (it.ours) "iCloud" else if (it.id in MADE) stringResource(R.string.calendar_other) else it.account }) {
        GroupLabel(account)
        InsetGroup {
          for (c in group) row {
            Row(verticalAlignment = Alignment.CenterVertically) {
              ListRow(
                c.name, leading = { ShownMark(c.shown, Color(c.colour)) },
                modifier = Modifier.weight(1f).toggleable(c.shown, role = Role.Checkbox) { onShow(c, it) },
              )
              if (c.ours && c.writable) BarButton(R.drawable.ic_info, stringResource(R.string.calendar_edit_named, c.name), { editing = c.id }, tint = MaterialTheme.colorScheme.primary)
            }
          }
          if (group.first().ours) row {
            ListRow(stringResource(R.string.calendar_add_calendar), titleColor = MaterialTheme.colorScheme.primary, onClick = { editing = -1 })
          }
        }
      }
    }
  }
}

/** A check in the calendar's own colour while it is shown; its ring alone while hidden. */
@Composable
private fun ShownMark(on: Boolean, colour: Color) {
  Box(
    Modifier.size(Space.x6).then(if (on) Modifier.background(colour, CircleShape) else Modifier.border(2.dp, colour, CircleShape)),
    contentAlignment = Alignment.Center,
  ) { if (on) Icon(painterResource(R.drawable.ic_check), contentDescription = null, tint = Color.White, modifier = Modifier.size(Space.x4)) }
}

/** A calendar's name and colour, new or as it is, and Delete Calendar. iCloud's reason stays here when it refuses. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CalendarEditor(source: CalendarSource, c: CalendarInfo?, all: List<CalendarInfo>, onClose: () -> Unit) {
  val scope = rememberCoroutineScope()
  val used = remember { all.map { it.colour }.toSet() }
  var name by rememberSaveable { mutableStateOf(c?.name.orEmpty()) }
  // A new one starts at the first colour no other has, as Apple gives it.
  var colour by rememberSaveable { mutableIntStateOf(c?.colour ?: CALENDAR_COLOURS.firstOrNull { it.first !in used }?.first ?: CALENDAR_COLOURS[0].first) }
  var busy by remember { mutableStateOf(false) }
  var trouble by remember { mutableStateOf<String?>(null) }
  var deleting by remember { mutableStateOf(false) }
  val focus = remember { FocusRequester() }
  LaunchedEffect(Unit) { if (c == null) runCatching { focus.requestFocus() } }
  val offline = stringResource(R.string.calendar_not_kept)
  fun ask(act: () -> Unit) {
    busy = true; trouble = null
    scope.launch {
      val done = withContext(Dispatchers.IO) { runCatching(act) }
      busy = false
      done.onSuccess { onClose() }.onFailure { trouble = (it as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: offline }
    }
  }
  val clean = name.trim()
  Column(Modifier.verticalScroll(rememberScrollState()).imePadding().padding(bottom = Space.x8), verticalArrangement = Arrangement.spacedBy(Space.x4)) {
    Row(Modifier.fillMaxWidth().padding(start = Space.x2, end = Space.x2), verticalAlignment = Alignment.CenterVertically) {
      BarButton(R.drawable.ic_close, stringResource(R.string.action_cancel), onClose)
      Text(
        stringResource(if (c == null) R.string.calendar_add_calendar else R.string.calendar_edit_calendar), style = MaterialTheme.typography.titleLarge,
        modifier = Modifier.weight(1f).padding(start = Space.x1).semantics { heading() },
      )
      BarText(stringResource(R.string.action_done), { if (c != null && clean == c.name && colour == c.colour) onClose() else ask { source.keep(c, clean, colour) } }, enabled = clean.isNotEmpty() && !busy)
    }
    trouble?.let { GroupFooter(it, tone = Tone.Risk) }
    InsetGroup {
      row { FormField(name, { name = it }, stringResource(R.string.calendar_name), MaterialTheme.typography.bodyLarge, singleLine = true, keyboard = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences), focus = focus) }
      row {
        FlowRow(Modifier.fillMaxWidth().padding(horizontal = Space.x2, vertical = Space.x1)) {
          // Its own colour first where it isn't one of Apple's seven.
          val own = c?.colour?.takeIf { now -> CALENDAR_COLOURS.none { it.first == now } }
          for ((value, said) in listOfNotNull(own?.let { it to R.string.contacts_custom }) + CALENDAR_COLOURS) {
            val word = stringResource(said)
            Box(
              Modifier.size(Space.touch).clip(CircleShape).selectable(colour == value, role = Role.RadioButton) { colour = value }.semantics { contentDescription = word },
              contentAlignment = Alignment.Center,
            ) {
              if (colour == value) Box(Modifier.size(38.dp).border(2.5.dp, Color(value), CircleShape))
              Box(Modifier.size(28.dp).background(Color(value), CircleShape))
            }
          }
        }
      }
    }
    if (c != null) InsetGroup {
      row {
        Box(Modifier.fillMaxWidth().clickable(enabled = !busy, role = Role.Button) { deleting = true }.heightIn(min = Space.row), contentAlignment = Alignment.Center) {
          Text(stringResource(R.string.calendar_delete_calendar), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.error)
        }
      }
    }
    Spacer(Modifier.height(Space.x2))
  }
  if (deleting && c != null) AlertDialog(
    onDismissRequest = { deleting = false },
    title = { Text(stringResource(R.string.calendar_delete_named, c.name)) },
    text = { Text(stringResource(R.string.calendar_delete_all_events)) },
    confirmButton = {
      TextButton(onClick = { deleting = false; ask { source.remove(c) } }, colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error)) { Text(stringResource(R.string.calendar_delete_calendar)) }
    },
    dismissButton = { TextButton(onClick = { deleting = false }) { Text(stringResource(R.string.action_cancel)) } },
  )
}
