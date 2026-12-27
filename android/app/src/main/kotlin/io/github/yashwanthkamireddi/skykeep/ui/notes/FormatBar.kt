package io.github.yashwanthkamireddi.skykeep.ui.notes

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import uniffi.quince_mobile.NMark

/**
 * The bar above the keyboard while a note is typed in, as Notes has it on iPhone: Aa and the
 * checklist button. Aa opens Notes' format panel over it, the keyboard staying up: the
 * paragraph styles (each drawn in its own type), B / I / U / S, the three lists, and outdent and
 * indent. Every control shows the formatting where the cursor is, and none takes the cursor
 * out of the note, so a style is chosen and typing goes on.
 */
@Composable
internal fun FormatBar(
  at: FormatAt,
  open: Boolean,
  onOpen: (Boolean) -> Unit,
  onStyle: (Int?) -> Unit,
  onList: (Int) -> Unit,
  onChecklist: () -> Unit,
  onMark: (NMark) -> Unit,
  onIndent: (Int) -> Unit,
  modifier: Modifier = Modifier,
) {
  val scheme = MaterialTheme.colorScheme
  Surface(color = scheme.surfaceContainer, modifier = modifier.fillMaxWidth()) {
    Column {
      Box(Modifier.fillMaxWidth().height(0.5.dp).background(LocalExtras.current.separator))
      if (open) {
        val type = MaterialTheme.typography
        val styles = listOf(
          Triple(Para.TITLE, R.string.notes_style_title, type.titleMedium.copy(fontWeight = FontWeight.Bold)),
          Triple(Para.HEADING, R.string.notes_style_heading, type.titleSmall.copy(fontWeight = FontWeight.Bold)),
          Triple(Para.SUBHEADING, R.string.notes_style_subheading, type.labelLarge.copy(fontWeight = FontWeight.SemiBold)),
          Triple(null, R.string.notes_style_body, type.bodyMedium),
          Triple(Para.MONO, R.string.notes_style_mono, type.bodyMedium.copy(fontFamily = FontFamily.Monospace)),
        )
        Row(
          Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = Space.x3).padding(top = Space.x3),
          horizontalArrangement = Arrangement.spacedBy(Space.x2),
        ) {
          for ((style, label, look) in styles) StyleChip(stringResource(label), look, selected = at.style == style) { onStyle(style) }
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = Space.x3).padding(top = Space.x2)) {
          Segments(Modifier.weight(1f)) {
            val base = MaterialTheme.typography.titleMedium
            MarkCell(stringResource(R.string.notes_bold), at.bold, { onMark(NMark.BOLD) }) { Glyph("B", base.copy(fontWeight = FontWeight.Bold)) }
            MarkCell(stringResource(R.string.notes_italic), at.italic, { onMark(NMark.ITALIC) }) { Glyph("I", base.copy(fontStyle = FontStyle.Italic, fontFamily = FontFamily.Serif)) }
            MarkCell(stringResource(R.string.notes_underline), at.underline, { onMark(NMark.UNDERLINE) }) { Glyph("U", base.copy(textDecoration = TextDecoration.Underline)) }
            MarkCell(stringResource(R.string.notes_strikethrough), at.strike, { onMark(NMark.STRIKE) }) { Glyph("S", base.copy(textDecoration = TextDecoration.LineThrough)) }
          }
        }
        Row(
          Modifier.fillMaxWidth().padding(horizontal = Space.x3).padding(top = Space.x2, bottom = Space.x1),
          horizontalArrangement = Arrangement.spacedBy(Space.x2),
        ) {
          Segments(Modifier.weight(3f)) {
            for ((style, icon, label) in listOf(
              Triple(Para.BULLET, R.drawable.ic_list, R.string.notes_list_bulleted),
              Triple(Para.DASH, R.drawable.ic_list_dash, R.string.notes_list_dashed),
              Triple(Para.NUMBER, R.drawable.ic_list_ordered, R.string.notes_list_numbered),
            )) MarkCell(stringResource(label), at.style == style, { onList(style) }) { CellIcon(icon) }
          }
          Segments(Modifier.weight(2f)) {
            ActionCell(stringResource(R.string.notes_outdent), enabled = at.indent > 0, { onIndent(-1) }) { CellIcon(R.drawable.ic_outdent) }
            ActionCell(stringResource(R.string.notes_indent), enabled = at.indent < Para.MAX_INDENT, { onIndent(1) }) { CellIcon(R.drawable.ic_indent) }
          }
        }
      }
      Row(Modifier.fillMaxWidth().height(Space.touch).padding(horizontal = Space.x2), verticalAlignment = Alignment.CenterVertically) {
        ToolButton(stringResource(R.string.notes_format), open, { onOpen(!open) }) {
          Text("Aa", style = MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.SemiBold))
        }
        ToolButton(stringResource(R.string.notes_checklist), at.style == Para.CHECK, onChecklist) { CellIcon(R.drawable.ic_list_checks) }
      }
    }
  }
}

