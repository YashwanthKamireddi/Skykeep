package io.github.yashwanthkamireddi.skykeep.ui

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
 * included; then the zip goes to the share sheet and the bug form opens, filled in.
 */
@Composable
internal fun ReportPage(onBack: () -> Unit) {
  androidx.activity.compose.BackHandler(onBack = onBack)
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  var area by rememberSaveable { mutableStateOf(-1) }
  var summary by rememberSaveable { mutableStateOf("") }
  var step by rememberSaveable { mutableStateOf(Step.Describe) }
  var parts by remember { mutableStateOf<List<ProblemReport.Part>>(emptyList()) }
  var saved by rememberSaveable { mutableStateOf("") }
  var since by remember { mutableStateOf(ProblemReport.recordingSince(context)) }
  var busy by remember { mutableStateOf(false) }
  // A recording past its 30 minutes ends while the page is open too.
  LaunchedEffect(since) {
    while (since != null) { delay(15_000); since = ProblemReport.recordingSince(context) }
  }
  val ready = area >= 0 && summary.isNotBlank()

  TitledList(
    title = stringResource(if (step == Step.Review) R.string.report_review_title else R.string.report_title),
    onBack = onBack, backLabel = stringResource(R.string.settings),
  ) {
    when (step) {
      Step.Describe -> {
        item(key = "area") {
          GroupLabel(stringResource(R.string.report_area))
          Group {
            Column(Modifier.selectableGroup()) {
              AREA_LABELS.forEachIndexed { i, label ->
                Row(
                  Modifier.fillMaxWidth().selectable(selected = area == i, role = Role.RadioButton, onClick = { area = i })
                    .heightIn(min = Space.row).padding(horizontal = 16.dp),
                  verticalAlignment = Alignment.CenterVertically,
                ) {
                  Text(stringResource(label), style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
                  if (area == i) Icon(painterResource(R.drawable.ic_check), contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(20.dp))
                }
                if (i < AREA_LABELS.lastIndex) RowDivider()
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
          Group {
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
          since?.let { s ->
            val left = ((ProblemReport.RECORD_FOR_MS - (System.currentTimeMillis() - s)) / 60_000 + 1).toInt().coerceAtLeast(1)
            GroupFooter(stringResource(R.string.report_recording) + " · " + pluralStringResource(R.plurals.report_minutes_left, left, left))
          }
        }
        item(key = "go") {
          Spacer(Modifier.height(Space.group))
          PrimaryButton(stringResource(R.string.report_review), enabled = ready, busy = busy, modifier = Modifier.padding(horizontal = Space.page), onClick = {
            busy = true
            scope.launch {
              parts = withContext(Dispatchers.IO) {
                ProblemReport.parts(
                  ProblemReport.AREAS[area], summary, ProblemReport.facts(context),
                  ProblemReport.log(ProblemReport.recordingSince(context)), ProblemReport.crashes(context),
                  Scrub(context.applicationInfo.dataDir),
                )
              }
              busy = false
              step = Step.Review
            }
          })
        }
      }
      Step.Review -> {
        item(key = "hint") {
          Text(
            stringResource(R.string.report_review_hint), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = Space.page + 4.dp).padding(bottom = 12.dp),
          )
        }
        parts.forEach { p ->
          item(key = "part-${p.name}") {
            GroupLabel(p.name)
            Group {
              Box(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(12.dp)) {
                // Long logs are shown whole; the newest lines are at the end, as in the file.
                Text(p.text.trimEnd(), style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace))
              }
            }
          }
        }
        item(key = "save") {
          Spacer(Modifier.height(Space.group))
          Column(Modifier.padding(horizontal = Space.page), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            PrimaryButton(stringResource(R.string.report_save), busy = busy, onClick = {
              busy = true
              scope.launch {
                val name = "Skykeep report " + java.text.SimpleDateFormat("yyyy-MM-dd HH.mm.ss", java.util.Locale.ROOT).format(java.util.Date()) + ".zip"
                val file = withContext(Dispatchers.IO) { ProblemReport.save(context, parts, name) }
                val facts = parts.getOrNull(1)?.text.orEmpty()
                val fact = { label: String -> facts.lines().firstNotNullOfOrNull { it.removePrefix("$label: ").takeIf { v -> v != it } } ?: "" }
                val url = ProblemReport.issueUrl(
                  ProblemReport.AREAS[area], parts.first().text, fact("Skykeep"),
                  "Android ${fact("Android")}, ${fact("Phone")}", name,
                )
                busy = false
                saved = name
                step = Step.Saved
                ProblemReport.stopRecording(context)
                since = null
                context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
                val uri = FileProvider.getUriForFile(context, "${context.packageName}.share", file)
                val share = Intent(Intent.ACTION_SEND).setType("application/zip").putExtra(Intent.EXTRA_STREAM, uri)
                  .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                context.startActivity(Intent.createChooser(share, name))
              }
            })
            SecondaryButton(stringResource(R.string.report_back), onClick = { step = Step.Describe }, modifier = Modifier.fillMaxWidth())
          }
        }
      }
      Step.Saved -> {
        item(key = "saved") {
          Group {
            Text(
              stringResource(R.string.report_saved_android, saved), style = MaterialTheme.typography.bodyLarge,
              modifier = Modifier.padding(16.dp),
            )
          }
        }
        item(key = "again") {
          Spacer(Modifier.height(Space.group))
          Group {
            ListRow(stringResource(R.string.report_share_again), titleColor = MaterialTheme.colorScheme.primary, onClick = {
              val file = java.io.File(java.io.File(context.cacheDir, "share"), saved)
              if (file.isFile) {
                val uri = FileProvider.getUriForFile(context, "${context.packageName}.share", file)
                context.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("application/zip").putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), saved))
              }
            })
          }
        }
      }
    }
  }
}
