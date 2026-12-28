package io.github.yashwanthkamireddi.skykeep.ui.contacts

import android.graphics.BitmapFactory
import android.net.Uri
import android.provider.ContactsContract.CommonDataKinds.Email
import android.provider.ContactsContract.CommonDataKinds.Phone
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.calendar.DiscardDialog
import io.github.yashwanthkamireddi.skykeep.ui.calendar.FormField
import io.github.yashwanthkamireddi.skykeep.ui.kit.BarText
import io.github.yashwanthkamireddi.skykeep.ui.kit.Chip
import io.github.yashwanthkamireddi.skykeep.ui.kit.DayDialog
import io.github.yashwanthkamireddi.skykeep.ui.kit.GroupFooter
import io.github.yashwanthkamireddi.skykeep.ui.kit.GroupLabel
import io.github.yashwanthkamireddi.skykeep.ui.kit.InsetGroup
import io.github.yashwanthkamireddi.skykeep.ui.kit.ListRow
import io.github.yashwanthkamireddi.skykeep.ui.kit.Loading
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalBottomBar
import io.github.yashwanthkamireddi.skykeep.ui.kit.PushedTopBar
import io.github.yashwanthkamireddi.skykeep.ui.kit.RowDivider
import io.github.yashwanthkamireddi.skykeep.ui.kit.Tone
import io.github.yashwanthkamireddi.skykeep.ui.rememberKept
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import java.time.LocalDate
import java.time.MonthDay
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Android's type for a label of the person's own, the same for every kind of field. */
private const val TYPE_CUSTOM = 0

/** What a name and work can have beyond the usual three, each shown once it has something or is added (iOS's add field). */
private enum class More(val label: Int, val of: (CardData) -> String, val with: (CardData, String) -> CardData) {
  Prefix(R.string.contacts_prefix, { it.prefix }, { c, v -> c.copy(prefix = v) }),
  Middle(R.string.contacts_middle, { it.middle }, { c, v -> c.copy(middle = v) }),
  Suffix(R.string.contacts_suffix, { it.suffix }, { c, v -> c.copy(suffix = v) }),
  Nickname(R.string.contacts_nickname, { it.nickname }, { c, v -> c.copy(nickname = v) }),
  JobTitle(R.string.contacts_job, { it.jobTitle }, { c, v -> c.copy(jobTitle = v) }),
  Department(R.string.contacts_department, { it.department }, { c, v -> c.copy(department = v) }),
}

/**
 * New Contact and Edit, a page of its own as iPhone's is: the picture, name and work, each kind of
 * detail, the birthday, notes, the lists it is in, and Delete Contact. Done saves only what
 * changed, on the card as it is by then; ✕ with changes asks first. What is typed stays through a
 * rotation, and through Android closing Skykeep while a number is fetched from another app.
 */
