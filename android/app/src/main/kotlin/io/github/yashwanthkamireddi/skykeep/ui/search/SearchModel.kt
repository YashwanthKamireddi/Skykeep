package io.github.yashwanthkamireddi.skykeep.ui.search

import android.accounts.Account
import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.SGroup

/** How many of an app a search shows before Show All, as Spotlight's in-app search does. */
const val FIRST_FEW = 3

/** The pause after a key before the search runs: typing on never runs one per letter. */
private const val SETTLE_MS = 120L

/** The engine's groups as rows: its marks, UTF-16 offsets as Kotlin counts, made ranges. */
internal fun fromEngine(groups: List<SGroup>): List<Found> = groups.mapNotNull { g ->
  val app = SearchApp.of(g.app) ?: return@mapNotNull null
  Found(
    app, g.count.toInt(),
    g.hits.map { h ->
      Hit(
        id = h.id, title = h.title, titleMarks = h.titleMarks.map { it.start.toInt() until it.end.toInt() },
        detail = h.detail, detailMarks = h.detailMarks.map { it.start.toInt() until it.end.toInt() },
        at = h.`when`, allDay = h.allDay, within = h.within, locked = h.locked,
      )
    },
  )
}

/**
 * What one search finds across Skykeep: the library's apps from the engine (the desktop's own
 * search), Contacts and Calendar from the phone's providers, read at once side by side. [only]
 * asks one app for up to [PhoneSearch.MOST] (Show All).
 */
suspend fun searchEverything(
  context: Context,
  engine: AccountInterface,
  account: Account?,
  query: String,
  phoneApps: Set<SearchApp>,
  only: SearchApp? = null,
): List<Found> = coroutineScope {
  val each = if (only == null) FIRST_FEW else PhoneSearch.MOST
  val inLibrary = only == null || (only != SearchApp.Contacts && only != SearchApp.Calendar)
  val library = async(Dispatchers.IO) {
    if (!inLibrary) emptyList()
    else runCatching { fromEngine(engine.search(query, each.toUInt(), only?.key, 0u)) }.getOrDefault(emptyList())
  }
  fun phone(app: SearchApp, read: (Account) -> Found?) = async(Dispatchers.IO) {
    if (account == null || app !in phoneApps || (only != null && only != app)) null
    else runCatching { read(account) }.getOrNull()?.let { f -> if (only == null) f.copy(hits = f.hits.take(FIRST_FEW)) else f }
  }
  val events = phone(SearchApp.Calendar) { PhoneSearch.events(context, it, query) }
  val contacts = phone(SearchApp.Contacts) { PhoneSearch.contacts(context, it, query) }
  inOrder(library.await() + listOfNotNull(events.await(), contacts.await()))
}

/**
 * Search's state, kept while another tab is shown and through a rotation: what is typed, what it
 * found, and the app opened out with Show All. Each change of the text runs one search once
 * typing settles, off the main thread, the one before it cancelled.
 */
class SearchModel : ViewModel() {
  var query by mutableStateOf("")
    private set
  /** What the last search found, and for which text; null until one has run for it. */
  var found by mutableStateOf<List<Found>?>(null)
    private set
  var foundFor by mutableStateOf("")
    private set
  /** The app shown whole (Show All), and its rows. */
  var all by mutableStateOf<Found?>(null)
    private set

  /** The last opening of Search from the bar seen (the keyboard comes up once for each). */
  var seenAsk = 0L

  private var running: Job? = null
  private var expanding: Job? = null
  private var search: (suspend (String, SearchApp?) -> List<Found>)? = null

  /** How a search is run, given by the screen (the engine, the phone's account). */
  fun runWith(run: suspend (String, SearchApp?) -> List<Found>) { search = run }

  fun type(text: String) {
    if (text == query) return
    query = text
    expanding?.cancel()
    all = null
    again(settle = true)
  }

  /** The search run again for what is typed (coming back to Search: the library may have changed). */
  fun again(settle: Boolean = false) {
    running?.cancel()
    val text = query
    if (text.isBlank()) { found = null; foundFor = ""; return }
    val run = search ?: return
    running = viewModelScope.launch {
      if (settle) delay(SETTLE_MS)
      val got = withContext(Dispatchers.IO) { run(text, null) }
      found = got
      foundFor = text
      all?.app?.let { app -> all = withContext(Dispatchers.IO) { run(text, app) }.firstOrNull() }
    }
  }

  /** One app's every row (Show All), or back to the first few (null). */
  fun showAll(app: SearchApp?) {
    expanding?.cancel()
    if (app == null) { all = null; return }
    val run = search ?: return
    val text = query
    expanding = viewModelScope.launch {
      all = withContext(Dispatchers.IO) { run(text, app) }.firstOrNull { it.app == app }
    }
  }
}

/** The searches made lately, newest first, kept on the phone: at most [MOST]. */
internal object RecentSearches {
  private const val MOST = 8
  private fun prefs(context: Context) = context.getSharedPreferences("search", Context.MODE_PRIVATE)

  fun read(context: Context): List<String> =
    prefs(context).getString("recent", null)?.split('\n')?.filter { it.isNotBlank() }.orEmpty()

  fun add(context: Context, query: String) {
    val q = query.trim().takeIf { it.isNotEmpty() } ?: return
    val kept = listOf(q) + read(context).filterNot { it.equals(q, ignoreCase = true) }
    prefs(context).edit().putString("recent", kept.take(MOST).joinToString("\n")).apply()
  }

  fun clear(context: Context) = prefs(context).edit().remove("recent").apply()
}
