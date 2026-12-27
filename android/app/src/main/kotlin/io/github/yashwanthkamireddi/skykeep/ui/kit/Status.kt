package io.github.yashwanthkamireddi.skykeep.ui.kit

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Motion
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.fading
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular

/**
 * How much a state asks of the person. [Calm]: nothing (Up to date, 12 notes). [Caution]: trouble
 * that passes or waits on them (Will try again, Waiting for approval, Offline), in amber. [Risk]:
 * data at risk or a change that didn't happen (Only on this phone, Not sent, Sign in again), in
 * red. Red is kept for risk so it is never seen often enough to be ignored.
 */
enum class Tone { Calm, Caution, Risk }

/** The colour a [Tone] is said in. */
@Composable
@ReadOnlyComposable
fun Tone.colour(): Color = when (this) {
  Tone.Calm -> MaterialTheme.colorScheme.onSurfaceVariant
  Tone.Caution -> LocalExtras.current.caution
  Tone.Risk -> MaterialTheme.colorScheme.error
}

/** The one small action a status line may end with, for the state it says ("Sync off" · Turn On). */
@Immutable
class StatusAction(val label: String, val onClick: () -> Unit)

/**
 * One line of live state under a title or in a row (a count, Syncing, Will try again): never an
 * explanation. An icon only when it asks something of the person, so the words never rely on the
 * colour alone. A change fades through, and TalkBack hears it politely, without interrupting.
 * [action], when the state has one, follows the words in the accent.
 */
@Composable
fun StatusLine(
  text: String,
  modifier: Modifier = Modifier,
  tone: Tone = Tone.Calm,
  icon: Int? = null,
  style: TextStyle = MaterialTheme.typography.bodyMedium,
  maxLines: Int = 2,
  action: StatusAction? = null,
) {
  val fade = fading(Motion.effectsSlow<Float>())
  AnimatedContent(
    targetState = Triple(text, tone, icon),
    transitionSpec = { fadeIn(fade) togetherWith fadeOut(fade) },
    modifier = modifier.semantics { liveRegion = LiveRegionMode.Polite },
    label = "status",
  ) { (said, t, mark) ->
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
      val glyph = mark ?: if (t != Tone.Calm) R.drawable.ic_warning else null
      glyph?.let { Icon(painterResource(it), contentDescription = null, tint = t.colour(), modifier = Modifier.size(14.dp)) }
      Text(said, style = style.tabular, color = t.colour(), maxLines = maxLines, overflow = TextOverflow.Ellipsis, modifier = if (action != null) Modifier.weight(1f, fill = false) else Modifier)
      action?.let { a ->
        Text(
          a.label, style = style, color = MaterialTheme.colorScheme.primary, maxLines = 1,
          modifier = Modifier.clip(CircleShape).clickable(role = Role.Button, onClick = a.onClick).padding(horizontal = 6.dp, vertical = 2.dp),
        )
      }
    }
  }
}

/** What went wrong reading or writing, said under the title: a [StatusLine] at [Tone.Risk]. */
@Composable
fun ProblemLine(text: String) {
  StatusLine(text, Modifier.padding(horizontal = Space.inset).padding(bottom = Space.x3), tone = Tone.Risk)
}

/**
 * Something the person should know or do now: a mark in a tinted disc, what happened and what is
 * safe in at most two lines' worth of words, and at most two actions. [tone] sets the mark and its
 * colour; a calm one is said in Skykeep's own blue with the info mark.
 */
@Composable
fun AttentionBanner(
  text: String,
  modifier: Modifier = Modifier,
  tone: Tone = Tone.Calm,
  icon: Int? = null,
  actions: @Composable () -> Unit = {},
) {
  val colours = MaterialTheme.colorScheme
  val tint = if (tone == Tone.Calm) colours.primary else tone.colour()
  val mark = icon ?: if (tone == Tone.Calm) R.drawable.ic_info else R.drawable.ic_warning
  Surface(color = colours.surfaceContainer, contentColor = colours.onSurface, shape = MaterialTheme.shapes.large, modifier = modifier.fillMaxWidth()) {
    Row(
      Modifier.padding(start = 14.dp, end = Space.x4, top = 14.dp, bottom = Space.x3),
      horizontalArrangement = Arrangement.spacedBy(Space.x3),
    ) {
      Box(Modifier.size(Space.x8).background(tint.copy(alpha = 0.13f), CircleShape), contentAlignment = Alignment.Center) {
        Icon(painterResource(mark), contentDescription = null, tint = tint, modifier = Modifier.size(18.dp))
      }
      Column(Modifier.padding(top = 5.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(text, style = MaterialTheme.typography.bodyMedium)
        Row(horizontalArrangement = Arrangement.spacedBy(Space.x2), verticalAlignment = Alignment.CenterVertically) { actions() }
      }
    }
  }
}

/** iCloud's storage meter (and any meter of how far along): a rounded track, the part filled, no stop mark. */
@Composable
fun StorageBar(fraction: Float, colour: Color) {
  val track = LocalExtras.current.fill
  Box(Modifier.fillMaxWidth().height(8.dp).clip(CircleShape).background(track)) {
    Box(Modifier.fillMaxWidth(fraction).height(8.dp).clip(CircleShape).background(colour))
  }
}
