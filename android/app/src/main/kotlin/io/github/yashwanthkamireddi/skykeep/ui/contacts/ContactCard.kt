package io.github.yashwanthkamireddi.skykeep.ui.contacts

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.net.Uri
import android.provider.ContactsContract.CommonDataKinds.Email
import android.provider.ContactsContract.CommonDataKinds.Phone
import android.provider.ContactsContract.CommonDataKinds.StructuredPostal
import android.provider.ContactsContract.CommonDataKinds.Website
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.FileProvider
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.calendar.pattern
import io.github.yashwanthkamireddi.skykeep.ui.kit.BarButton
import io.github.yashwanthkamireddi.skykeep.ui.kit.BarText
import io.github.yashwanthkamireddi.skykeep.ui.kit.InsetGroup
import io.github.yashwanthkamireddi.skykeep.ui.kit.ListRow
import io.github.yashwanthkamireddi.skykeep.ui.kit.Loading
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalBottomBar
import io.github.yashwanthkamireddi.skykeep.ui.kit.PushedTopBar
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import java.io.File
import java.time.LocalDate
import java.time.MonthDay
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The kinds of field a card lists, with Android's types offered for each (their words are Android's own). */
internal enum class Kind(val types: List<Int>) {
  Phone(listOf(android.provider.ContactsContract.CommonDataKinds.Phone.TYPE_MOBILE, android.provider.ContactsContract.CommonDataKinds.Phone.TYPE_HOME, android.provider.ContactsContract.CommonDataKinds.Phone.TYPE_WORK, android.provider.ContactsContract.CommonDataKinds.Phone.TYPE_MAIN, android.provider.ContactsContract.CommonDataKinds.Phone.TYPE_OTHER)),
  Email(listOf(android.provider.ContactsContract.CommonDataKinds.Email.TYPE_HOME, android.provider.ContactsContract.CommonDataKinds.Email.TYPE_WORK, android.provider.ContactsContract.CommonDataKinds.Email.TYPE_OTHER)),
  Url(listOf(Website.TYPE_HOMEPAGE, Website.TYPE_HOME, Website.TYPE_WORK, Website.TYPE_OTHER)),
  Address(listOf(StructuredPostal.TYPE_HOME, StructuredPostal.TYPE_WORK, StructuredPostal.TYPE_OTHER)),
}

/** A field's label in the phone's language: Android's word for its type, or its own label. */
internal fun labelOf(context: Context, kind: Kind, type: Int, label: String?): String {
  val r = context.resources
  return when (kind) {
    Kind.Phone -> Phone.getTypeLabel(r, type, label)
    Kind.Email -> Email.getTypeLabel(r, type, label)
    Kind.Address -> StructuredPostal.getTypeLabel(r, type, label)
    Kind.Url -> when (type) {
      Website.TYPE_HOMEPAGE -> context.getString(R.string.contacts_homepage)
      Website.TYPE_HOME -> Email.getTypeLabel(r, Email.TYPE_HOME, null)
      Website.TYPE_WORK -> Email.getTypeLabel(r, Email.TYPE_WORK, null)
      Website.TYPE_OTHER -> Email.getTypeLabel(r, Email.TYPE_OTHER, null)
      else -> label ?: context.getString(R.string.contacts_url)
    }
  }.toString().lowercase(context.resources.configuration.locales[0])
}

/**
 * A card's web address, as the web only: whoever made the card chose it, and any other kind
 * opens whatever app claims it (a `file:` one stopped the app). Null for one that isn't.
 */
internal fun webAddress(value: String): Uri? {
  val v = value.trim()
  val uri = Uri.parse(if ("://" in v) v else "https://$v")
  return uri.takeIf { it.scheme?.lowercase() in setOf("http", "https") && !it.host.isNullOrEmpty() }
}

/** Opens [intent] if an app here can; nothing otherwise. */
private fun launch(context: Context, intent: Intent) {
  try { context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) } catch (_: ActivityNotFoundException) {}
}