@Composable
internal fun ContactEditor(source: ContactsSource, key: Key.ContactEdit, nav: Nav) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  val fresh = key.rawId == null
  var opened by rememberSaveable { mutableStateOf<CardData?>(null) }
  var draft by rememberSaveable { mutableStateOf<CardData?>(null) }
  // A picture is too big to be saved with the screen; it is kept while Skykeep is open.
  var photo by rememberKept<PhotoChange?>("contacts.edit.${key.rawId}.${key.ask}") { null }
  var lists by remember { mutableStateOf(emptyList<ContactGroup>()) }
  var saving by remember { mutableStateOf(false) }
  var failed by remember { mutableStateOf(false) }
  var leaving by remember { mutableStateOf(false) }
  var deleting by remember { mutableStateOf(false) }
  val first = remember { FocusRequester() }
  LaunchedEffect(key) {
    val (groups, got) = withContext(Dispatchers.IO) { runCatching { source.groups() }.getOrDefault(emptyList()) to key.rawId?.let { runCatching { source.card(it) }.getOrNull() } }
    lists = groups
    if (draft != null) return@LaunchedEffect
    if (!fresh && got == null) { nav.back(); return@LaunchedEffect }
    val start = got ?: CardData(null, groups = groups.filter { it.id == key.group })
    opened = start; draft = start
    // A new card starts at its name, the keyboard up.
    if (fresh) { withFrameNanos {}; runCatching { first.requestFocus() } }
  }
  val stored = rememberPicture(source, key.rawId, 0)
  val picked = (photo as? PhotoChange.Set)?.let { p -> remember(p) { BitmapFactory.decodeByteArray(p.image, 0, p.image.size)?.asImageBitmap() } }
  val picture = if (photo == PhotoChange.Removed) null else picked ?: stored
  val chooser = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
    uri ?: return@rememberLauncherForActivityResult
    scope.launch {
      val bytes = withContext(Dispatchers.IO) { runCatching { context.contentResolver.openInputStream(uri)?.use { it.readBytes() }?.let(::cardPicture) }.getOrNull() }
      if (bytes != null) photo = PhotoChange.Set(bytes)
    }
  }
  fun choose() = chooser.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))

  val changed = draft != opened || photo != null
  fun leave() { photo = null; nav.back() }
  fun cancel() { if (changed) leaving = true else leave() }
  BackHandler(enabled = changed) { leaving = true }
  fun done() {
    val d = draft ?: return
    if (!changed) { leave(); return }
    saving = true; failed = false
    scope.launch {
      val id = withContext(Dispatchers.IO) { runCatching { source.save(opened?.takeIf { it.rawId != null }, d, photo) }.getOrNull() }
      saving = false
      // Not taken: the page stays, with everything typed.
      if (id == null) { failed = true; return@launch }
      photo = null
      if (id == key.rawId) nav.back() else nav.become(Key.Contact(id))
    }
  }

  Scaffold(
    topBar = {
      PushedTopBar(
        stringResource(if (fresh) R.string.contacts_new else R.string.contacts_edit), onBack = ::cancel,
        backIcon = R.drawable.ic_close, backLabel = stringResource(R.string.action_cancel), cancel = true,
      ) {
        val d = draft
        val named = d != null && (fullName(d).isNotEmpty() || listOf(d.company, d.nickname).any { it.isNotBlank() } || (d.phones + d.emails).any { it.value.isNotBlank() })
        BarText(stringResource(R.string.action_done), ::done, enabled = named && !saving)
      }
    },
    containerColor = Color.Transparent,
    contentWindowInsets = WindowInsets(0),
  ) { inner ->
    val d = draft
    if (d == null) { Box(Modifier.padding(inner)) { Loading() }; return@Scaffold }
    Column(
      Modifier.fillMaxSize().padding(inner).imePadding().verticalScroll(rememberScrollState()).padding(bottom = LocalBottomBar.current + Space.x8),
      verticalArrangement = Arrangement.spacedBy(Space.x3),
    ) {
      if (failed) GroupFooter(stringResource(R.string.contacts_not_saved), tone = Tone.Risk)
      Column(Modifier.fillMaxWidth().padding(top = Space.x2), horizontalAlignment = Alignment.CenterHorizontally) {
        var menu by remember { mutableStateOf(false) }
        fun tapped() { if (picture == null) choose() else menu = true }
        Avatar(picture, initials(d.first, d.last, d.company), 112.dp, Modifier.clip(CircleShape).clickable(role = Role.Button, onClick = ::tapped))
        Box {
          TextButton(onClick = ::tapped) { Text(stringResource(if (picture == null) R.string.contacts_add_photo else R.string.action_edit)) }
          DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, shape = MaterialTheme.shapes.medium) {
            DropdownMenuItem(text = { Text(stringResource(R.string.contacts_choose_photo)) }, onClick = { menu = false; choose() })
            DropdownMenuItem(text = { Text(stringResource(R.string.contacts_remove_photo), color = MaterialTheme.colorScheme.error) }, onClick = { menu = false; photo = PhotoChange.Removed })
          }
        }
      }
      CardForm(d, lists, first, onChange = { draft = it }, onDelete = if (fresh) null else ({ deleting = true }))
    }
  }

  if (leaving) DiscardDialog(onDismiss = { leaving = false }) { leave() }
  if (deleting) {
    AlertDialog(
      onDismissRequest = { deleting = false },
      text = { Text(stringResource(R.string.contacts_delete_confirm)) },
      confirmButton = {
        TextButton(onClick = {
          deleting = false
          val id = key.rawId ?: return@TextButton
          // The card's own page goes too: there is nothing left to show.
          scope.launch { withContext(Dispatchers.IO) { runCatching { source.delete(id) } }; photo = null; nav.backOut(2) }
        }, colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error)) { Text(stringResource(R.string.contacts_delete)) }
      },
      dismissButton = { TextButton(onClick = { deleting = false }) { Text(stringResource(R.string.action_cancel)) } },
    )
  }
}

