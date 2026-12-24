package io.github.yashwanthkamireddi.skykeep.ui.photos

import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.kit.SelectionToolbar
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks

/** What a selection can do: Share, Favorite, Hide (Show), Delete; Recover in Recently Deleted; Share alone in a shared album. */
@Composable
internal fun SelectionActions(key: String, n: Int, readOnly: Boolean, modifier: Modifier, onShare: () -> Unit, onFavorite: () -> Unit, onHide: () -> Unit, onDelete: () -> Unit, onRecover: () -> Unit) {
  SelectionToolbar(modifier) {
    if (readOnly) {
      // A shared album's photos are shared from here, never changed.
      Action(R.drawable.ic_share, stringResource(R.string.action_share), onShare)
    } else if (key == "deleted") {
      TextButton(onClick = onRecover) { Text(stringResource(R.string.photos_recover)) }
      TextButton(onClick = onDelete) {
        Text(if (n == 1) stringResource(R.string.photos_delete_now) else pluralStringResource(R.plurals.photos_delete_n_now, n, n), color = MaterialTheme.colorScheme.error)
      }
    } else {
      Action(R.drawable.ic_share, stringResource(R.string.action_share), onShare)
      Action(R.drawable.ic_heart, stringResource(R.string.photos_favorite), onFavorite)
      Action(R.drawable.ic_eye_off, stringResource(if (key == "hidden") R.string.photos_show else R.string.photos_hide), onHide)
      Action(R.drawable.ic_trash, stringResource(R.string.action_delete), onDelete, MaterialTheme.colorScheme.error)
    }
  }
}

@Composable
private fun Action(icon: Int, label: String, onClick: () -> Unit, tint: androidx.compose.ui.graphics.Color = MaterialTheme.colorScheme.onSurface) {
  IconButton(onClick = onClick) { Icon(painterResource(icon), contentDescription = label, tint = tint, modifier = Modifier.size(Marks.icon)) }
}
