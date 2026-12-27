package io.github.yashwanthkamireddi.skykeep.ui.contacts

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.net.Uri
import android.provider.ContactsContract.CommonDataKinds.Email
import android.provider.ContactsContract.CommonDataKinds.Phone
import android.provider.ContactsContract.CommonDataKinds.StructuredPostal
import android.provider.ContactsContract.CommonDataKinds.Website
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.calendar.DiscardDialog
import io.github.yashwanthkamireddi.skykeep.ui.calendar.FormField
import io.github.yashwanthkamireddi.skykeep.ui.calendar.pattern
import io.github.yashwanthkamireddi.skykeep.ui.kit.BarText
import io.github.yashwanthkamireddi.skykeep.ui.kit.Chip
import io.github.yashwanthkamireddi.skykeep.ui.kit.DayDialog
import io.github.yashwanthkamireddi.skykeep.ui.kit.GroupLabel
import io.github.yashwanthkamireddi.skykeep.ui.kit.InsetGroup
import io.github.yashwanthkamireddi.skykeep.ui.kit.Loading
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalBottomBar
import io.github.yashwanthkamireddi.skykeep.ui.kit.PushedTopBar
import io.github.yashwanthkamireddi.skykeep.ui.kit.RowDivider
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import java.time.LocalDate
import java.time.MonthDay
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The kinds of field a card lists, with Android's types offered for each (their words are Android's own). */
private enum class Kind(val types: List<Int>) {
  Phone(listOf(android.provider.ContactsContract.CommonDataKinds.Phone.TYPE_MOBILE, android.provider.ContactsContract.CommonDataKinds.Phone.TYPE_HOME, android.provider.ContactsContract.CommonDataKinds.Phone.TYPE_WORK, android.provider.ContactsContract.CommonDataKinds.Phone.TYPE_MAIN, android.provider.ContactsContract.CommonDataKinds.Phone.TYPE_OTHER)),
  Email(listOf(android.provider.ContactsContract.CommonDataKinds.Email.TYPE_HOME, android.provider.ContactsContract.CommonDataKinds.Email.TYPE_WORK, android.provider.ContactsContract.CommonDataKinds.Email.TYPE_OTHER)),
  Url(listOf(Website.TYPE_HOMEPAGE, Website.TYPE_HOME, Website.TYPE_WORK, Website.TYPE_OTHER)),
  Address(listOf(StructuredPostal.TYPE_HOME, StructuredPostal.TYPE_WORK, StructuredPostal.TYPE_OTHER)),
}

/** A field's label in the phone's language: Android's word for its type, or its own label. */
private fun labelOf(context: Context, kind: Kind, type: Int, label: String?): String {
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

/** "25 December 1990", or "25 December" for a birthday kept without its year. */
@Composable
private fun birthdayText(day: String): String {
  val locale = LocalConfiguration.current.locales[0]
  return runCatching { LocalDate.parse(day).format(pattern("yMMMMd", locale)) }.getOrNull()
    ?: runCatching { MonthDay.parse(day).atYear(2000).format(pattern("MMMMd", locale)) }.getOrNull()
    ?: day
}

/** Initials for a card with no picture, as iOS's monogram: first and last name's first letters. */
private fun initials(c: CardData): String {
  val parts = listOf(c.first, c.last).map { it.trim() }.filter { it.isNotEmpty() }
  val from = if (parts.isNotEmpty()) parts else listOf(c.company.trim()).filter { it.isNotEmpty() }
  return from.take(2).joinToString("") { it.take(1).uppercase() }
}

/** The card's picture, or its monogram on Contacts' grey. */
@Composable
private fun Avatar(picture: ImageBitmap?, card: CardData, size: Int) {
  if (picture != null) {
    Image(picture, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.size(size.dp).clip(CircleShape))
  } else {
    Box(Modifier.size(size.dp).background(LocalExtras.current.fill, CircleShape), contentAlignment = Alignment.Center) {
      val letters = initials(card)
      if (letters.isNotEmpty()) Text(letters, style = MaterialTheme.typography.headlineMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
      else Icon(painterResource(R.drawable.ic_person), contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size((size / 2).dp))
    }
  }
}

/** One of the card's actions under its name (message, call, mail): a tinted tile, dimmed with nothing to do. */
@Composable
private fun ActionTile(icon: Int, label: String, enabled: Boolean, modifier: Modifier, onClick: () -> Unit) {
  val c = MaterialTheme.colorScheme.primary
  Column(
    modifier.clip(MaterialTheme.shapes.medium).background(MaterialTheme.colorScheme.surfaceContainer)
      .clickable(enabled = enabled, role = Role.Button, onClick = onClick).padding(vertical = Space.x3),
    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Space.x1),
  ) {
    val tint = if (enabled) c else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f)
    Icon(painterResource(icon), contentDescription = null, tint = tint, modifier = Modifier.size(22.dp))
    Text(label, style = MaterialTheme.typography.labelMedium, color = tint, maxLines = 1)
  }
}

