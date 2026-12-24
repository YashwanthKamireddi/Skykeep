package io.github.yashwanthkamireddi.skykeep.ui

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.kit.*
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The bug form's names (ProblemReport.AREAS), each in the reader's language, in the same order. */
private val AREA_LABELS = listOf(
  R.string.report_area_notes, R.string.report_area_reminders, R.string.report_area_calendar, R.string.report_area_contacts,
  R.string.report_area_drive, R.string.report_area_photos, R.string.report_area_sign_in, R.string.report_area_sync,
  R.string.report_area_folders, R.string.report_area_install, R.string.report_area_other,
)

private enum class Step { Describe, Review, Saved }

/**
 * Settings › Report a Problem: the desktop's three steps on the phone (ProblemReport). Describe
 * what happened and, if it helps, record while making it happen again (the page can be left
 * while recording; Settings shows the recording with Stop); Review every word that will be
 * included; then the zip goes to the share sheet and, once the person is back from it, the bug
 * form opens, filled in.
 */
@Composable
internal fun ReportPage(onBack: () -> Unit) {
  androidx.activity.compose.BackHandler(onBack = onBack)
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  var area by rememberSaveable { mutableStateOf(-1) }
  var summary by rememberSaveable { mutableStateOf("") }
  var step by rememberSaveable { mutableStateOf(Step.Describe) }
  // Not saved with the page: a log of up to 2 MB is past what Android keeps for a page (its
  // saved state, about 1 MB, would crash the app). A page made again, after a rotation or a new
  // language or with Skykeep's process gone, gathers them again below, and Review shows those.
  var parts by remember { mutableStateOf<List<ProblemReport.Part>>(emptyList()) }
  var saved by rememberSaveable { mutableStateOf("") }
  // The bug form's address, and whether it is still to open when the person is back from sharing.
  var form by rememberSaveable { mutableStateOf("") }
  var formPending by rememberSaveable { mutableStateOf(false) }
  var trouble by rememberSaveable { mutableStateOf<String?>(null) }
  var since by remember { mutableStateOf(ProblemReport.recordingSince(context)) }
  var busy by remember { mutableStateOf(false) }
  // A recording past its 30 minutes ends while the page is open too.
  LaunchedEffect(since) {
    while (since != null) { delay(15_000); since = ProblemReport.recordingSince(context) }
  }
  val ready = area in ProblemReport.AREAS.indices && summary.isNotBlank()
  suspend fun gather() {
    busy = true
    parts = withContext(Dispatchers.IO) {
      ProblemReport.parts(
        ProblemReport.AREAS[area], summary, ProblemReport.facts(context),
        ProblemReport.log(ProblemReport.recordingSince(context)), ProblemReport.crashes(context),
        Scrub(context.applicationInfo.dataDir),
      )
    }
    busy = false
  }
  // Review made again without its parts (see above): gathered again, or back to Describe if
  // what was written is gone too.
  LaunchedEffect(step, parts.isEmpty()) {
    if (step == Step.Review && parts.isEmpty()) if (ready) gather() else step = Step.Describe
  }
  fun openForm() {
    try {
      context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(form)))
    } catch (_: ActivityNotFoundException) {
      trouble = context.getString(R.string.report_no_browser)
    }
  }
  fun share(file: java.io.File) {
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.share", file)
    val send = Intent(Intent.ACTION_SEND).setType("application/zip").putExtra(Intent.EXTRA_STREAM, uri)
      .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    context.startActivity(Intent.createChooser(send, file.name))
  }
  // The share sheet first, then the form: opened when Skykeep is in front again, so the sheet
  // never hides it. Watching from the page's start, so a resume caught up on registering only
  // opens a form still pending from before the page was made again.
  val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
  androidx.compose.runtime.DisposableEffect(lifecycle) {
    val back = androidx.lifecycle.LifecycleEventObserver { _, e ->
      if (e == androidx.lifecycle.Lifecycle.Event.ON_RESUME && formPending) { formPending = false; openForm() }
    }
    lifecycle.addObserver(back)
    onDispose { lifecycle.removeObserver(back) }
  }

  TitledList(
    title = stringResource(if (step == Step.Review) R.string.report_review_title else R.string.report_title),
    onBack = onBack,
  ) {
    when (step) {
      Step.Describe -> {
        item(key = "area") {
          GroupLabel(stringResource(R.string.report_area))
          InsetGroup(Modifier.selectableGroup()) {
            AREA_LABELS.forEachIndexed { i, label ->
              row {
                Row(
                  Modifier.fillMaxWidth().selectable(selected = area == i, role = Role.RadioButton, onClick = { area = i })
                    .heightIn(min = Space.row).padding(horizontal = Space.x4),
                  verticalAlignment = Alignment.CenterVertically,
                ) {
                  Text(stringResource(label), style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
                  if (area == i) Icon(painterResource(R.drawable.ic_check), contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(Space.x5))
                }
              }
            }
          }
        }
        item(key = "summary") {
          GroupLabel(stringResource(R.string.report_summary))
          OutlinedTextField(
            summary, { summary = it.take(300) }, singleLine = true,
            placeholder = { Text(stringResource(R.string.report_summary_placeholder)) },
            modifier = Modifier.fillMaxWidth().padding(horizontal = Space.page),
          )
        }
        item(key = "record") {
          Spacer(Modifier.height(Space.group))
          InsetGroup {
            row {
              ListRow(
                stringResource(R.string.report_record_title),
                detail = stringResource(R.string.report_record_hint),
                trailing = {
                  val s = since
                  if (s == null) {
                    SecondaryButton(stringResource(R.string.report_record), onClick = { ProblemReport.startRecording(context); since = ProblemReport.recordingSince(context) })
                  } else {
                    SecondaryButton(stringResource(R.string.report_stop), onClick = { ProblemReport.stopRecording(context); since = null })
                  }
                },
              )
            }
          }
          since?.let { s ->
            val left = ((ProblemReport.RECORD_FOR_MS - (System.currentTimeMillis() - s)) / 60_000 + 1).toInt().coerceAtLeast(1)
            GroupFooter(stringResource(R.string.report_recording) + " · " + pluralStringResource(R.plurals.report_minutes_left, left, left))
          }
        }
        item(key = "go") {
          Spacer(Modifier.height(Space.group))
          PrimaryButton(stringResource(R.string.report_review), enabled = ready, busy = busy, modifier = Modifier.padding(horizontal = Space.page), onClick = {
            trouble = null
            scope.launch { gather(); step = Step.Review }
          })
        }
      }
      Step.Review -> {
        item(key = "hint") {
          Text(
            stringResource(R.string.report_review_hint), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = Space.inset).padding(bottom = 12.dp),
          )
        }
        parts.forEach { p ->
          item(key = "part-${p.name}") {
            GroupLabel(p.name)
            InsetGroup {
              row {
                Box(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(Space.x3)) {
                  // Long logs are shown whole; the newest lines are at the end, as in the file.
                  Text(p.text.trimEnd(), style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace))
                }
              }
            }
          }
        }
        item(key = "save") {
          Spacer(Modifier.height(Space.group))
          Column(Modifier.padding(horizontal = Space.page), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            // Only what Review shows is saved: never while it is still being gathered.
            PrimaryButton(stringResource(R.string.report_save), enabled = parts.isNotEmpty() && ready, busy = busy, onClick = {
              val shown = parts
              val report = shown.firstOrNull() ?: return@PrimaryButton
              busy = true
              trouble = null
              scope.launch {
                val name = "Skykeep report " + java.text.SimpleDateFormat("yyyy-MM-dd HH.mm.ss", java.util.Locale.ROOT).format(java.util.Date()) + ".zip"
                val file = try {
                  withContext(Dispatchers.IO) { ProblemReport.save(context, shown, name) }
                } catch (e: Exception) {
                  // A full phone or a cache Android cleared: said on the page, the report kept.
                  if (e is kotlinx.coroutines.CancellationException) throw e
                  trouble = context.getString(R.string.report_save_failed, e.localizedMessage ?: e.javaClass.simpleName)
                  null
                } finally {
                  busy = false
                }
                if (file == null) return@launch
                val facts = shown.getOrNull(1)?.text.orEmpty()
                val fact = { label: String -> facts.lines().firstNotNullOfOrNull { it.removePrefix("$label: ").takeIf { v -> v != it } } ?: "" }
                form = ProblemReport.issueUrl(
                  ProblemReport.AREAS[area], report.text, fact("Skykeep"),
                  "Android ${fact("Android")}, ${fact("Phone")}", name,
                )
                saved = name
                step = Step.Saved
                ProblemReport.stopRecording(context)
                since = null
                try {
                  formPending = true
                  share(file)
                } catch (_: ActivityNotFoundException) {
                  formPending = false
                  openForm()
                }
              }
            })
            trouble?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = Tone.Risk.colour()) }
            SecondaryButton(stringResource(R.string.report_back), onClick = { step = Step.Describe }, modifier = Modifier.fillMaxWidth())
          }
        }
      }
      Step.Saved -> {
        item(key = "saved") {
          InsetGroup {
            row {
              Text(
                stringResource(R.string.report_saved_android, saved), style = MaterialTheme.typography.bodyLarge,
                modifier = Modifier.padding(Space.x4),
              )
            }
          }
          trouble?.let { GroupFooter(it, tone = Tone.Risk) }
        }
        item(key = "again") {
          Spacer(Modifier.height(Space.group))
          InsetGroup {
            row {
              ListRow(stringResource(R.string.report_share_again), titleColor = MaterialTheme.colorScheme.primary, onClick = {
                val file = java.io.File(java.io.File(context.cacheDir, "share"), saved)
                if (file.isFile) runCatching { share(file) }
              })
            }
            if (form.isNotEmpty()) row {
              ListRow(stringResource(R.string.report_open_form), titleColor = MaterialTheme.colorScheme.primary, onClick = { trouble = null; openForm() })
            }
          }
        }
      }
    }
  }
}