/** A control that never takes focus: the cursor stays in the note while it is used. */
private fun Modifier.keepsCursor() = focusProperties { canFocus = false }

/** One of the two buttons on the bar itself, tinted while what it names is on. */
@Composable
private fun ToolButton(label: String, on: Boolean, onClick: () -> Unit, content: @Composable () -> Unit) {
  val scheme = MaterialTheme.colorScheme
  Box(
    Modifier.size(Space.touch).padding(Space.x1).clip(CircleShape)
      .background(if (on) scheme.primaryContainer else Color.Transparent)
      .keepsCursor()
      .toggleable(on, role = Role.Checkbox, onValueChange = { onClick() })
      .semantics { contentDescription = label },
    contentAlignment = Alignment.Center,
  ) { Tinted(on, content) }
}

/** A paragraph style, named in its own type, the current one filled. */
@Composable
private fun StyleChip(label: String, look: TextStyle, selected: Boolean, onClick: () -> Unit) {
  val scheme = MaterialTheme.colorScheme
  Box(
    Modifier.height(40.dp).clip(RoundedCornerShape(10.dp))
      .background(if (selected) scheme.primaryContainer else scheme.surfaceContainerHighest)
      .keepsCursor()
      .selectable(selected, role = Role.RadioButton, onClick = onClick)
      .padding(horizontal = Space.x3),
    contentAlignment = Alignment.Center,
  ) {
    Text(label, style = look, color = if (selected) scheme.onPrimaryContainer else scheme.onSurface, maxLines = 1)
  }
}

/** Cells side by side in one rounded group, as Notes groups B I U S and the lists. */
@Composable
private fun Segments(modifier: Modifier, content: @Composable RowScope.() -> Unit) {
  Row(
    modifier.height(44.dp).clip(RoundedCornerShape(10.dp)).background(MaterialTheme.colorScheme.surfaceContainerHighest),
    horizontalArrangement = Arrangement.spacedBy(Space.segment),
    content = content,
  )
}

/** A cell that is on or off: a mark, a list. */
@Composable
private fun RowScope.MarkCell(label: String, on: Boolean, onClick: () -> Unit, content: @Composable () -> Unit) {
  Box(
    Modifier.weight(1f).height(44.dp)
      .background(if (on) MaterialTheme.colorScheme.primaryContainer else Color.Transparent)
      .keepsCursor()
      .toggleable(on, role = Role.Checkbox, onValueChange = { onClick() })
      .semantics { contentDescription = label },
    contentAlignment = Alignment.Center,
  ) { Tinted(on, content) }
}

/** A cell that acts once: outdent, indent. */
@Composable
private fun RowScope.ActionCell(label: String, enabled: Boolean, onClick: () -> Unit, content: @Composable () -> Unit) {
  Box(
    Modifier.weight(1f).height(44.dp).keepsCursor()
      .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
      .semantics { contentDescription = label }
      .alpha(if (enabled) 1f else 0.38f),
    contentAlignment = Alignment.Center,
  ) { Tinted(false, content) }
}

@Composable
private fun Tinted(on: Boolean, content: @Composable () -> Unit) {
  val scheme = MaterialTheme.colorScheme
  androidx.compose.runtime.CompositionLocalProvider(
    androidx.compose.material3.LocalContentColor provides if (on) scheme.onPrimaryContainer else scheme.onSurface,
    content = content,
  )
}

@Composable
private fun Glyph(text: String, style: TextStyle) {
  Text(text, style = style, color = androidx.compose.material3.LocalContentColor.current, modifier = Modifier.width(Marks.icon), textAlign = androidx.compose.ui.text.style.TextAlign.Center)
}

@Composable
private fun CellIcon(icon: Int) {
  Icon(painterResource(icon), contentDescription = null, modifier = Modifier.size(22.dp))
}
