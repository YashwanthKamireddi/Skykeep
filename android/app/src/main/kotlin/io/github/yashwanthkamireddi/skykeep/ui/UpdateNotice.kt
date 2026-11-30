package io.github.yashwanthkamireddi.skykeep.ui

import android.text.format.Formatter
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.yashwanthkamireddi.skykeep.update.Release
import io.github.yashwanthkamireddi.skykeep.update.Updates
import io.github.yashwanthkamireddi.skykeep.update.Updates.State

/**
 * A newer Skykeep on Home: said once, calmly, with Update and Not Now. Not Now puts it away for
 * that version (Settings › About still has it); a later version is said again. Once the person
 * has pressed Update, how it is going stays here until it ends.
 */
@Composable
fun UpdateNotice() {
  val context = LocalContext.current
  val state by Updates.state.collectAsStateWithLifecycle()
  var putAway by remember { mutableStateOf(false) }
  UpdateWatch()
  val s = state
  if (s is State.Available && (putAway || Updates.putAway(context, s.release))) return
  if (s is State.Failed && s.check) return
  val text = textFor(s, inSettings = false) ?: return
  Notice(text, warning = s is State.Failed) {
    UpdateActions(s, onNotNow = { release -> Updates.notNow(context, release); putAway = true })
  }
}

/**
 * Settings › About: this copy's version and the latest one, and Check for Updates, which always
 * asks GitHub and says how it went.
 */
@Composable
fun UpdateRow() {
  val state by Updates.state.collectAsStateWithLifecycle()
  UpdateWatch()
  val s = state
  Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    textFor(s, inSettings = true)?.let {
      Text(it, style = MaterialTheme.typography.bodyMedium, color = if (s is State.Failed) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant)
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
      when (s) {
        State.Idle, State.UpToDate, State.Checking -> CheckButton(enabled = s != State.Checking)
        is State.Failed -> if (s.release == null) CheckButton(enabled = true) else UpdateActions(s, onNotNow = null)
        else -> UpdateActions(s, onNotNow = null)
      }
    }
  }
}

@Composable
private fun CheckButton(enabled: Boolean) {
  val context = LocalContext.current
  TextButton(onClick = { Updates.checkNow(context) }, enabled = enabled, contentPadding = PaddingValues(0.dp)) { Text("Check for Updates") }
}

/**
 * What Home and Settings both watch: the person back from Android's "Install unknown apps"
 * setting (the update carries on if they allowed it), and the question asked before a download
 * on mobile data.
 */
@Composable
private fun UpdateWatch() {
  val context = LocalContext.current
  val state by Updates.state.collectAsStateWithLifecycle()
  LifecycleResumeEffect(Unit) {
    Updates.onResumed(context)
    onPauseOrDispose {}
  }
  val ask = state as? State.AskMobileData ?: return
  AlertDialog(
    onDismissRequest = { Updates.cancelAsk(ask.release) },
    title = { Text("Download on mobile data?") },
    text = { Text("Skykeep ${ask.release.version} is ${Formatter.formatShortFileSize(context, ask.release.apk.size)}. You're not on Wi-Fi, so this may use your data plan.") },
    confirmButton = { TextButton(onClick = { Updates.update(context, ask.release, mobileDataOk = true) }) { Text("Download") } },
    dismissButton = { TextButton(onClick = { Updates.cancelAsk(ask.release) }) { Text("Not Now") } },
  )
}

/** The words for each moment of an update; null where Home (or Settings) says nothing. */
@Composable
private fun textFor(s: State, inSettings: Boolean): String? {
  val context = LocalContext.current
  val have = Updates.installed?.toString() ?: "an older version"
  fun size(bytes: Long) = Formatter.formatShortFileSize(context, bytes)
  return when (s) {
    State.Idle -> null
    State.Checking -> if (inSettings) "Checking for updates…" else null
    State.UpToDate -> if (inSettings) "Skykeep is up to date." else null
    is State.Available, is State.AskMobileData -> {
      val r = (s as? State.Available)?.release ?: (s as State.AskMobileData).release
      "Skykeep ${r.version} is available. You have $have."
    }
    is State.NeedsPermission ->
      "To update, allow Skykeep to install apps in Android's settings. Android still asks you before each install."
    is State.Downloading -> "Downloading Skykeep ${s.release.version}: ${size(s.done)} of ${size(s.release.apk.size)}."
    is State.Installing -> "Confirm in Android's dialog. Skykeep then opens as ${s.release.version}, with everything as you left it."
    is State.Confirm -> "Skykeep ${s.release.version} is downloaded and checked, ready to install."
    is State.Failed -> s.message
  }
}

/** The buttons for each moment of an update. */
@Composable
private fun UpdateActions(s: State, onNotNow: ((Release) -> Unit)?) {
  val context = LocalContext.current
  when (s) {
    is State.Available -> {
      Button(onClick = { Updates.update(context, s.release) }) { Text("Update") }
      onNotNow?.let { TextButton(onClick = { it(s.release) }) { Text("Not Now") } }
    }
    is State.NeedsPermission -> {
      Button(onClick = { context.startActivity(Updates.permissionSettings(context)) }) { Text("Open Settings") }
      TextButton(onClick = { Updates.cancelAsk(s.release); onNotNow?.invoke(s.release) }) { Text("Not Now") }
    }
    is State.Downloading -> LinearProgressIndicator(
      progress = { if (s.release.apk.size > 0) s.done.toFloat() / s.release.apk.size else 0f },
      modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
    )
    is State.Confirm -> Button(onClick = { Updates.showConfirm(context, s) }) { Text("Install") }
    is State.Failed -> {
      s.release?.let { r -> Button(onClick = { Updates.update(context, r) }) { Text("Try Again") } }
      TextButton(onClick = { Updates.dismiss(s.release) }) { Text("OK") }
    }
    else -> {}
  }
}
