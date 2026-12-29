package io.github.yashwanthkamireddi.skykeep.ui.kit

import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space

/** The one primary action of a screen: a filled pill, full width, 52 high; a spinner while it works. */
@Composable
fun PrimaryButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true, busy: Boolean = false) {
  Button(
    onClick = onClick, enabled = enabled && !busy, shape = CircleShape,
    modifier = modifier.fillMaxWidth().height(Space.row),
    colors = ButtonDefaults.buttonColors(disabledContainerColor = LocalExtras.current.fill),
  ) {
    if (busy) CircularProgressIndicator(Modifier.size(Space.x5), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.primary)
    else Text(text, style = MaterialTheme.typography.labelLarge)
  }
}

/** A second action beside the primary one, or a banner's: the accent's tint, the accent's words, a pill. */
@Composable
fun SecondaryButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true, color: Color = MaterialTheme.colorScheme.primary) {
  Button(
    onClick = onClick, enabled = enabled, shape = CircleShape, modifier = modifier.heightIn(min = 44.dp),
    colors = ButtonDefaults.buttonColors(containerColor = color.copy(alpha = 0.12f), contentColor = color),
    contentPadding = PaddingValues(horizontal = 18.dp),
  ) { Text(text, style = MaterialTheme.typography.labelLarge) }
}

/** A value that opens a picker (a date, a time): the accent's words on its tint, a small chip. */
@Composable
fun Chip(text: String, onClick: () -> Unit) {
  val c = MaterialTheme.colorScheme.primary
  val typing = LocalFocusManager.current
  Box(
    Modifier.clip(MaterialTheme.shapes.small).background(c.copy(alpha = 0.12f)).clickable(role = Role.Button) { typing.clearFocus(); onClick() }
      .heightIn(min = 36.dp).padding(horizontal = Space.x3),
    contentAlignment = Alignment.Center,
  ) { Text(text, style = MaterialTheme.typography.labelLarge, color = c) }
}

/**
 * An in-app filter field (the desktop's search field): a quiet fill with the search mark, no
 * outline, 48 to touch, a clear button once something is typed. Named Search for TalkBack.
 */
@Composable
fun SearchField(
  value: String,
  onChange: (String) -> Unit,
  modifier: Modifier = Modifier,
  cursor: Color = MaterialTheme.colorScheme.primary,
  focus: FocusRequester? = null,
  onSearch: (() -> Unit)? = null,
) {
  val searchLabel = stringResource(R.string.action_search)
  Surface(color = LocalExtras.current.fill, shape = MaterialTheme.shapes.medium, modifier = modifier.fillMaxWidth()) {
    Row(Modifier.heightIn(min = Space.touch).padding(horizontal = Space.x3), verticalAlignment = Alignment.CenterVertically) {
      Icon(painterResource(R.drawable.ic_search), contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(18.dp))
      Spacer(Modifier.size(Space.x2))
      BasicTextField(
        value = value, onValueChange = onChange, singleLine = true,
        keyboardOptions = if (onSearch == null) androidx.compose.foundation.text.KeyboardOptions.Default else androidx.compose.foundation.text.KeyboardOptions(imeAction = androidx.compose.ui.text.input.ImeAction.Search),
        keyboardActions = androidx.compose.foundation.text.KeyboardActions(onSearch = { onSearch?.invoke() }),
        textStyle = MaterialTheme.typography.bodyLarge.copy(color = MaterialTheme.colorScheme.onSurface),
        cursorBrush = SolidColor(cursor),
        modifier = Modifier.weight(1f).semantics { contentDescription = searchLabel }.then(if (focus != null) Modifier.focusRequester(focus) else Modifier),
        decorationBox = { field ->
          if (value.isEmpty()) Text(searchLabel, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
          field()
        },
      )
      if (value.isNotEmpty()) {
        Icon(
          painterResource(R.drawable.ic_close), contentDescription = null,
          tint = MaterialTheme.colorScheme.onSurfaceVariant,
          modifier = Modifier.size(28.dp).clip(CircleShape).clickable { onChange("") }.padding(6.dp),
        )
      }
    }
  }
}

/**
 * A tab's one create action (New Note, New Reminder): Material's floating button at the bottom
 * end, above the floating bar (or the gesture bar where there is none), in the app's accent, its
 * one floating shadow. Named for TalkBack.
 */
@Composable
fun CreateFab(icon: Int, label: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
  val nav = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
  androidx.compose.material3.FloatingActionButton(
    onClick = onClick,
    modifier = modifier.padding(end = Space.x4, bottom = maxOf(LocalBottomBar.current, nav) + Space.x4),
    shape = MaterialTheme.shapes.large,
    containerColor = MaterialTheme.colorScheme.primaryContainer,
    contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
    elevation = androidx.compose.material3.FloatingActionButtonDefaults.elevation(
      defaultElevation = io.github.yashwanthkamireddi.skykeep.ui.theme.Elevation.floating,
      pressedElevation = io.github.yashwanthkamireddi.skykeep.ui.theme.Elevation.floating,
    ),
  ) {
    Icon(painterResource(icon), contentDescription = label, modifier = Modifier.size(io.github.yashwanthkamireddi.skykeep.ui.theme.Marks.icon))
  }
}

/** Room a list leaves at its foot for a [CreateFab] over its last rows. */
val FAB_SPACE = 72.dp