/** A labelled value of the card (a number, an address): the label small over it, the value in the accent where it does something. */
@Composable
private fun ValueRow(label: String, value: String, onClick: (() -> Unit)?) {
  Column(
    Modifier.fillMaxWidth().then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
      .semantics(mergeDescendants = true) {}.heightIn(min = Space.row).padding(horizontal = Space.x4, vertical = 10.dp),
  ) {
    Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    Text(value, style = MaterialTheme.typography.bodyLarge, color = if (onClick != null) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface)
  }
}

/** A postal address as one block, in the order its parts are written on an envelope here. */
private fun addressText(a: CardAddress) =
  listOf(a.street, listOf(a.postcode, a.city).filter { it.isNotBlank() }.joinToString(" "), a.region, a.country)
    .map { it.trim() }.filter { it.isNotEmpty() }.joinToString("\n")

/**
 * A card, as iPhone's Contacts shows one: the picture (or monogram), name and company; message,
 * call and mail; each number, address, link, the birthday and notes, a tap on each doing what it
 * says. Edit turns the card itself into its form, in place, as the desktop's does; Done saves
 * only what changed. A new card opens as its form.
 */
@Composable
internal fun ContactCard(source: ContactsSource, key: Key.Contact, nav: Nav) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  val generation = rememberGeneration(source, true)
  var rawId by rememberSaveable { mutableStateOf(key.rawId) }
  var card by remember { mutableStateOf<CardData?>(if (key.rawId == null) CardData(null) else null) }
  var editing by rememberSaveable { mutableStateOf(key.rawId == null) }
  var draft by remember { mutableStateOf<CardData?>(if (key.rawId == null) CardData(null) else null) }
  var photo by remember { mutableStateOf<PhotoChange?>(null) }
  var leaving by remember { mutableStateOf(false) }
  var deleting by remember { mutableStateOf(false) }
  var read by remember { mutableStateOf(false) }
  LaunchedEffect(generation, rawId) {
    val id = rawId ?: return@LaunchedEffect
    val got = withContext(Dispatchers.IO) { runCatching { source.card(id) }.getOrNull() }
    // Gone (deleted here, in another app, or from iCloud): back to everyone.
    if (got == null && read) { nav.back(); return@LaunchedEffect }
    card = got; read = true
    if (editing && draft == null) draft = got
  }
  val stored by produceState<ImageBitmap?>(null, rawId, generation) {
    val id = rawId ?: return@produceState
    value = withContext(Dispatchers.IO) { runCatching { source.photo(id)?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() } }.getOrNull() }
  }
  val picked = (photo as? PhotoChange.Set)?.let { p -> remember(p) { BitmapFactory.decodeByteArray(p.image, 0, p.image.size)?.asImageBitmap() } }
  val picture = if (editing) (if (photo == PhotoChange.Removed) null else picked ?: stored) else stored
  val chooser = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
    uri ?: return@rememberLauncherForActivityResult
    scope.launch {
      val bytes = withContext(Dispatchers.IO) { runCatching { context.contentResolver.openInputStream(uri)?.use { it.readBytes() }?.let(::cardPicture) }.getOrNull() }
      if (bytes != null) photo = PhotoChange.Set(bytes)
    }
  }

  val changed = editing && (draft != card || photo != null) && !(card?.rawId == null && draft == CardData(null) && photo == null)
  fun stopEditing() { editing = false; draft = null; photo = null; if (rawId == null) nav.back() }
  fun cancel() { if (changed) leaving = true else stopEditing() }
  BackHandler(enabled = editing) { cancel() }
  fun done() {
    val d = draft ?: return
    val before = card?.takeIf { it.rawId != null }
    val p = photo
    scope.launch {
      val id = withContext(Dispatchers.IO) { runCatching { if (changed) source.save(before, d, p) else d.rawId }.getOrNull() }
      editing = false; draft = null; photo = null
      if (id != null) { rawId = id; card = withContext(Dispatchers.IO) { runCatching { source.card(id) }.getOrNull() } ?: d.copy(rawId = id) }
      else if (rawId == null) nav.back()
    }
  }

  Scaffold(
    topBar = {
      if (editing) {
        PushedTopBar(
          stringResource(if (rawId == null) R.string.contacts_new else R.string.action_edit), onBack = ::cancel,
          backIcon = R.drawable.ic_close, backLabel = stringResource(R.string.action_cancel), cancel = true,
        ) {
          val d = draft
          val named = d != null && listOf(d.first, d.last, d.company).any { it.isNotBlank() } || d?.phones?.any { it.value.isNotBlank() } == true || d?.emails?.any { it.value.isNotBlank() } == true
          BarText(stringResource(R.string.action_done), ::done, enabled = named)
        }
      } else {
        PushedTopBar("", onBack = nav::back) {
          if (card != null) BarText(stringResource(R.string.action_edit), { draft = card; editing = true })
        }
      }
    },
    containerColor = Color.Transparent,
    contentWindowInsets = WindowInsets(0),
  ) { inner ->
    val c = card
    if (c == null) { Box(Modifier.padding(inner)) { Loading() }; return@Scaffold }
    Column(
      Modifier.fillMaxSize().padding(inner).imePadding().verticalScroll(rememberScrollState()).padding(bottom = LocalBottomBar.current + Space.x8),
      verticalArrangement = Arrangement.spacedBy(Space.x3),
    ) {
      Column(Modifier.fillMaxWidth().padding(top = Space.x2), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Space.x2)) {
        Avatar(picture, draft ?: c, 104)
        if (editing) {
          var menu by remember { mutableStateOf(false) }
          Box {
            TextButton(onClick = { if (picture == null) chooser.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) else menu = true }) {
              Text(stringResource(if (picture == null) R.string.contacts_add_photo else R.string.action_edit))
            }
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, shape = MaterialTheme.shapes.medium) {
              DropdownMenuItem(text = { Text(stringResource(R.string.contacts_choose_photo)) }, onClick = { menu = false; chooser.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) })
              DropdownMenuItem(text = { Text(stringResource(R.string.contacts_remove_photo), color = MaterialTheme.colorScheme.error) }, onClick = { menu = false; photo = PhotoChange.Removed })
            }
          }
        } else {
          val name = listOf(c.first, c.last).filter { it.isNotBlank() }.joinToString(" ")
          SelectionContainer {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
              Text(name.ifBlank { c.company.ifBlank { stringResource(R.string.contacts_no_name) } }, style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center, modifier = Modifier.padding(horizontal = Space.x6))
              if (name.isNotBlank() && c.company.isNotBlank()) Text(c.company, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
            }
          }
        }
      }
      val d = draft
      if (editing && d != null) CardForm(d, onChange = { draft = it }, onDelete = if (rawId != null) ({ deleting = true }) else null)
      else CardView(c)
    }
  }

  if (leaving) DiscardDialog(onDismiss = { leaving = false }) { stopEditing() }
  if (deleting) {
    AlertDialog(
      onDismissRequest = { deleting = false },
      text = { Text(stringResource(R.string.contacts_delete_confirm)) },
      confirmButton = {
        TextButton(onClick = {
          deleting = false
          val id = rawId ?: return@TextButton
          scope.launch { withContext(Dispatchers.IO) { runCatching { source.delete(id) } }; nav.back() }
        }, colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error)) { Text(stringResource(R.string.contacts_delete)) }
      },
      dismissButton = { TextButton(onClick = { deleting = false }) { Text(stringResource(R.string.action_cancel)) } },
    )
  }
}

