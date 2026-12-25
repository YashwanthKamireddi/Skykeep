package io.github.yashwanthkamireddi.skykeep.ui.kit

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneOffset

/** A day chosen in Material's date picker (the date chips' dialog, as Reminders' details use it). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DayDialog(day: LocalDate, onDismiss: () -> Unit, onPick: (LocalDate) -> Unit) {
  val state = rememberDatePickerState(initialSelectedDateMillis = day.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli())
  DatePickerDialog(
    onDismissRequest = onDismiss,
    confirmButton = {
      TextButton(onClick = {
        state.selectedDateMillis?.let { onPick(Instant.ofEpochMilli(it).atZone(ZoneOffset.UTC).toLocalDate()) }
        onDismiss()
      }) { Text(stringResource(R.string.action_done)) }
    },
    dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) } },
  ) { DatePicker(state) }
}

/** A time chosen in Material's time picker, on the phone's 12- or 24-hour clock. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TimeDialog(time: LocalTime, onDismiss: () -> Unit, onPick: (LocalTime) -> Unit) {
  val state = rememberTimePickerState(time.hour, time.minute)
  DatePickerDialog(
    onDismissRequest = onDismiss,
    confirmButton = { TextButton(onClick = { onPick(LocalTime.of(state.hour, state.minute)); onDismiss() }) { Text(stringResource(R.string.action_done)) } },
    dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) } },
  ) { Box(Modifier.fillMaxWidth().padding(Space.x4), contentAlignment = Alignment.Center) { TimePicker(state) } }
}
