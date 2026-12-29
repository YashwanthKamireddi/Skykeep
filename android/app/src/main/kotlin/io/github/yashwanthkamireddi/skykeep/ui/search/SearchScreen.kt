package io.github.yashwanthkamireddi.skykeep.ui.search

import android.provider.CalendarContract
import android.provider.ContactsContract
import android.text.format.DateUtils
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import coil3.compose.AsyncImage
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.drive.driveIcon
import io.github.yashwanthkamireddi.skykeep.ui.kit.AttentionBanner
import io.github.yashwanthkamireddi.skykeep.ui.kit.EmptyState
import io.github.yashwanthkamireddi.skykeep.ui.kit.Loading
import io.github.yashwanthkamireddi.skykeep.ui.kit.SearchField
import io.github.yashwanthkamireddi.skykeep.ui.kit.SectionHeader
import io.github.yashwanthkamireddi.skykeep.ui.kit.TitledList
import io.github.yashwanthkamireddi.skykeep.ui.kit.ListRow
import io.github.yashwanthkamireddi.skykeep.ui.kit.Tone
import io.github.yashwanthkamireddi.skykeep.ui.kit.contentItems
import io.github.yashwanthkamireddi.skykeep.ui.drive.openDriveFile
import io.github.yashwanthkamireddi.skykeep.ui.photos.Pictures
import io.github.yashwanthkamireddi.skykeep.ui.photos.rememberThumb
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.LocalShell
import io.github.yashwanthkamireddi.skykeep.ui.shell.Tab
import io.github.yashwanthkamireddi.skykeep.ui.syncedHere
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.mark
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.AccountInterface

/**
 * Search, the fifth place on the bar: one field over everything Skykeep holds (notes, reminders,
 * events, contacts, Drive and photos), found as the person types, grouped by app in the desktop's
 * order, the first few of each with Show All, as Spotlight searches inside an iPhone app. A result
 * opens in its own tab, pushed onto that tab's stack (Back returns here, the search as it was);
 * a contact or an event too (Contacts, on a phone, off the bar); a file in the app for its kind. Nothing
 * typed: the recent searches, kept on the phone. [ask] changes each time Search is opened, and
 * brings the keyboard up.
 */
