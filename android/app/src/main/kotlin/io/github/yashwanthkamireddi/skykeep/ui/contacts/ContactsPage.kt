package io.github.yashwanthkamireddi.skykeep.ui.contacts

import android.icu.text.AlphabeticIndex
import android.icu.text.Collator
import android.icu.util.ULocale
import android.provider.ContactsContract
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.kit.AttentionBanner
import io.github.yashwanthkamireddi.skykeep.ui.kit.BarButton
import io.github.yashwanthkamireddi.skykeep.ui.kit.CreateFab
import io.github.yashwanthkamireddi.skykeep.ui.kit.EmptyState
import io.github.yashwanthkamireddi.skykeep.ui.kit.FAB_SPACE
import io.github.yashwanthkamireddi.skykeep.ui.kit.InsetGroup
import io.github.yashwanthkamireddi.skykeep.ui.kit.ListRow
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalBottomBar
import io.github.yashwanthkamireddi.skykeep.ui.kit.PullToSync
import io.github.yashwanthkamireddi.skykeep.ui.kit.RowDivider
import io.github.yashwanthkamireddi.skykeep.ui.kit.SearchField
import io.github.yashwanthkamireddi.skykeep.ui.kit.SecondaryButton
import io.github.yashwanthkamireddi.skykeep.ui.kit.SkySheet
import io.github.yashwanthkamireddi.skykeep.ui.kit.TitledList
import io.github.yashwanthkamireddi.skykeep.ui.kit.Tone
import io.github.yashwanthkamireddi.skykeep.ui.kit.chosen
import io.github.yashwanthkamireddi.skykeep.ui.rememberKept
import io.github.yashwanthkamireddi.skykeep.ui.search.fold
import io.github.yashwanthkamireddi.skykeep.ui.search.holdsAll
import io.github.yashwanthkamireddi.skykeep.ui.search.words
import io.github.yashwanthkamireddi.skykeep.ui.shell.AccountButton
import io.github.yashwanthkamireddi.skykeep.ui.shell.AppAttention
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.LocalOffBarBack
import io.github.yashwanthkamireddi.skykeep.ui.shell.LocalOpenBeside
import io.github.yashwanthkamireddi.skykeep.ui.shell.LocalShell
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.shell.ambient
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Contacts' pages: everyone, a card, and its editor. */
@Composable
fun ContactsPage(key: Key, nav: Nav) {
  val context = LocalContext.current
  val shell = LocalShell.current
  val given = LocalContactsSource.current
  val source = given ?: remember(shell?.account) { PhoneContacts(context, shell?.account) }
  val allowed = given != null || ContactsContract.AUTHORITY in (shell?.access?.granted ?: emptySet())
  when (key) {
    is Key.Contact -> if (allowed) ContactCard(source, key, nav) else LaunchedEffect(Unit) { nav.back() }
    is Key.ContactEdit -> if (allowed) ContactEditor(source, key, nav) else LaunchedEffect(Unit) { nav.back() }
    else -> ContactsHome(source, allowed, nav)
  }
}

/** Reads again whenever the phone's contacts change (a sync, an edit here or in another app). */
@Composable
internal fun rememberGeneration(source: ContactsSource, allowed: Boolean): Int {
  var generation by remember { mutableIntStateOf(0) }
  DisposableEffect(source, allowed) {
    val stop = if (allowed) source.watch { generation++ } else ({})
    onDispose { stop() }
  }
  return generation
}

/** A contact's name as the list shows it, first name first, with the part it is sorted by. */
internal data class Named(val shown: String, val sortBy: String, val strong: IntRange?)

/**
 * As iPhone's Contacts names and sorts them (its default: shown "First Last", sorted by last
 * name): the last name bold; a company's card by the company; with no name, its number or address.
 */
internal fun named(c: ContactSummary, noName: String): Named {
  val first = c.first.orEmpty(); val last = c.last.orEmpty()
  val shown = personName(c.first, c.middle, c.last)
  return when {
    last.isNotEmpty() -> Named(shown, "$last $first", if (familyFirst(c.first, c.middle, c.last)) last.indices else shown.length - last.length until shown.length)
    shown.isNotEmpty() -> Named(shown, shown, shown.indices)
    !c.company.isNullOrEmpty() -> Named(c.company, c.company, c.company.indices)
    else -> (c.phones.firstOrNull() ?: c.emails.firstOrNull())?.let { Named(it, "", null) } ?: Named(noName, "", null)
  }
}

/** What was typed, made ready once for everyone it is looked for in. */
internal class Query(text: String) {
  val words = words(text)
  val digits = text.filter { it.isDigit() }
  val folded = fold(text.trim())
}

