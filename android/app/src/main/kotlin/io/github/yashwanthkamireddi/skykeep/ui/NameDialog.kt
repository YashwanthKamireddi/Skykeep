package io.github.yashwanthkamireddi.skykeep.ui

import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource
import io.github.yashwanthkamireddi.skykeep.R

/** A name asked for: a folder's, or a new name for an item. Names Apple can't hold are refused here. */
@Composable
internal fun NameDialog(title: String, initial: String, onDismiss: () -> Unit, onDone: (String) -> Unit) {
  var name by rememberSaveable { mutableStateOf(initial) }
  val clean = name.trim()
  // The keyboard goes with the dialog, whichever way it closes.
  val keyboard = androidx.compose.ui.platform.LocalSoftwareKeyboardController.current
  val close = { keyboard?.hide(); onDismiss() }
  val ok = clean.isNotEmpty() && '/' !in clean && clean != "." && clean != ".."
  AlertDialog(
    onDismissRequest = close,
    title = { Text(title) },
    text = { OutlinedTextField(name, { name = it }, singleLine = true, label = { Text(stringResource(R.string.drive_name)) }, isError = name.isNotEmpty() && !ok) },
    confirmButton = { TextButton(onClick = { keyboard?.hide(); onDone(clean) }, enabled = ok) { Text(stringResource(R.string.action_done)) } },
    dismissButton = { TextButton(onClick = close) { Text(stringResource(R.string.action_cancel)) } },
  )
}