/** The card as it reads: its actions, then each kind of detail in its own group. */
@Composable
private fun CardView(c: CardData) {
  val context = LocalContext.current
  val phone = c.phones.firstOrNull { it.type == Phone.TYPE_MOBILE }?.value ?: c.phones.firstOrNull()?.value
  val mail = c.emails.firstOrNull()?.value
  Row(Modifier.fillMaxWidth().padding(horizontal = Space.page), horizontalArrangement = Arrangement.spacedBy(Space.x2)) {
    ActionTile(R.drawable.ic_message, stringResource(R.string.contacts_message), phone != null, Modifier.weight(1f)) { launch(context, Intent(Intent.ACTION_SENDTO, Uri.parse("smsto:${Uri.encode(phone)}"))) }
    ActionTile(R.drawable.ic_phone, stringResource(R.string.contacts_call), phone != null, Modifier.weight(1f)) { launch(context, Intent(Intent.ACTION_DIAL, Uri.parse("tel:${Uri.encode(phone)}"))) }
    ActionTile(R.drawable.ic_mail, stringResource(R.string.contacts_mail), mail != null, Modifier.weight(1f)) { launch(context, Intent(Intent.ACTION_SENDTO, Uri.parse("mailto:${Uri.encode(mail)}"))) }
  }
  Spacer(Modifier.height(Space.x1))
  if (c.phones.isNotEmpty()) InsetGroup {
    for (p in c.phones) row { ValueRow(labelOf(context, Kind.Phone, p.type, p.label), p.value) { launch(context, Intent(Intent.ACTION_DIAL, Uri.parse("tel:${Uri.encode(p.value)}"))) } }
  }
  if (c.emails.isNotEmpty()) InsetGroup {
    for (e in c.emails) row { ValueRow(labelOf(context, Kind.Email, e.type, e.label), e.value) { launch(context, Intent(Intent.ACTION_SENDTO, Uri.parse("mailto:${Uri.encode(e.value)}"))) } }
  }
  if (c.urls.isNotEmpty()) InsetGroup {
    for (u in c.urls) row {
      ValueRow(labelOf(context, Kind.Url, u.type, u.label), u.value) {
        webAddress(u.value)?.let { launch(context, Intent(Intent.ACTION_VIEW, it)) }
      }
    }
  }
  if (c.addresses.isNotEmpty()) InsetGroup {
    for (a in c.addresses) row {
      val text = addressText(a)
      ValueRow(labelOf(context, Kind.Address, a.type, a.label), text) { launch(context, Intent(Intent.ACTION_VIEW, Uri.parse("geo:0,0?q=${Uri.encode(text.replace('\n', ' '))}"))) }
    }
  }
  c.birthday?.let { b -> InsetGroup { row { ValueRow(stringResource(R.string.contacts_birthday), birthdayText(b), null) } } }
  if (c.notes.isNotBlank()) InsetGroup { row { ValueRow(stringResource(R.string.app_notes), c.notes, null) } }
  if (c.groups.isNotEmpty()) {
    GroupLabel(stringResource(R.string.contacts_lists))
    InsetGroup { row { ValueRow("", c.groups.joinToString(", ") { it.title }, null) } }
  }
}

