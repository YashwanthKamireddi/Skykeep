package io.github.yashwanthkamireddi.skykeep.ui.account

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.KeepCopies
import io.github.yashwanthkamireddi.skykeep.sync.PHOTOS_AUTHORITY
import io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup
import io.github.yashwanthkamireddi.skykeep.ui.kit.*
import io.github.yashwanthkamireddi.skykeep.ui.shell.LocalShell
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Account › Photos, as iOS's Settings › Photos: how its sync stands, then Back Up Photos (with
 * mobile data, while charging and the photos already here), then Copies on This Phone.
 */
/** Android 14's "Select photos": some of them only. */
private const val PICKED = "android.permission.READ_MEDIA_VISUAL_USER_SELECTED"

@Composable
fun PhotosSettingsPage(nav: Nav) {
  val shell = LocalShell.current ?: return
  val context = LocalContext.current
  val engine = shell.engine
  // Off unless turned on; from that moment on, never the whole camera roll at once unless asked.
  var backup by remember { mutableStateOf(PhotoBackup.on(context)) }
  var all by remember { mutableStateOf(PhotoBackup.all(context)) }
  var askAll by remember { mutableStateOf(false) }
  // What is still to go, read from the phone's own media list every few seconds while shown.
  var stopped by remember { mutableStateOf(PhotoBackup.stopped(context)) }
  val left by produceState<Int?>(null, backup, all) {
    while (backup) {
      val was = stopped
      stopped = PhotoBackup.stopped(context)
      // Allowed again: carried on now, not at the next run hours away.
      if (was == PhotoBackup.Stopped.NotAllowed && stopped != was) PhotoBackup.now(context)
      value = withContext(Dispatchers.IO) { runCatching { PhotoBackup.left(context) }.getOrNull() }
      kotlinx.coroutines.delay(5_000)
    }
    value = null
  }
  // The photos to read, and where each was taken: without ACCESS_MEDIA_LOCATION Android hands
  // over photos with their location removed, and the backup in iCloud would be missing it.
  val media = (if (android.os.Build.VERSION.SDK_INT >= 33) arrayOf(android.Manifest.permission.READ_MEDIA_IMAGES, android.Manifest.permission.READ_MEDIA_VIDEO)
  else arrayOf(android.Manifest.permission.READ_EXTERNAL_STORAGE)) + android.Manifest.permission.ACCESS_MEDIA_LOCATION
  val askMedia = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestMultiplePermissions()) { granted ->
    // Location is the person's choice: backup runs without it (photos then arrive without where).
    if (granted.filterKeys { it != android.Manifest.permission.ACCESS_MEDIA_LOCATION && it != PICKED }.values.all { it }) {
      backup = true; PhotoBackup.set(context, true)
      // Turned on: the photos already here are the person's to send or not, asked once (#312).
      // Not asked again once Back Up All was chosen: "New Photos Only" would then change nothing.
      askAll = !all
    }
  }
  // Copies of photos kept where other apps see them (#590): off unless turned on.
  var keepPhotos by remember { mutableStateOf(KeepCopies.on(context)) }
  // How many photos are kept so far, and whether the phone is too full to go on, read every few seconds while shown.
  val kept by produceState<Pair<uniffi.quince_mobile.KCount?, Boolean>>(null to false, keepPhotos) {
    while (keepPhotos) {
      value = withContext(Dispatchers.IO) { runCatching { engine.keepPhotosCount() }.getOrNull() to KeepCopies.full(context) }
      kotlinx.coroutines.delay(5_000)
    }
    value = null to false
  }
  var cellular by remember { mutableStateOf(PhotoBackup.mobileData(context)) }
  var charging by remember { mutableStateOf(PhotoBackup.whileCharging(context)) }

  SubPage(stringResource(R.string.app_photos), nav) {
    health(shell, PHOTOS_AUTHORITY)
    item(key = "backup") {
      GroupLabel(stringResource(R.string.main_back_up_photos))
      InsetGroup {
        row {
          // How many are still to go is the one line under it: live, and only while backing up.
          val n = left?.takeIf { backup && it > 0 }
          SwitchRow(
            stringResource(R.string.main_back_up_photos), backup,
            detail = when (stopped.takeIf { backup }) {
              PhotoBackup.Stopped.NotAllowed -> stringResource(R.string.backup_not_allowed)
              PhotoBackup.Stopped.Full -> stringResource(R.string.backup_icloud_full)
              null -> n?.let { pluralStringResource(R.plurals.main_left_to_back_up, it, it) }
            },
            detailTone = if (backup && stopped != null) Tone.Risk else Tone.Calm,
          ) { on ->
            if (on) askMedia.launch(media) else { backup = false; PhotoBackup.set(context, false) }
          }
        }
        if (backup && stopped == PhotoBackup.Stopped.NotAllowed) row {
          ListRow(stringResource(R.string.backup_allow_all), titleColor = MaterialTheme.colorScheme.primary, onClick = {
            context.startActivity(
              android.content.Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.fromParts("package", context.packageName, null)),
            )
          })
        }
        if (backup) {
          if (!all) row { ListRow(stringResource(R.string.main_back_up_existing), titleColor = MaterialTheme.colorScheme.primary, onClick = { askAll = true }) }
          row { SwitchRow(stringResource(R.string.main_mobile_data), cellular) { cellular = it; PhotoBackup.setMobileData(context, it) } }
          row { SwitchRow(stringResource(R.string.main_while_charging), charging) { charging = it; PhotoBackup.setWhileCharging(context, it) } }
        }
      }
    }
    item(key = "keep") {
      GroupLabel(stringResource(R.string.keep_section))
      InsetGroup {
        row {
          // How far the copies have got, or that the phone is too full to go on: live state only.
          val n = kept.first?.takeIf { keepPhotos && it.total > 0u }
          SwitchRow(
            stringResource(R.string.keep_photos), keepPhotos,
            detail = if (kept.second) stringResource(R.string.keep_full)
            else n?.let { pluralStringResource(R.plurals.keep_photos_progress, it.total.toInt(), it.kept.toInt(), it.total.toInt()) },
            detailTone = if (kept.second) Tone.Risk else Tone.Calm,
          ) {
            keepPhotos = it; KeepCopies.set(context, it)
          }
        }
      }
      // Kept: what a deleted copy or a deletion in iCloud does here is a choice's cost, said nowhere else.
      GroupFooter(stringResource(R.string.keep_footer))
    }
  }
  if (askAll) {
    AlertDialog(
      onDismissRequest = { askAll = false },
      title = { Text(stringResource(R.string.main_back_up_existing_title)) },
      text = { Text(stringResource(R.string.main_back_up_existing_body)) },
      confirmButton = {
        TextButton(onClick = { askAll = false; all = true; PhotoBackup.backUpAll(context) }) { Text(stringResource(R.string.main_back_up_all)) }
      },
      dismissButton = { TextButton(onClick = { askAll = false }) { Text(stringResource(R.string.main_new_photos_only)) } },
    )
  }
}