/**
 * Whether a search for [q] finds someone, and the line that says why where their name
 * doesn't: the number, address or company it is in. Null for no match, empty for one by name.
 */
internal fun match(c: ContactSummary, q: Query): String? {
  val name = personName(c.first, c.middle, c.last)
  return when {
    holdsAll(listOfNotNull(name, c.first, c.last, c.company.takeIf { name.isEmpty() }).joinToString(" "), q.words) -> ""
    c.company != null && holdsAll("$name ${c.company}", q.words) -> c.company
    else -> c.phones.firstOrNull { p -> q.digits.length >= 3 && p.filter { it.isDigit() }.contains(q.digits) }
      ?: c.emails.firstOrNull { q.folded.length >= 2 && fold(it).contains(q.folded) }
  }
}

/** What the list draws: its sections, why a search found whom, and how many are in the list shown. */
private class Shown(val parts: List<Pair<String, List<Pair<ContactSummary, Named>>>>, val why: Map<Long, String>, val count: Int)

/** The list in sections, a letter each, in the language's own alphabet (ICU's, as Android's Contacts). */
internal fun sections(people: List<ContactSummary>, noName: String, locale: java.util.Locale): List<Pair<String, List<Pair<ContactSummary, Named>>>> {
  val index = AlphabeticIndex<Unit>(ULocale.forLocale(locale)).addLabels(ULocale.ENGLISH).buildImmutableIndex()
  val collator = Collator.getInstance(ULocale.forLocale(locale)).apply { strength = Collator.SECONDARY }
  val named = people.map { it to named(it, noName) }
    .sortedWith { a, b -> collator.compare(a.second.sortBy.ifEmpty { "￿" }, b.second.sortBy.ifEmpty { "￿" }) }
  return named.groupBy { (_, n) ->
    val bucket = index.getBucket(index.getBucketIndex(n.sortBy))
    if (n.sortBy.isEmpty() || bucket.labelType != AlphabeticIndex.Bucket.LabelType.NORMAL) "#" else bucket.label
  }.entries.sortedBy { (k, _) -> if (k == "#") Int.MAX_VALUE else index.getBucketIndex(k) }.map { it.key to it.value }
}

/**
 * Contacts, as iPhone's lists them: everyone by name in sections, a letter each, with the letters
 * down the side to jump by; a search over names, numbers and addresses; Lists (iCloud's) to show
 * one; New Contact, in the list shown. Held, a person offers Message, Call and Mail. Read from the phone's Contacts, so it opens at once and works offline.
 */
