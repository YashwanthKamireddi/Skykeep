package io.github.yashwanthkamireddi.skykeep.ui.drive

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.kit.BarButton
import io.github.yashwanthkamireddi.skykeep.ui.kit.ListRow
import io.github.yashwanthkamireddi.skykeep.ui.kit.Loading
import io.github.yashwanthkamireddi.skykeep.ui.kit.SkySheet
import io.github.yashwanthkamireddi.skykeep.ui.kit.contentItems
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.DItem

/**
 * Where to move an item, as the Files app's Move asks: iCloud Drive's folders, gone down into one
 * at a time, and Move into the one shown. The item itself, and the folder it is in already, are
 * not places to move it to.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
internal fun MoveSheet(engine: AccountInterface, item: DItem, onDismiss: () -> Unit, onMove: (String) -> Unit) {
  val top = remember { engine.driveRoot() }
  val driveName = stringResource(R.string.icloud_drive)
  var path by remember { mutableStateOf(listOf(top to driveName)) }
  val (here, name) = path.last()
  val folders by produceState<List<DItem>?>(null, here) {
    value = null
    value = withContext(Dispatchers.IO) {
      val kept = runCatching { engine.driveChildren(here, false) }.getOrDefault(emptyList())
      kept.ifEmpty { runCatching { engine.driveChildren(here, true) }.getOrDefault(emptyList()) }
    }.filter { it.folder && it.id != item.id }.sortedBy { it.name.lowercase() }
  }
  SkySheet(onDismissRequest = onDismiss) {
    Row(Modifier.fillMaxWidth().padding(horizontal = Space.x2), verticalAlignment = Alignment.CenterVertically) {
      if (path.size > 1) BarButton(R.drawable.ic_back, stringResource(R.string.action_back), { path = path.dropLast(1) })
      Text(
        name, style = androidx.compose.material3.MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis,
        modifier = Modifier.weight(1f).padding(horizontal = Space.x3),
      )
      TextButton(onClick = { onMove(here) }, enabled = here != item.parentId) { Text(stringResource(R.string.drive_move)) }
    }
    LazyColumn(Modifier.fillMaxWidth().heightIn(min = 240.dp, max = 520.dp)) {
      val list = folders
      if (list == null) item { Loading() }
      else contentItems(list, key = { it.id }, inset = 62.dp, modifier = Modifier.padding(horizontal = Space.page)) { f ->
        ListRow(f.name, leading = { DriveMark(f, 34.dp, 20.dp) }, chevron = true, onClick = { path = path + (f.id to f.name) })
      }
      item { androidx.compose.foundation.layout.Spacer(Modifier.padding(bottom = Space.x6)) }
    }
  }
}
