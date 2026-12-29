package io.github.yashwanthkamireddi.skykeep.ui.account

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.setSyncEvery
import io.github.yashwanthkamireddi.skykeep.sync.syncEvery
import io.github.yashwanthkamireddi.skykeep.ui.NotSentSection
import io.github.yashwanthkamireddi.skykeep.ui.UpdateRow
import io.github.yashwanthkamireddi.skykeep.ui.kit.*
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.LocalShell
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space

/** Account › Sync: how often the phone fetches by itself; a change is sent to the schedule at once. */
@Composable
fun FetchPage(nav: Nav) {
  val context = LocalContext.current
  val account = LocalShell.current?.account
  var every by remember { mutableLongStateOf(syncEvery(context)) }
  SubPage(stringResource(R.string.main_section_sync), nav) {
    item(key = "every") {
      InsetGroup(Modifier.selectableGroup()) {
        for ((seconds, label) in FETCH) row {
          Row(
            Modifier.fillMaxWidth().selectable(selected = every == seconds, role = Role.RadioButton, onClick = {
              every = seconds
              setSyncEvery(context, account, seconds)
            }).heightIn(min = Space.row).padding(horizontal = Space.x4),
            verticalAlignment = Alignment.CenterVertically,
          ) {
            Text(stringResource(label), style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
            // A tick beside the one chosen, as iOS marks a choice in a list.
            if (every == seconds) Icon(painterResource(R.drawable.ic_check), contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(Space.x5))
          }
        }
      }
    }
  }
}

/** Account › Not Sent: the changes iCloud didn't accept, each with Try Again and Discard. */
@Composable
fun NotSentPage(nav: Nav) {
  val shell = LocalShell.current ?: return
  SubPage(stringResource(R.string.notsent_title), nav) {
    item(key = "not-sent") { NotSentSection(shell.engine, shell.account) }
  }
}

/** Account › Privacy: what Skykeep talks to and keeps, in one paragraph. */
@Composable
fun PrivacyPage(nav: Nav) {
  val engine = LocalShell.current?.engine
  val scope = rememberCoroutineScope()
  var keepPassword by remember { mutableStateOf<Boolean?>(null) }
  LaunchedEffect(engine) { keepPassword = withContext(Dispatchers.IO) { engine?.remembersPassword() } }
  SubPage(stringResource(R.string.main_section_privacy), nav) {
    item(key = "privacy") {
      InsetGroup {
        row { Text(stringResource(R.string.main_privacy_body), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(Space.x4)) }
      }
    }
    keepPassword?.let { on ->
      item(key = "password") {
        Spacer(Modifier.height(Space.group))
        InsetGroup {
          row {
            SwitchRow(stringResource(R.string.signin_remember_password), on) { v ->
              // Shown as the engine then has it: a password that couldn't be erased leaves it on.
              scope.launch {
                keepPassword = withContext(Dispatchers.IO) { runCatching { engine?.rememberPassword(v) }; engine?.remembersPassword() }
              }
            }
          }
        }
      }
    }
  }
}

/**
 * Account › About: this copy's version and its update (Check for Updates), the licence and that
 * Skykeep isn't Apple's, the source code, and the open-source licences.
 */
@Composable
fun AboutPage(nav: Nav) {
  val context = LocalContext.current
  val version = remember { runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull() }
  SubPage(stringResource(R.string.main_section_about), nav) {
    item(key = "about") {
      InsetGroup {
        row {
          Row(Modifier.padding(Space.x4), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            Image(painterResource(R.drawable.skykeep_logo), contentDescription = null, modifier = Modifier.size(Space.row))
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
              Text("Skykeep${version?.let { " $it" } ?: ""}", style = MaterialTheme.typography.titleMedium)
              UpdateRow()
            }
          }
          // The licence and that Skykeep isn't Apple's: what the app must say, not an explanation.
          Text(
            stringResource(R.string.main_about_body), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(start = Space.x4, end = Space.x4, bottom = 14.dp),
          )
        }
        row {
          ListRow(stringResource(R.string.main_source_code), chevron = true, onClick = {
            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://github.com/YashwanthKamireddi/Skykeep")))
          })
        }
        row { ListRow(stringResource(R.string.licences_title), chevron = true, onClick = { nav.push(Key.Licences) }) }
      }
    }
  }
}