@Composable
internal fun SearchScreen(engine: AccountInterface, ask: Long, onOpen: (Tab, Key) -> Unit) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  val keyboard = LocalSoftwareKeyboardController.current
  val account = LocalShell.current?.account
  val model = viewModel { SearchModel() }
  val phoneApps = remember(account) {
    account?.let { a -> syncedHere(a) }.orEmpty().mapNotNull {
      when (it) {
        ContactsContract.AUTHORITY -> SearchApp.Contacts
        CalendarContract.AUTHORITY -> SearchApp.Calendar
        else -> null
      }
    }.toSet()
  }
  model.runWith { q, only -> searchEverything(context, engine, account, q, phoneApps, only) }
  val focus = remember { FocusRequester() }
  // Opened from the bar: the keyboard up. Back here from a result: as it was left. Either way,
  // what was typed searched again (the library may have changed).
  LaunchedEffect(ask) {
    if (ask != model.seenAsk) { model.seenAsk = ask; runCatching { focus.requestFocus() } }
    model.again()
  }
  var recent by remember { mutableStateOf(RecentSearches.read(context)) }
  var problem by remember { mutableStateOf<String?>(null) }
  // Show All closed by Back before Search is left.
  BackHandler(enabled = model.all != null) { model.showAll(null) }

  fun open(app: SearchApp, hit: Hit) {
    RecentSearches.add(context, model.query)
    recent = RecentSearches.read(context)
    keyboard?.hide()
    when (app) {
      SearchApp.Notes -> onOpen(Tab.Notes, Key.Note(hit.id, null))
      SearchApp.Reminders -> onOpen(
        Tab.Reminders,
        if (hit.within != null) Key.RemindersList("list", listGuid = hit.within, open = hit.id, ask = System.nanoTime())
        else Key.RemindersList("all", open = hit.id, ask = System.nanoTime()),
      )
      SearchApp.Photos -> onOpen(Tab.Photos, Key.PhotosPlace("library", open = hit.id))
      SearchApp.Drive -> scope.launch {
        val item = withContext(Dispatchers.IO) { runCatching { engine.driveItem(hit.id) }.getOrNull() } ?: return@launch
        if (item.folder) onOpen(Tab.Drive, Key.DriveFolder(item.id, item.name))
        else problem = openDriveFile(context, item)
      }
      // Inside Skykeep, as every other result opens: the card, or the event at its time.
      SearchApp.Contacts -> hit.id.toLongOrNull()?.let { onOpen(Tab.Contacts, Key.Contact(it)) }
      SearchApp.Calendar -> hit.id.toLongOrNull()?.let { id ->
        onOpen(Tab.Calendar, Key.CalendarEvent(id, (hit.at ?: 0) * 1000, (hit.end ?: hit.at ?: 0) * 1000))
      }
    }
  }

  val list = rememberLazyListState()
  TitledList(title = stringResource(R.string.action_search), state = list) {
    item(key = "field") {
      SearchField(
        model.query, model::type, Modifier.padding(horizontal = Space.page).padding(bottom = Space.x2), focus = focus,
        onSearch = { RecentSearches.add(context, model.query); recent = RecentSearches.read(context); keyboard?.hide() },
      )
    }
    problem?.let {
      item(key = "problem") {
        AttentionBanner(it, Modifier.padding(horizontal = Space.page).padding(vertical = Space.x2), tone = Tone.Risk) {
          TextButton(onClick = { problem = null }) { Text(stringResource(R.string.action_ok)) }
        }
      }
    }
    val q = model.query
    val found = model.found
    when {
      q.isBlank() -> if (recent.isNotEmpty()) {
        item(key = "recent-head") {
          SectionHeader(stringResource(R.string.search_recent)) {
            TextButton(onClick = { RecentSearches.clear(context); recent = emptyList() }) { Text(stringResource(R.string.search_clear)) }
          }
        }
        contentItems(recent, key = { "recent:$it" }, inset = Space.x4 + Marks.icon + 14.dp, modifier = Modifier.padding(horizontal = Space.page)) { r ->
          ListRow(r, leading = { Icon(painterResource(R.drawable.ic_clock), null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(Marks.icon)) }, onClick = { model.type(r) })
        }
      }
      found == null -> item(key = "loading") { Loading() }
      found.isEmpty() && model.foundFor == q -> item(key = "none") {
        EmptyState(R.drawable.ic_search, stringResource(R.string.search_no_results, q), tint = MaterialTheme.colorScheme.onSurfaceVariant)
      }
      else -> for (part in found) {
        val whole = model.all?.takeIf { it.app == part.app }
        val rows = whole?.hits ?: part.hits
        item(key = "head:${part.app.key}") {
          SectionHeader(stringResource(part.app.label)) {
            if (whole != null) TextButton(onClick = { model.showAll(null) }) { Text(stringResource(R.string.search_show_less)) }
            else if (part.count > part.hits.size) TextButton(onClick = { model.showAll(part.app) }) { Text(stringResource(R.string.search_show_all)) }
          }
        }
        contentItems(rows, key = { "${part.app.key}:${it.id}" }, inset = Space.x4 + Marks.avatar + 14.dp, modifier = Modifier.padding(horizontal = Space.page)) { hit ->
          HitRow(engine, part.app, hit) { open(part.app, hit) }
        }
      }
    }
  }
}

/** A line with the typed words in it drawn heavier, as Spotlight marks what matched. */
private fun marked(text: String, marks: List<IntRange>): AnnotatedString = buildAnnotatedString {
  append(text)
  for (m in marks) {
    val start = m.first.coerceIn(0, text.length)
    val end = (m.last + 1).coerceIn(start, text.length)
    if (end > start) addStyle(SpanStyle(fontWeight = FontWeight.SemiBold), start, end)
  }
}