/** A field's type, chosen from Android's own for its kind. */
@Composable
private fun TypeChip(kind: Kind, type: Int, label: String?, onPick: (Int) -> Unit) {
  val context = LocalContext.current
  var open by remember { mutableStateOf(false) }
  Box {
    Row(
      Modifier.width(96.dp * androidx.compose.ui.platform.LocalDensity.current.fontScale.coerceIn(1f, 1.6f)).heightIn(min = Space.row).clickable(role = Role.Button) { open = true }.padding(start = Space.x1),
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Text(labelOf(context, kind, type, label), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.primary, maxLines = 1, modifier = Modifier.weight(1f))
      Icon(painterResource(R.drawable.ic_chevron_right), contentDescription = null, tint = MaterialTheme.colorScheme.outline, modifier = Modifier.size(14.dp))
    }
    DropdownMenu(expanded = open, onDismissRequest = { open = false }, shape = MaterialTheme.shapes.medium) {
      for (t in kind.types) DropdownMenuItem(text = { Text(labelOf(context, kind, t, null)) }, onClick = { open = false; onPick(t) })
    }
  }
}

/** The minus that takes a field away, in the error colour as iOS draws it. */
@Composable
private fun RemoveButton(onClick: () -> Unit) {
  Icon(
    painterResource(R.drawable.ic_remove_field), contentDescription = stringResource(R.string.action_remove), tint = MaterialTheme.colorScheme.error,
    modifier = Modifier.size(Space.touch).clip(CircleShape).clickable(role = Role.Button, onClick = onClick).padding(Space.x3),
  )
}

