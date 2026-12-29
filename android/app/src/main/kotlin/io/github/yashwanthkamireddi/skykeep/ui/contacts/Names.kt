package io.github.yashwanthkamireddi.skykeep.ui.contacts

import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import io.github.yashwanthkamireddi.skykeep.R
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private val CJK = Regex("^[\\p{IsHan}\\p{IsHiragana}\\p{IsKatakana}\\p{IsHangul}ー々〆・]+$")

/** Whether a name is written family name first with nothing between: wholly in Chinese, Japanese or Korean script. */
internal fun familyFirst(vararg parts: String?): Boolean =
  parts.mapNotNull { it?.trim()?.ifEmpty { null } }.let { named -> named.isNotEmpty() && named.all { CJK.matches(it) } }

/** A person's name in the order its own language writes it, as the desktop's (names.ts) and Apple's Contacts do. */
internal fun personName(first: String?, middle: String?, last: String?): String {
  val parts = listOf(first, middle, last).map { it?.trim().orEmpty() }
  return if (familyFirst(first, middle, last)) parts.reversed().joinToString("") else parts.filter { it.isNotEmpty() }.joinToString(" ")
}

/** A card's name in full, with its prefix and suffix; empty for one named by its company alone. */
internal fun fullName(c: CardData): String =
  listOf(c.prefix.trim(), personName(c.first, c.middle, c.last), c.suffix.trim()).filter { it.isNotEmpty() }.joinToString(" ")

/** Its first character as read (a letter with its accents, an emoji whole). */
private fun firstLetter(s: String): String = s.substring(0, s.offsetByCodePoints(0, 1)).uppercase()

/**
 * The letters that stand for a card with no picture, as Apple's monogram: the first and last
 * name's; a name written family first by its family name; a company by its own.
 */
internal fun initials(first: String?, last: String?, company: String?): String {
  val f = first?.trim().orEmpty(); val l = last?.trim().orEmpty()
  if (familyFirst(f, l)) return l.ifEmpty { f }.let(::firstLetter)
  val from = listOf(f, l).filter { it.isNotEmpty() }.ifEmpty { listOf(company?.trim().orEmpty()).filter { it.isNotEmpty() } }
  return from.joinToString("", transform = ::firstLetter)
}

/** Apple's monogram disc, the desktop's --monogram: grey from light to dark, the same in light and dark. */
private val Monogram = Brush.verticalGradient(listOf(Color(0xFF8E8E93), Color(0xFF6E6E73)))

/** A person's picture, or their monogram: beside their name, so it says nothing of its own to TalkBack. */
@Composable
internal fun Avatar(picture: ImageBitmap?, letters: String, size: Dp, modifier: Modifier = Modifier) {
  if (picture != null) {
    Image(picture, contentDescription = null, contentScale = ContentScale.Crop, modifier = modifier.size(size).clip(CircleShape))
    return
  }
  Box(modifier.size(size).background(Monogram, CircleShape).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
    if (letters.isEmpty()) Icon(painterResource(R.drawable.tab_contacts_filled), contentDescription = null, tint = Color.White, modifier = Modifier.size(size * 0.6f))
    // Set to the disc, not to the person's text size: it is a mark, and grown it would leave the disc.
    else Text(letters, style = TextStyle(fontSize = with(LocalDensity.current) { (size * 0.4f).toSp() }, fontWeight = FontWeight.Medium), color = Color.White, maxLines = 1)
  }
}

/** The list's small pictures, kept while it scrolls; each by its row and version, so a new one is never drawn as the old. */
private val thumbs = LruCache<String, ImageBitmap>(300)

/** A person's small picture, read off the main thread the first time; null without one. */
@Composable
internal fun rememberThumb(source: ContactsSource, c: ContactSummary): ImageBitmap? {
  val key = c.photo ?: return null
  val picture by produceState(thumbs[key], key) {
    if (value != null) return@produceState
    value = withContext(Dispatchers.IO) {
      runCatching { source.thumb(c.rawId)?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() } }.getOrNull()
    }?.also { thumbs.put(key, it) }
  }
  return picture
}
