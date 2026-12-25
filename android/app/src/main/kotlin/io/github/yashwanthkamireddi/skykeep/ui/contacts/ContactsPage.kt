package io.github.yashwanthkamireddi.skykeep.ui.contacts

import android.icu.text.AlphabeticIndex
import android.icu.text.Collator
import android.icu.util.ULocale
import android.provider.ContactsContract
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.kit.AttentionBanner
import io.github.yashwanthkamireddi.skykeep.ui.kit.BarButton
import io.github.yashwanthkamireddi.skykeep.ui.kit.CreateFab
import io.github.yashwanthkamireddi.skykeep.ui.kit.EmptyState
import io.github.yashwanthkamireddi.skykeep.ui.kit.FAB_SPACE
import io.github.yashwanthkamireddi.skykeep.ui.kit.InsetGroup
import io.github.yashwanthkamireddi.skykeep.ui.kit.ListRow
import io.github.yashwanthkamireddi.skykeep.ui.kit.PullToSync
import io.github.yashwanthkamireddi.skykeep.ui.kit.SearchField
import io.github.yashwanthkamireddi.skykeep.ui.kit.SecondaryButton
import io.github.yashwanthkamireddi.skykeep.ui.kit.SkySheet
import io.github.yashwanthkamireddi.skykeep.ui.kit.Tone
import io.github.yashwanthkamireddi.skykeep.ui.kit.TitledList
import io.github.yashwanthkamireddi.skykeep.ui.kit.chosen
import io.github.yashwanthkamireddi.skykeep.ui.kit.contentItems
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
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Contacts' pages: everyone, and a card. */
@Composable
fun ContactsPage(key: Key, nav: Nav) {
  val context = LocalContext.current
  val shell = LocalShell.current
  val given = LocalContactsSource.current
  val source = given ?: remember(shell?.account) { PhoneContacts(context, shell?.account) }
  val allowed = given != null || ContactsContract.AUTHORITY in (shell?.access?.granted ?: emptySet())
  when (key) {
    is Key.Contact -> if (allowed) ContactCard(source, key, nav) else LaunchedEffect(Unit) { nav.back() }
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
  return when {
    last.isNotEmpty() -> {
      val shown = listOf(first, last).filter { it.isNotEmpty() }.joinToString(" ")
      Named(shown, "$last $first", shown.length - last.length until shown.length)
    }
    first.isNotEmpty() -> Named(first, first, first.indices)
    !c.company.isNullOrEmpty() -> Named(c.company, c.company, c.company.indices)
    else -> (c.phones.firstOrNull() ?: c.emails.firstOrNull())?.let { Named(it, "", null) } ?: Named(noName, "", null)
  }
}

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
 * one; New Contact. Read from the phone's Contacts, so it opens at once and works offline.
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
  val inGroup = groupId?.let { id -> people.filter { id in it.groups } } ?: people
  val found = remember(inGroup, query) {
    val w = words(query)
    val digits = query.filter { it.isDigit() }
    val folded = fold(query.trim())
    if (query.isBlank()) inGroup else inGroup.filter { c ->
      holdsAll(listOfNotNull(c.first, c.last, c.company).joinToString(" "), w) ||
        (digits.length >= 3 && c.phones.any { p -> p.filter { it.isDigit() }.contains(digits) }) ||
        (folded.length >= 2 && c.emails.any { fold(it).contains(folded) })
    }
  }
  val parts = remember(found, locale, noName) { sections(found, noName, locale) }
  val list = rememberLazyListState()
  val opened = LocalOpenBeside.current as? Key.Contact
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
        status = if (people.isEmpty()) ambient?.first else pluralStringResource(R.plurals.contacts_count, inGroup.size, inGroup.size),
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
        if (parts.isEmpty()) {
          item(key = "empty") {
            EmptyState(R.drawable.ic_person, stringResource(if (query.isBlank()) R.string.contacts_none else R.string.contacts_no_results), tint = MaterialTheme.colorScheme.primary)
          }
        }
        for ((letter, rows) in parts) {
          stickyHeader(key = "h-$letter") {
            Text(
              letter, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
              modifier = Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.background)
                .padding(start = Space.inset, end = Space.x8, top = Space.x3, bottom = Space.x1).semantics { heading() },
            )
          }
          contentItems(rows, key = { "c-${it.first.rawId}" }, inset = Space.x4, modifier = Modifier.padding(start = Space.page, end = Space.x8)) { (c, n) ->
            Text(
              strong(n), style = MaterialTheme.typography.bodyLarge, maxLines = 2, overflow = TextOverflow.Ellipsis,
              modifier = Modifier.fillMaxWidth().chosen(opened?.rawId == c.rawId).clickable(role = Role.Button) { nav.push(Key.Contact(c.rawId)) }
                .heightIn(min = 48.dp).padding(horizontal = Space.x4, vertical = 13.dp),
            )
          }
        }
      }
    }
    if (allowed && parts.size > 1 && query.isBlank()) {
      SectionIndex(parts.map { it.first }, list, headerAt, Modifier.align(Alignment.CenterEnd).padding(end = Space.x1))
    }
    if (allowed) CreateFab(R.drawable.ic_add, stringResource(R.string.contacts_new), { nav.push(Key.Contact(null, ask = System.nanoTime())) }, Modifier.align(Alignment.BottomEnd))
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

/**
 * The letters down the side, as iPhone's Contacts has them: tapped or slid along, the list jumps
 * to that letter's people, felt as a tick at each new letter. Each letter is its own button for
 * TalkBack.
 */
@Composable
private fun SectionIndex(letters: List<String>, list: LazyListState, headerAt: Map<String, Int>, modifier: Modifier) {
  val scope = rememberCoroutineScope()
  val haptics = LocalHapticFeedback.current
  var last by remember { mutableStateOf<String?>(null) }
  fun jump(i: Int) {
    val letter = letters.getOrNull(i.coerceIn(0, letters.lastIndex)) ?: return
    if (letter != last) { last = letter; haptics.performHapticFeedback(HapticFeedbackType.SegmentTick) }
    headerAt[letter]?.let { scope.launch { list.scrollToItem(it) } }
  }
  var height by remember { mutableIntStateOf(1) }
  Column(
    modifier.width(24.dp).heightIn(max = (letters.size * 18).dp)
      .onSizeChanged { height = maxOf(it.height, 1) }
      .pointerInput(letters) {
        detectVerticalDragGestures(onDragEnd = { last = null }) { change, _ -> jump((change.position.y / height * letters.size).toInt()) }
      }
      .pointerInput(letters) { detectTapGestures { at -> jump((at.y / height * letters.size).toInt()); last = null } },
    verticalArrangement = Arrangement.SpaceEvenly,
    horizontalAlignment = Alignment.CenterHorizontally,
  ) {
    for ((i, l) in letters.withIndex()) {
      Text(
        l, style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold, fontSize = MaterialTheme.typography.labelSmall.fontSize),
        color = MaterialTheme.colorScheme.primary, textAlign = TextAlign.Center, maxLines = 1,
        modifier = Modifier.clickable(role = Role.Button) { jump(i); last = null },
      )
    }
  }
}