@OptIn(ExperimentalFoundationApi::class, androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
private fun ContactsHome(source: ContactsSource, allowed: Boolean, nav: Nav) {
  val shell = LocalShell.current
  val locale = LocalConfiguration.current.locales[0]
  val generation = rememberGeneration(source, allowed)
  var people by rememberKept("contacts.people") { emptyList<ContactSummary>() }
  var groups by rememberKept("contacts.groups") { emptyList<ContactGroup>() }
  var query by rememberSaveable { mutableStateOf("") }
  var groupId by rememberSaveable { mutableStateOf<Long?>(null) }
  var choosing by remember { mutableStateOf(false) }
  LaunchedEffect(generation, allowed) {
    if (!allowed) return@LaunchedEffect
    val (p, g) = withContext(Dispatchers.IO) { runCatching { source.contacts() }.getOrDefault(emptyList()) to runCatching { source.groups() }.getOrDefault(emptyList()) }
    people = p; groups = g
    if (groupId != null && g.none { it.id == groupId }) groupId = null
  }
  val noName = stringResource(R.string.contacts_no_name)
  // Sorted and searched off the screen's thread: thousands of people would hold up a scroll or a
  // key typed. Kept, so coming back draws them in the first frame.
  var shown by rememberKept<Shown?>("contacts.shown") { null }
  LaunchedEffect(people, groupId, query, locale, noName) {
    shown = withContext(Dispatchers.Default) {
      val inGroup = groupId?.let { id -> people.filter { id in it.groups } } ?: people
      // Who the search finds, each with why where the name doesn't say it.
      val q = Query(query)
      val why = if (query.isBlank()) null else inGroup.mapNotNull { c -> match(c, q)?.let { c.rawId to it } }.toMap()
      Shown(sections(if (why == null) inGroup else inGroup.filter { it.rawId in why }, noName, locale), why.orEmpty(), inGroup.size)
    }
  }
  val parts = shown?.parts.orEmpty()
  val list = rememberLazyListState()
  val opened = when (val k = LocalOpenBeside.current) { is Key.Contact -> k.rawId; is Key.ContactEdit -> k.rawId; else -> null }
  val offBar = LocalOffBarBack.current
  val ambient = ambient(ContactsContract.AUTHORITY)
  val title = groups.firstOrNull { it.id == groupId }?.title ?: stringResource(R.string.app_contacts)
  // Where each section's header sits in the list, for the letters at the side.
  val headerAt = remember(parts) {
    var at = 2
    parts.associate { (letter, rows) -> letter to at.also { at += 1 + rows.size } }
  }

  Box(Modifier.fillMaxSize()) {
    PullToSync(ContactsContract.AUTHORITY) {
      TitledList(
        title = title,
        status = if (people.isEmpty()) ambient?.first else (shown?.count ?: people.size).let { pluralStringResource(R.plurals.contacts_count, it, it) },
        statusTone = if (people.isEmpty()) ambient?.second ?: Tone.Calm else Tone.Calm,
        onBack = offBar,
        state = list,
        bottomExtra = FAB_SPACE,
        actions = {
          if (allowed && groups.isNotEmpty()) BarButton(R.drawable.ic_users, stringResource(R.string.contacts_lists), { choosing = true })
          if (offBar == null) AccountButton()
        },
      ) {
        item(key = "attention") { AppAttention(ContactsContract.AUTHORITY, "contacts", Modifier.padding(horizontal = Space.page).padding(bottom = Space.x3)) }
        if (!allowed) {
          item(key = "allow") {
            AttentionBanner(stringResource(R.string.main_allow_access), Modifier.padding(horizontal = Space.page)) {
              shell?.let { SecondaryButton(stringResource(R.string.action_allow), it.access.ask) }
            }
          }
          return@TitledList
        }
        item(key = "search") {
          SearchField(query, { query = it }, Modifier.padding(horizontal = Space.page).padding(bottom = Space.x2))
        }
        if (shown != null && parts.isEmpty()) {
          item(key = "empty") {
            EmptyState(R.drawable.ic_person, stringResource(if (query.isBlank()) R.string.contacts_none else R.string.contacts_no_results), tint = MaterialTheme.colorScheme.primary)
          }
        }
        for ((letter, rows) in parts) {
          stickyHeader(key = "h-$letter") {
            Text(
              letter, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
              modifier = Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.background)
                .padding(start = Space.inset, end = Space.x8, top = Space.x4, bottom = Space.x1).semantics { heading() },
            )
          }
          itemsIndexed(rows, key = { _, r -> "c-${r.first.rawId}" }) { i, (c, n) ->
            Person(source, c, n, shown?.why?.get(c.rawId).orEmpty(), opened == c.rawId) { nav.push(Key.Contact(c.rawId)) }
            if (i < rows.lastIndex) RowDivider(Space.inset + Marks.avatar + Space.x4)
          }
        }
      }
    }
    if (allowed && parts.size > 1 && query.isBlank()) {
      SectionIndex(parts.map { it.first }, list, headerAt, Modifier.align(Alignment.CenterEnd))
    }
    if (allowed && !(LocalOpenBeside.current is Key.ContactEdit && opened == null)) CreateFab(R.drawable.ic_add, stringResource(R.string.contacts_new), { nav.push(Key.ContactEdit(group = groupId, ask = System.nanoTime())) }, Modifier.align(Alignment.BottomEnd))
  }

  if (choosing) {
    SkySheet(onDismissRequest = { choosing = false }) {
      Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = Space.x8)) {
        Text(stringResource(R.string.contacts_lists), style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(horizontal = Space.inset).padding(bottom = Space.x3).semantics { heading() })
        InsetGroup {
          for (g in listOf<ContactGroup?>(null) + groups) row {
            val count = if (g == null) people.size else people.count { g.id in it.groups }
            ListRow(
              g?.title ?: stringResource(R.string.contacts_all), value = "$count",
              onClick = { groupId = g?.id; choosing = false },
            ) {
              if (groupId == g?.id) Icon(painterResource(R.drawable.ic_check), contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(Space.x5))
            }
          }
        }
      }
    }
  }
}

/** A name with its sorted-by part bold, as iPhone's Contacts sets it. */
private fun strong(n: Named): AnnotatedString = buildAnnotatedString {
  val r = n.strong
  if (r == null || r.isEmpty()) { append(n.shown); return@buildAnnotatedString }
  append(n.shown.substring(0, r.first))
  withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) { append(n.shown.substring(r.first, r.last + 1)) }
  append(n.shown.substring(r.last + 1))
}