/** A field's label, chosen from Android's own for its kind, or one typed (Custom), as iCloud keeps either. */
@Composable
private fun TypeChip(kind: Kind, type: Int, label: String?, onPick: (Int, String?) -> Unit) {
  val context = LocalContext.current
  var open by remember { mutableStateOf(false) }
  var typing by remember { mutableStateOf(false) }
  Box {
    Row(
      Modifier.width(96.dp * LocalDensity.current.fontScale.coerceIn(1f, 1.6f)).heightIn(min = Space.row).clickable(role = Role.Button) { open = true }.padding(start = Space.x1),
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Text(labelOf(context, kind, type, label), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.primary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
      Icon(painterResource(R.drawable.ic_chevron_right), contentDescription = null, tint = MaterialTheme.colorScheme.outline, modifier = Modifier.size(14.dp))
    }
    DropdownMenu(expanded = open, onDismissRequest = { open = false }, shape = MaterialTheme.shapes.medium) {
      for (t in kind.types) DropdownMenuItem(text = { Text(labelOf(context, kind, t, null)) }, onClick = { open = false; onPick(t, null) })
      DropdownMenuItem(text = { Text(stringResource(R.string.contacts_custom)) }, onClick = { open = false; typing = true })
    }
  }
  if (typing) {
    var words by remember { mutableStateOf(label.orEmpty()) }
    AlertDialog(
      onDismissRequest = { typing = false },
      title = { Text(stringResource(R.string.contacts_custom)) },
      text = { OutlinedTextField(words, { words = it }, singleLine = true, label = { Text(stringResource(R.string.contacts_label)) }) },
      confirmButton = { TextButton(onClick = { typing = false; onPick(TYPE_CUSTOM, words.trim()) }, enabled = words.isNotBlank()) { Text(stringResource(R.string.action_done)) } },
      dismissButton = { TextButton(onClick = { typing = false }) { Text(stringResource(R.string.action_cancel)) } },
    )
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

/** One kind's fields as a group of the form: each removable, its label a choice; "add …" at the foot, the new one ready to type in. */
@Composable
private fun FieldGroup(kind: Kind, items: List<CardField>, add: String, hint: String, keyboard: KeyboardType, onChange: (List<CardField>) -> Unit) {
  val focus = remember { FocusRequester() }
  var added by remember { mutableStateOf(false) }
  LaunchedEffect(items.size) { if (added) { added = false; runCatching { focus.requestFocus() } } }
  InsetGroup {
    items.forEachIndexed { i, f ->
      row {
        val field = @Composable {
          FormField(f.value, { v -> onChange(items.mapIndexed { j, x -> if (j == i) x.copy(value = v) else x }) }, hint, MaterialTheme.typography.bodyLarge, singleLine = true, keyboard = KeyboardOptions(keyboardType = keyboard), focus = focus.takeIf { i == items.lastIndex })
        }
        val head = @Composable {
          RemoveButton { onChange(items.filterIndexed { j, _ -> j != i }) }
          TypeChip(kind, f.type, f.label) { t, l -> onChange(items.mapIndexed { j, x -> if (j == i) x.copy(type = t, label = l) else x }) }
        }
        // At the largest text the value gets the row's whole width, under its label.
        if (LocalDensity.current.fontScale > 1.3f) {
          Column { Row(verticalAlignment = Alignment.CenterVertically) { head() }; field() }
        } else Row(verticalAlignment = Alignment.CenterVertically) { head(); Box(Modifier.weight(1f)) { field() } }
      }
    }
    row {
      AddRow(add) {
        val used = items.map { it.type }.toSet()
        added = true
        onChange(items + CardField(null, kind.types.firstOrNull { it !in used } ?: kind.types.last(), null, ""))
      }
    }
  }
}

/** The card as its form: name and work, each kind of detail, the birthday, notes, its lists, and Delete Contact. */
@Composable
private fun CardForm(d: CardData, lists: List<ContactGroup>, first: FocusRequester, onChange: (CardData) -> Unit, onDelete: (() -> Unit)?) {
  var pickBirthday by remember { mutableStateOf(false) }
  var added by rememberSaveable { mutableStateOf(emptyList<String>()) }
  var adding by remember { mutableStateOf(false) }
  val words = KeyboardOptions(capitalization = KeyboardCapitalization.Words)
  val next = words.copy(imeAction = ImeAction.Next)
  val shown = More.entries.filter { it.name in added || it.of(d).isNotEmpty() }
  @Composable fun line(value: String, label: Int, focus: FocusRequester? = null, set: (String) -> CardData) =
    FormField(value, { onChange(set(it)) }, stringResource(label), MaterialTheme.typography.bodyLarge, singleLine = true, keyboard = next, focus = focus)
  InsetGroup {
    fun more(m: More) { if (m in shown) row { line(m.of(d), m.label) { m.with(d, it) } } }
    more(More.Prefix)
    row { line(d.first, R.string.contacts_first, first) { d.copy(first = it) } }
    more(More.Middle)
    row { line(d.last, R.string.contacts_last) { d.copy(last = it) } }
    more(More.Suffix)
    more(More.Nickname)
    more(More.JobTitle)
    more(More.Department)
    row { line(d.company, R.string.contacts_company) { d.copy(company = it) } }
    val left = More.entries - shown.toSet()
    if (left.isNotEmpty()) row {
      Box {
        AddRow(stringResource(R.string.contacts_add_field)) { adding = true }
        DropdownMenu(expanded = adding, onDismissRequest = { adding = false }, shape = MaterialTheme.shapes.medium) {
          for (m in left) DropdownMenuItem(text = { Text(stringResource(m.label)) }, onClick = { adding = false; added = added + m.name })
        }
      }
    }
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
            TypeChip(Kind.Address, a.type, a.label) { t, l -> onChange(d.copy(addresses = d.addresses.mapIndexed { j, x -> if (j == i) x.copy(type = t, label = l) else x })) }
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
  if (lists.isNotEmpty()) Column {
    GroupLabel(stringResource(R.string.contacts_lists))
    InsetGroup {
      for (g in lists) row {
        val on = d.groups.any { it.id == g.id }
        ListRow(g.title, modifier = Modifier.toggleable(on, role = Role.Checkbox) { now -> onChange(d.copy(groups = if (now) d.groups + g else d.groups.filter { it.id != g.id })) }) {
          if (on) Icon(painterResource(R.drawable.ic_check), contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(Space.x5))
        }
      }
    }
  }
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
    // One kept without its year stays so: the year shown is only the picker's.
    DayDialog(now, { pickBirthday = false }) { day -> onChange(d.copy(birthday = if (d.birthday?.startsWith("--") == true) MonthDay.from(day).toString() else day.toString())) }
  }
}