/** The number in the dialler, ready to call. */
internal fun call(context: Context, number: String) = launch(context, Intent(Intent.ACTION_DIAL, Uri.fromParts("tel", number, null)))

/** A message to the number, in the phone's messages app. */
internal fun message(context: Context, number: String) = launch(context, Intent(Intent.ACTION_SENDTO, Uri.fromParts("smsto", number, null)))

/** An email to the address. */
internal fun mail(context: Context, address: String) = launch(context, Intent(Intent.ACTION_SENDTO, Uri.fromParts("mailto", address, null)))

/** "25 December 1990", or "25 December" for a birthday kept without its year. */
@Composable
internal fun birthdayText(day: String): String {
  val locale = LocalConfiguration.current.locales[0]
  return runCatching { LocalDate.parse(day).format(pattern("yMMMMd", locale)) }.getOrNull()
    ?: runCatching { MonthDay.parse(day).atYear(2000).format(pattern("MMMMd", locale)) }.getOrNull()
    ?: day
}

/**
 * One of the card's actions under its name (message, call, mail): a tinted tile, dimmed with
 * nothing to do. With more than one number or address it asks which, as iPhone's does.
 */
@Composable
private fun ActionTile(icon: Int, label: String, choices: List<Pair<String, String>>, modifier: Modifier, onPick: (String) -> Unit) {
  var asking by remember { mutableStateOf(false) }
  val enabled = choices.isNotEmpty()
  Box(modifier) {
    Column(
      Modifier.fillMaxWidth().clip(MaterialTheme.shapes.medium).background(MaterialTheme.colorScheme.surfaceContainer)
        .clickable(enabled = enabled, role = Role.Button) { if (choices.size > 1) asking = true else onPick(choices[0].second) }.padding(vertical = Space.x3, horizontal = Space.x1),
      horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Space.x1),
    ) {
      val tint = if (enabled) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f)
      Icon(painterResource(icon), contentDescription = null, tint = tint, modifier = Modifier.size(Marks.icon))
      // The word shrinks to its tile at the largest text rather than being cut.
      Text(label, style = MaterialTheme.typography.labelMedium, color = tint, maxLines = 1, autoSize = TextAutoSize.StepBased(minFontSize = 9.sp, maxFontSize = MaterialTheme.typography.labelMedium.fontSize))
    }
    DropdownMenu(expanded = asking, onDismissRequest = { asking = false }, shape = MaterialTheme.shapes.medium) {
      for ((name, value) in choices) DropdownMenuItem(
        text = {
          Column {
            Text(name, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(value, style = MaterialTheme.typography.bodyLarge)
          }
        },
        onClick = { asking = false; onPick(value) },
      )
    }
  }
}

/**
 * A labelled value of the card (a number, an address): the label small over it, the value in the
 * accent where a tap does something. Held, it is copied (Android itself says so). [side] is a
 * second thing to do with it, at the row's end.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ValueRow(label: String, value: String, onClick: (() -> Unit)? = null, side: (@Composable () -> Unit)? = null) {
  val scope = rememberCoroutineScope()
  val clipboard = LocalClipboard.current
  Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
    Column(
      Modifier.weight(1f)
        .combinedClickable(
          onLongClickLabel = stringResource(R.string.action_copy),
          onLongClick = { scope.launch { clipboard.setClipEntry(ClipEntry(ClipData.newPlainText(label, value))) } },
          onClick = onClick ?: {},
        )
        .heightIn(min = Space.row).padding(horizontal = Space.x4, vertical = 10.dp),
    ) {
      Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
      Text(value, style = MaterialTheme.typography.bodyLarge, color = if (onClick != null) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface)
    }
    side?.invoke()
  }
}

/** Where the postcode comes after the town ("Bengaluru, Karnataka 560001"), rather than before it ("10115 Berlin"). */
private val POSTCODE_LAST = setOf("US", "CA", "AU", "GB", "IE", "IN", "NZ", "SG", "ZA", "ID", "TW")