/** "add phone" and the like: a plus and the words, in the accent. */
@Composable
private fun AddRow(text: String, onClick: () -> Unit) {
  Row(Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).heightIn(min = Space.row).padding(horizontal = Space.x3), verticalAlignment = Alignment.CenterVertically) {
    Icon(painterResource(R.drawable.ic_add_field), contentDescription = null, tint = Color(0xFF2E9E4A), modifier = Modifier.size(Space.x6))
    Spacer(Modifier.width(Space.x3))
    Text(text, style = MaterialTheme.typography.bodyLarge)
  }
}

/** One kind's fields as a group of the form: each removable, its type a chip; "add …" at the foot. */
@Composable
private fun FieldGroup(kind: Kind, items: List<CardField>, add: String, hint: String, keyboard: KeyboardType, onChange: (List<CardField>) -> Unit) {
  InsetGroup {
    items.forEachIndexed { i, f ->
      row {
        val field = @Composable {
          FormField(f.value, { v -> onChange(items.mapIndexed { j, x -> if (j == i) x.copy(value = v) else x }) }, hint, MaterialTheme.typography.bodyLarge, singleLine = true, keyboard = KeyboardOptions(keyboardType = keyboard))
        }
        val head = @Composable {
          RemoveButton { onChange(items.filterIndexed { j, _ -> j != i }) }
          TypeChip(kind, f.type, f.label) { t -> onChange(items.mapIndexed { j, x -> if (j == i) x.copy(type = t, label = null) else x }) }
        }
        // At the largest text the value gets the row's whole width, under its label.
        if (androidx.compose.ui.platform.LocalDensity.current.fontScale > 1.3f) {
          Column { Row(verticalAlignment = Alignment.CenterVertically) { head() }; field() }
        } else Row(verticalAlignment = Alignment.CenterVertically) { head(); Box(Modifier.weight(1f)) { field() } }
      }
    }
    row {
      AddRow(add) {
        val used = items.map { it.type }.toSet()
        onChange(items + CardField(null, kind.types.firstOrNull { it !in used } ?: kind.types.last(), null, ""))
      }
    }
  }
}

