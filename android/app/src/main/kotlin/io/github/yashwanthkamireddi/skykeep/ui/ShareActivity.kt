package io.github.yashwanthkamireddi.skykeep.ui

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.ZeroCornerSize
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.Engine
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.SendToIphone
import io.github.yashwanthkamireddi.skykeep.ui.kit.PrimaryButton
import io.github.yashwanthkamireddi.skykeep.ui.theme.SkykeepTheme
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Send to iPhone from any app's Share sheet: a sheet naming what was shared and where it will
 * appear, and nothing sent until the person taps Send (any app can open this screen, so none
 * can push files into someone's iCloud on its own). Then the files are copied while this app
 * may read them and handed to [SendToIphone]. Signed out, it says so instead; nothing is sent.
 */
class ShareActivity : ComponentActivity() {
  /** What was shared: one item or several. */
  private fun shared(intent: Intent): List<Uri> = when (intent.action) {
    Intent.ACTION_SEND -> listOfNotNull(
      if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
      else @Suppress("DEPRECATION") intent.getParcelableExtra(Intent.EXTRA_STREAM),
    )
    Intent.ACTION_SEND_MULTIPLE ->
      (if (Build.VERSION.SDK_INT >= 33) intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
      else @Suppress("DEPRECATION") intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM)).orEmpty()
    else -> emptyList()
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val uris = shared(intent).filter { it.scheme == android.content.ContentResolver.SCHEME_CONTENT }
    setContent {
      SkykeepTheme {
        var stage by remember { mutableStateOf("checking") }
        var n by remember { mutableStateOf(0) }
        var names by remember { mutableStateOf<List<String>>(emptyList()) }
        var go by remember { mutableStateOf(false) }
        LaunchedEffect(Unit) {
          stage = withContext(Dispatchers.IO) {
            if (!Engine.account(applicationContext).hasSession()) return@withContext "signedOut"
            if (uris.isEmpty()) return@withContext "nothing"
            names = uris.take(3).map { SendToIphone.nameOf(applicationContext, it, intent.type) }
            "ask"
          }
        }
        LaunchedEffect(go) {
          if (!go) return@LaunchedEffect
          stage = "copying"
          stage = withContext(Dispatchers.IO) {
            val tag = Engine.account(applicationContext).accountTag() ?: return@withContext "signedOut"
            val batch = SendToIphone.stage(applicationContext, uris, upload = false, type = intent.type)?.batch ?: return@withContext "nothing"
            n = SendToIphone.items(batch).size
            SendToIphone.start(applicationContext, batch, tag)
            "sending"
          }
        }
        // A scrim over the sharing app; the sheet at the bottom.
        Box(
          Modifier.fillMaxSize().background(MaterialTheme.colorScheme.scrim.copy(alpha = 0.32f))
            .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) { finish() },
          contentAlignment = Alignment.BottomCenter,
        ) {
          Surface(
            shape = MaterialTheme.shapes.extraLarge.copy(bottomStart = ZeroCornerSize, bottomEnd = ZeroCornerSize),
            color = MaterialTheme.colorScheme.background,
            modifier = Modifier.fillMaxWidth().clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) {},
          ) {
            Column(Modifier.navigationBarsPadding().padding(horizontal = 24.dp).padding(top = 10.dp, bottom = 20.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
              // The sheet's grabber, as every sheet on the phone has one.
              Box(Modifier.align(Alignment.CenterHorizontally).size(width = 36.dp, height = 5.dp).background(MaterialTheme.colorScheme.outlineVariant, CircleShape))
              Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Image(painterResource(R.drawable.app_send), contentDescription = null, modifier = Modifier.size(52.dp))
                Text(stringResource(R.string.send_to_iphone), style = MaterialTheme.typography.titleLarge)
              }
              when (stage) {
                "ask" -> {
                  val more = uris.size - names.size
                  val listed = names.joinToString(stringResource(R.string.share_list_separator))
                  Text(
                    if (more > 0) pluralStringResource(R.plurals.share_names_and_more, more, listed, more) else listed,
                    style = MaterialTheme.typography.bodyLarge, maxLines = 3,
                    overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                  )
                  Text(
                    stringResource(R.string.share_where, SendToIphone.folderName()),
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                  )
                  PrimaryButton(if (uris.size == 1) stringResource(R.string.share_send) else pluralStringResource(R.plurals.share_send_items, uris.size, uris.size), { go = true })
                  androidx.compose.material3.TextButton(onClick = { finish() }, modifier = Modifier.fillMaxWidth()) { Text(stringResource(R.string.action_cancel), style = MaterialTheme.typography.labelLarge) }
                }
                "checking", "copying" -> Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                  CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                  Text(stringResource(R.string.share_getting_ready), style = MaterialTheme.typography.bodyLarge)
                }
                "sending" -> Text(
                  pluralStringResource(R.plurals.share_sending, n, n, SendToIphone.folderName()),
                  style = MaterialTheme.typography.bodyLarge,
                )
                "signedOut" -> Text(stringResource(R.string.share_signed_out), style = MaterialTheme.typography.bodyLarge)
                else -> Text(stringResource(R.string.share_nothing), style = MaterialTheme.typography.bodyLarge)
              }
              if (stage !in setOf("checking", "ask", "copying")) PrimaryButton(stringResource(R.string.action_done), { finish() })
            }
          }
        }
      }
    }
  }
}