/** A postal address as one block, its parts in the order envelopes here write them. */
internal fun addressText(a: CardAddress, country: String): String {
  fun line(sep: String, vararg p: String) = p.map { it.trim() }.filter { it.isNotEmpty() }.joinToString(sep)
  val town = if (country in POSTCODE_LAST) listOf(line(" ", line(", ", a.city, a.region), a.postcode)) else listOf(line(" ", a.postcode, a.city), a.region)
  return (listOf(a.street) + town + a.country).map { it.trim() }.filter { it.isNotEmpty() }.joinToString("\n")
}

/** The card handed to another app as a vCard file, its picture with it. */
private suspend fun share(context: Context, source: ContactsSource, c: CardData) {
  val name = fullName(c).ifEmpty { c.company }.ifEmpty { "Contact" }
  val file = withContext(Dispatchers.IO) {
    // One at a time in the cache's share/ folder: the last one shared goes with the next.
    val folder = File(context.cacheDir, "share/contact").apply { deleteRecursively(); mkdirs() }
    File(folder, "${name.replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), " ").trim().take(80)}.vcf")
      .apply { writeText(vCard(c, c.rawId?.let { runCatching { source.photo(it) }.getOrNull() }?.let(::cardPicture))) }
  }
  val uri = FileProvider.getUriForFile(context, "${context.packageName}.share", file)
  val send = Intent(Intent.ACTION_SEND).setType("text/x-vcard").putExtra(Intent.EXTRA_STREAM, uri)
    // The share sheet itself may read it too, for its preview.
    .apply { clipData = ClipData.newRawUri(name, uri) }.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
  launch(context, Intent.createChooser(send, name))
}

/** The card's picture at its full size, read off the main thread; null while it is, or without one. */
@Composable
internal fun rememberPicture(source: ContactsSource, rawId: Long?, generation: Int): ImageBitmap? {
  val picture by produceState<ImageBitmap?>(null, rawId, generation) {
    val id = rawId ?: return@produceState
    value = withContext(Dispatchers.IO) { runCatching { source.photo(id)?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() } }.getOrNull() }
  }
  return picture
}

/**
 * A card, as iPhone's Contacts shows one: the picture (or monogram), name and work; message, call
 * and mail; each number, address and link, the birthday, notes and lists, a tap on each doing what
 * it says and holding one copying it; Share Contact. Edit opens its editor. The name goes up into
 * the bar once it has scrolled away.
 */
@Composable
internal fun ContactCard(source: ContactsSource, key: Key.Contact, nav: Nav) {
  val generation = rememberGeneration(source, true)
  var card by remember { mutableStateOf<CardData?>(null) }
  LaunchedEffect(generation, key.rawId) {
    val got = withContext(Dispatchers.IO) { runCatching { source.card(key.rawId) } }
    // Gone (deleted here, in another app, or from iCloud): back to everyone.
    if (got.isSuccess && got.getOrNull() == null) nav.back() else got.getOrNull()?.let { card = it }
  }
  val picture = rememberPicture(source, key.rawId, generation)
  val scroll = rememberScrollState()
  var headFoot by remember { mutableIntStateOf(Int.MAX_VALUE) }
  val passed by remember { derivedStateOf { scroll.value > headFoot } }
  val c = card
  val name = c?.let { k -> fullName(k).ifEmpty { k.company.ifBlank { stringResource(R.string.contacts_no_name) } } }.orEmpty()
  Scaffold(
    topBar = {
      PushedTopBar(if (passed) name else "", onBack = nav::back) {
        if (c != null) BarText(stringResource(R.string.action_edit), { nav.push(Key.ContactEdit(key.rawId)) })
      }
    },
    containerColor = Color.Transparent,
    contentWindowInsets = WindowInsets(0),
  ) { inner ->
    if (c == null) { Box(Modifier.padding(inner)) { Loading() }; return@Scaffold }
    Column(
      Modifier.fillMaxSize().padding(inner).verticalScroll(scroll).padding(bottom = LocalBottomBar.current + Space.x8),
      verticalArrangement = Arrangement.spacedBy(Space.x3),
    ) {
      Column(
        Modifier.fillMaxWidth().padding(top = Space.x2, bottom = Space.x2, start = Space.x6, end = Space.x6).onSizeChanged { headFoot = it.height },
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Space.x3),
      ) {
        Avatar(picture, initials(c.first, c.last, c.company), 112.dp)
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
          Text(name, style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center, modifier = Modifier.semantics { heading() })
          val work = listOf(listOf(c.jobTitle, c.department).filter { it.isNotBlank() }.joinToString(" · "), if (fullName(c).isEmpty()) "" else c.company).filter { it.isNotBlank() }
          for (w in work) Text(w, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        }
      }
      CardView(source, c)
    }
  }
}