/** The card as its form, in place: name and company, each kind of detail, the birthday, notes, and Delete Contact. */
@Composable
private fun CardForm(d: CardData, onChange: (CardData) -> Unit, onDelete: (() -> Unit)?) {
  var pickBirthday by remember { mutableStateOf(false) }
  val words = KeyboardOptions(capitalization = KeyboardCapitalization.Words)
  InsetGroup {
    row { FormField(d.first, { onChange(d.copy(first = it)) }, stringResource(R.string.contacts_first), MaterialTheme.typography.bodyLarge, singleLine = true, keyboard = words) }
    row { FormField(d.last, { onChange(d.copy(last = it)) }, stringResource(R.string.contacts_last), MaterialTheme.typography.bodyLarge, singleLine = true, keyboard = words) }
    row { FormField(d.company, { onChange(d.copy(company = it)) }, stringResource(R.string.contacts_company), MaterialTheme.typography.bodyLarge, singleLine = true, keyboard = words) }
  }
  FieldGroup(Kind.Phone, d.phones, stringResource(R.string.contacts_add_phone), stringResource(R.string.contacts_phone), KeyboardType.Phone) { onChange(d.copy(phones = it)) }
  FieldGroup(Kind.Email, d.emails, stringResource(R.string.contacts_add_email), stringResource(R.string.contacts_email), KeyboardType.Email) { onChange(d.copy(emails = it)) }
  FieldGroup(Kind.Url, d.urls, stringResource(R.string.contacts_add_url), stringResource(R.string.contacts_url), KeyboardType.Uri) { onChange(d.copy(urls = it)) }
  InsetGroup {
    d.addresses.forEachIndexed { i, a ->
      row {
        Row {
          Column { RemoveButton { onChange(d.copy(addresses = d.addresses.filterIndexed { j, _ -> j != i })) } }
          Column(Modifier.weight(1f)) {
            TypeChip(Kind.Address, a.type, a.label) { t -> onChange(d.copy(addresses = d.addresses.mapIndexed { j, x -> if (j == i) x.copy(type = t, label = null) else x })) }
            // Each part of the address on its own line, as iOS's address form has them.
            val parts = listOf(
              Triple(a.street, R.string.contacts_street) { x: CardAddress, v: String -> x.copy(street = v) },
              Triple(a.city, R.string.contacts_city) { x: CardAddress, v: String -> x.copy(city = v) },
              Triple(a.region, R.string.contacts_region) { x: CardAddress, v: String -> x.copy(region = v) },
              Triple(a.postcode, R.string.contacts_postcode) { x: CardAddress, v: String -> x.copy(postcode = v) },
              Triple(a.country, R.string.contacts_country) { x: CardAddress, v: String -> x.copy(country = v) },
            )
            for ((n, p) in parts.withIndex()) {
              if (n > 0) RowDivider(Space.x4)
              FormField(p.first, { v -> onChange(d.copy(addresses = d.addresses.mapIndexed { j, x -> if (j == i) p.third(x, v) else x })) }, stringResource(p.second), MaterialTheme.typography.bodyLarge, keyboard = words)
            }
          }
        }
      }
    }
    row { AddRow(stringResource(R.string.contacts_add_address)) { onChange(d.copy(addresses = d.addresses + CardAddress(null, Kind.Address.types.first(), null))) } }
  }
  InsetGroup {
    row {
      val b = d.birthday
      if (b == null) AddRow(stringResource(R.string.contacts_add_birthday)) { pickBirthday = true }
      else Row(verticalAlignment = Alignment.CenterVertically) {
        RemoveButton { onChange(d.copy(birthday = null)) }
        Text(stringResource(R.string.contacts_birthday), style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
        Box(Modifier.padding(end = Space.x3)) { Chip(birthdayText(b)) { pickBirthday = true } }
      }
    }
  }
  InsetGroup { row { FormField(d.notes, { onChange(d.copy(notes = it)) }, stringResource(R.string.app_notes), MaterialTheme.typography.bodyLarge, minLines = 3) } }
  if (onDelete != null) {
    Spacer(Modifier.height(Space.x2))
    InsetGroup {
      row {
        Box(Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onDelete).heightIn(min = Space.row), contentAlignment = Alignment.Center) {
          Text(stringResource(R.string.contacts_delete), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.error)
        }
      }
    }
  }
  if (pickBirthday) {
    val now = d.birthday?.let { runCatching { LocalDate.parse(it) }.getOrNull() ?: runCatching { MonthDay.parse(it).atYear(LocalDate.now().year) }.getOrNull() } ?: LocalDate.now().minusYears(30)
    DayDialog(now, { pickBirthday = false }) { onChange(d.copy(birthday = it.toString())) }
  }
}