/** A person in the list: their picture or monogram, their name, and why a search found them. Held: Message, Call, Mail. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Person(source: ContactsSource, c: ContactSummary, n: Named, why: String, open: Boolean, onOpen: () -> Unit) {
  val context = LocalContext.current
  var menu by remember { mutableStateOf(false) }
  val reachable = c.phones.isNotEmpty() || c.emails.isNotEmpty()
  Box {
    Row(
      Modifier.fillMaxWidth().chosen(open)
        .combinedClickable(role = Role.Button, onLongClick = if (reachable) ({ menu = true }) else null, onClick = onOpen)
        .heightIn(min = 56.dp).padding(start = Space.inset, end = Space.x8, top = Space.x2, bottom = Space.x2),
      verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.x4),
    ) {
      Avatar(rememberThumb(source, c), initials(c.first, c.last, c.company), Marks.avatar)
      Column(Modifier.weight(1f)) {
        Text(strong(n), style = MaterialTheme.typography.bodyLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
        if (why.isNotEmpty() && why != n.shown) Text(why, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
      }
    }
    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, offset = DpOffset(Space.x8, 0.dp), shape = MaterialTheme.shapes.medium) {
      @Composable fun act(icon: Int, label: Int, run: () -> Unit) =
        DropdownMenuItem(text = { Text(stringResource(label)) }, leadingIcon = { Icon(painterResource(icon), contentDescription = null, modifier = Modifier.size(Space.x5)) }, onClick = { menu = false; run() })
      c.phones.firstOrNull()?.let { p ->
        act(R.drawable.ic_message, R.string.contacts_message) { message(context, p) }
        act(R.drawable.ic_phone, R.string.contacts_call) { call(context, p) }
      }
      c.emails.firstOrNull()?.let { e -> act(R.drawable.ic_mail, R.string.contacts_mail) { mail(context, e) } }
    }
  }
}

/**
 * The letters down the side, as iPhone's Contacts has them: tapped or slid along, the list jumps
 * to that letter's people, felt as a tick at each new letter, the letter shown large beside the
 * finger. Where they don't all fit (a short window), every other one is a dot, as iOS thins them;
 * sliding still finds each. Each letter shown is its own button for TalkBack.
 */
@Composable
private fun SectionIndex(letters: List<String>, list: LazyListState, headerAt: Map<String, Int>, modifier: Modifier) {
  val scope = rememberCoroutineScope()
  val haptics = LocalHapticFeedback.current
  val density = LocalDensity.current
  var at by remember { mutableStateOf<Int?>(null) }
  // Clear of the large title above and the New Contact button below.
  BoxWithConstraints(modifier.fillMaxHeight().padding(top = 112.dp, bottom = LocalBottomBar.current + FAB_SPACE + Space.x4)) {
    val step = 15.dp
    val fit = (maxHeight / step).toInt()
    if (fit < 5) return@BoxWithConstraints
    val marks: List<Int?> = if (letters.size <= fit) letters.indices.toList() else {
      val kept = (fit + 1) / 2
      buildList { for (j in 0 until kept) { if (j > 0) add(null); add(j * letters.lastIndex / (kept - 1)) } }
    }
    fun jump(i: Int) {
      val to = i.coerceIn(0, letters.lastIndex)
      if (to == at) return
      at = to
      haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
      headerAt[letters[to]]?.let { scope.launch { list.scrollToItem(it) } }
    }
    val height = step * marks.size
    val size = with(density) { 11.dp.toSp() }
    at?.let { i ->
      Box(
        Modifier.align(Alignment.CenterEnd).offset(x = -Space.x10, y = height * ((i + 0.5f) / letters.size) - height / 2)
          .size(56.dp).background(MaterialTheme.colorScheme.primaryContainer, CircleShape).clearAndSetSemantics {},
        contentAlignment = Alignment.Center,
      ) { Text(letters[i], style = MaterialTheme.typography.headlineMedium.copy(fontSize = with(density) { 28.dp.toSp() }), color = MaterialTheme.colorScheme.onPrimaryContainer) }
    }
    Column(
      Modifier.align(Alignment.CenterEnd).width(28.dp).pointerInput(letters) {
        awaitEachGesture {
          fun to(y: Float) = jump((y / this.size.height * letters.size).toInt())
          awaitFirstDown().let { it.consume(); to(it.position.y) }
          try {
            do {
              val e = awaitPointerEvent()
              e.changes.forEach { if (it.pressed) to(it.position.y); it.consume() }
            } while (e.changes.any { it.pressed })
          } finally { at = null }
        }
      },
      horizontalAlignment = Alignment.CenterHorizontally,
    ) {
      for (i in marks) Box(Modifier.size(28.dp, step), contentAlignment = Alignment.Center) {
        if (i == null) Box(Modifier.size(3.dp).background(MaterialTheme.colorScheme.primary, CircleShape))
        else Text(
          letters[i], style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold, fontSize = size, lineHeight = size),
          color = MaterialTheme.colorScheme.primary, maxLines = 1, softWrap = false,
          modifier = Modifier.semantics { role = Role.Button; onClick { jump(i); at = null; true } },
        )
      }
    }
  }
}