/** The card as it reads: its actions, then each kind of detail in its own group. */
@Composable
private fun CardView(source: ContactsSource, c: CardData) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  val country = LocalConfiguration.current.locales[0].country
  // The mobile first, as the one a message goes to.
  val numbers = c.phones.filter { it.value.isNotBlank() }.sortedBy { it.type != Phone.TYPE_MOBILE }.map { labelOf(context, Kind.Phone, it.type, it.label) to it.value }
  val mails = c.emails.filter { it.value.isNotBlank() }.map { labelOf(context, Kind.Email, it.type, it.label) to it.value }
  Row(Modifier.fillMaxWidth().padding(horizontal = Space.page), horizontalArrangement = Arrangement.spacedBy(Space.x2)) {
    ActionTile(R.drawable.ic_message, stringResource(R.string.contacts_message), numbers, Modifier.weight(1f)) { message(context, it) }
    ActionTile(R.drawable.ic_phone, stringResource(R.string.contacts_call), numbers, Modifier.weight(1f)) { call(context, it) }
    ActionTile(R.drawable.ic_mail, stringResource(R.string.contacts_mail), mails, Modifier.weight(1f)) { mail(context, it) }
  }
  if (c.phones.isNotEmpty()) InsetGroup {
    for (p in c.phones) row {
      ValueRow(labelOf(context, Kind.Phone, p.type, p.label), p.value, { call(context, p.value) }) {
        BarButton(R.drawable.ic_message, stringResource(R.string.contacts_message), { message(context, p.value) }, tint = MaterialTheme.colorScheme.primary)
      }
    }
  }
  if (c.emails.isNotEmpty()) InsetGroup {
    for (e in c.emails) row { ValueRow(labelOf(context, Kind.Email, e.type, e.label), e.value, { mail(context, e.value) }) }
  }
  if (c.urls.isNotEmpty()) InsetGroup {
    for (u in c.urls) row {
      val web = webAddress(u.value)
      ValueRow(labelOf(context, Kind.Url, u.type, u.label), u.value, web?.let { { launch(context, Intent(Intent.ACTION_VIEW, it)) } })
    }
  }
  if (c.addresses.isNotEmpty()) InsetGroup {
    for (a in c.addresses) row {
      val text = addressText(a, country)
      ValueRow(labelOf(context, Kind.Address, a.type, a.label), text, { launch(context, Intent(Intent.ACTION_VIEW, Uri.parse("geo:0,0?q=${Uri.encode(text.replace('\n', ' '))}"))) })
    }
  }
  if (c.birthday != null || c.nickname.isNotBlank()) InsetGroup {
    c.birthday?.let { b -> row { ValueRow(stringResource(R.string.contacts_birthday), birthdayText(b)) } }
    if (c.nickname.isNotBlank()) row { ValueRow(stringResource(R.string.contacts_nickname), c.nickname) }
  }
  if (c.notes.isNotBlank()) InsetGroup { row { ValueRow(stringResource(R.string.app_notes), c.notes) } }
  if (c.groups.isNotEmpty()) InsetGroup { row { ValueRow(stringResource(R.string.contacts_lists), c.groups.joinToString(", ") { it.title }) } }
  InsetGroup { row { ListRow(stringResource(R.string.contacts_share), titleColor = MaterialTheme.colorScheme.primary, onClick = { scope.launch { runCatching { share(context, source, c) } } }) } }
}