/**
 * When a result is from (a reminder's due, an event's start, a note's or file's change, a photo's
 * day), as a short date: the year only when it isn't this one.
 */
private fun whenOf(context: android.content.Context, app: SearchApp, hit: Hit): String? {
  val at = (hit.at ?: return null) * 1000
  // An all-day event is a day in UTC in Android's calendar, whatever the phone's time zone, and so
  // is an all-day reminder in the engine's index, as Apple keeps it.
  val utc = (app == SearchApp.Calendar || app == SearchApp.Reminders) && hit.allDay
  val zone = if (utc) java.util.TimeZone.getTimeZone("UTC") else java.util.TimeZone.getDefault()
  val year = java.util.Calendar.getInstance(zone).apply { timeInMillis = at }.get(java.util.Calendar.YEAR)
  val thisYear = java.util.Calendar.getInstance(zone).get(java.util.Calendar.YEAR)
  var flags = DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_ABBREV_MONTH
  flags = flags or if (year == thisYear) DateUtils.FORMAT_NO_YEAR else DateUtils.FORMAT_SHOW_YEAR
  if (utc) flags = flags or DateUtils.FORMAT_UTC
  return DateUtils.formatDateTime(context, at, flags)
}

@Composable
private fun HitRow(engine: AccountInterface, app: SearchApp, hit: Hit, onClick: () -> Unit) {
  val context = LocalContext.current
  val quiet = MaterialTheme.colorScheme.onSurfaceVariant
  // At the largest text the date goes under the name, not over it.
  val day = whenOf(context, app, hit)
  val under = LocalDensity.current.fontScale > 1.5f
  Row(
    Modifier.fillMaxWidth().clickable(onClick = onClick).semantics(mergeDescendants = true) {}
      .heightIn(min = Space.row).padding(horizontal = Space.x4, vertical = 10.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    androidx.compose.foundation.layout.Box(Modifier.size(Marks.avatar), contentAlignment = Alignment.Center) {
      when (app) {
        SearchApp.Photos -> {
          val px = with(LocalDensity.current) { Marks.avatar.roundToPx() }
          AsyncImage(
            rememberThumb(engine, hit.id, px), contentDescription = null, imageLoader = Pictures.loader(context),
            contentScale = ContentScale.Crop,
            modifier = Modifier.size(Marks.avatar).clip(MaterialTheme.shapes.small),
          )
        }
        SearchApp.Drive -> Icon(painterResource(driveIcon(hit.title, hit.id.startsWith("FOLDER::"))), null, tint = mark(app.app), modifier = Modifier.size(Marks.icon))
        else -> Icon(painterResource(app.icon), null, tint = mark(app.app), modifier = Modifier.size(Marks.icon))
      }
    }
    Spacer(Modifier.width(14.dp))
    Column(Modifier.weight(1f)) {
      val title = if (hit.title.isBlank() && app == SearchApp.Notes) stringResource(R.string.notes_new_note) else hit.title
      Text(
        marked(title, hit.titleMarks),
        style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis,
      )
      val detail = if (hit.locked) stringResource(R.string.notes_locked) else hit.detail
      detail?.let {
        Text(marked(it, hit.detailMarks), style = MaterialTheme.typography.bodyMedium, color = quiet, maxLines = if (app == SearchApp.Notes) 2 else 1, overflow = TextOverflow.Ellipsis)
      }
      if (under) day?.let { Text(it, style = MaterialTheme.typography.bodyMedium.tabular, color = quiet, maxLines = 1) }
    }
    day?.takeIf { !under }?.let {
      Spacer(Modifier.width(Space.x2))
      Text(it, style = MaterialTheme.typography.bodyMedium.tabular, color = quiet, maxLines = 1)
    }
  }
}
