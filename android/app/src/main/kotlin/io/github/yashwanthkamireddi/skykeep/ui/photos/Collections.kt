package io.github.yashwanthkamireddi.skykeep.ui.photos

import android.content.Context
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.kit.*
import io.github.yashwanthkamireddi.skykeep.ui.rememberKept
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.LocalShell
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.mark
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.PAlbum
import uniffi.quince_mobile.PLibrary
import uniffi.quince_mobile.PLibraryChoice
import uniffi.quince_mobile.PSharedAlbum
import uniffi.quince_mobile.PView

/** The library switcher's choices, in the desktop's words. */
private val LIBRARIES = listOf(PLibrary.BOTH to R.string.photos_both_libraries, PLibrary.PERSONAL to R.string.photos_personal_library, PLibrary.SHARED to R.string.photos_shared_library)

/** The person proves it is them (fingerprint, face, or the phone's screen lock) before Hidden opens. */
private fun unlock(context: Context, noLock: () -> Unit, onOk: () -> Unit) {
  val prompt = BiometricPrompt.Builder(context).setTitle(context.getString(R.string.photos_show_hidden)).setSubtitle(context.getString(R.string.photos_show_hidden_detail))
  if (Build.VERSION.SDK_INT >= 30) {
    prompt.setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG or BiometricManager.Authenticators.DEVICE_CREDENTIAL)
  } else {
    @Suppress("DEPRECATION")
    prompt.setDeviceCredentialAllowed(true)
  }
  // authenticate() throws (SecurityException without USE_BIOMETRIC, or IllegalArgumentException
  // when the phone has neither a strong biometric nor a device credential). Never let that
  // take down the app: Hidden stays locked, and the person is told why. A prompt dismissed says
  // nothing: that was their choice.
  runCatching {
    prompt.build().authenticate(CancellationSignal(), context.mainExecutor, object : BiometricPrompt.AuthenticationCallback() {
      override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult?) = onOk()
      override fun onAuthenticationError(errorCode: Int, errString: CharSequence?) {
        if (errorCode in NO_LOCK) noLock()
      }
    })
  }.onFailure { noLock() }
}

/** What a prompt answers on a phone with nothing to unlock with. */
private val NO_LOCK = setOf(
  BiometricPrompt.BIOMETRIC_ERROR_HW_NOT_PRESENT,
  BiometricPrompt.BIOMETRIC_ERROR_HW_UNAVAILABLE,
  BiometricPrompt.BIOMETRIC_ERROR_NO_BIOMETRICS,
  BiometricPrompt.BIOMETRIC_ERROR_NO_DEVICE_CREDENTIAL,
)

/**
 * Collections, pushed over the library: the places, the albums and the shared albums. Hidden asks
 * for the phone's lock first, every sitting. With a Shared Library, which library the views show
 * is chosen here.
 */
@Composable
fun PhotosCollectionsPage(engine: AccountInterface, nav: Nav) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  val shell = LocalShell.current
  var albums by rememberKept("photos.albums") { emptyList<PAlbum>() }
  var shared by rememberKept("photos.shared") { emptyList<PSharedAlbum>() }
  var library by rememberKept<PLibraryChoice?>("photos.library") { null }
  var generation by remember { mutableIntStateOf(0) }
  val snackbar = remember { SnackbarHostState() }
  LaunchedEffect(generation) {
    withContext(Dispatchers.IO) {
      runCatching { engine.photoAlbums() }.getOrNull()?.let { albums = it.filter { a -> !a.folder } }
      runCatching { engine.photoSharedAlbums() }.getOrNull()?.let { shared = it }
      runCatching { engine.photoLibrary() }.getOrNull()?.let { library = it }
    }
  }
  fun go(to: String) {
    if (to == "hidden") {
      unlock(context, noLock = { scope.launch { snackbar.showSnackbar(context.getString(R.string.photos_hidden_needs_lock)) } }) {
        shell?.hiddenOpen?.value = true
        nav.push(Key.PhotosPlace("hidden"))
      }
    } else nav.push(Key.PhotosPlace(to))
  }
  Box(Modifier.fillMaxSize()) {
    Collections(
      engine, albums, shared, library, onBack = nav::back, onOpen = ::go,
      onLibrary = { which ->
        scope.launch {
          withContext(Dispatchers.IO) { runCatching { engine.photoSetLibrary(which) } }
          generation++
        }
      },
    )
    SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).padding(bottom = LocalBottomBar.current + Space.x2))
  }
}

/**
 * Collections: the places the desktop's sidebar lists, then the albums and the shared albums, each
 * with its newest photo. With a Shared Library, which library the views show is chosen here, as
 * the desktop's switcher chooses it.
 */
@Composable
private fun Collections(
  engine: AccountInterface, albums: List<PAlbum>, shared: List<PSharedAlbum>, library: PLibraryChoice?,
  onBack: () -> Unit, onOpen: (String) -> Unit, onLibrary: (PLibrary) -> Unit,
) {
  // Two covers to a row on a phone; on a wider window as many as fit at about a phone's size, as
  // Photos on an iPad lays them out.
  val window = with(androidx.compose.ui.platform.LocalDensity.current) { androidx.compose.ui.platform.LocalWindowInfo.current.containerSize.width.toDp() }
  val across = (window / COVER_WIDTH).toInt().coerceAtLeast(2)
  val pairs = albums.chunked(across)
  val sharedPairs = shared.chunked(across)
  TitledList(stringResource(R.string.photos_collections), onBack = onBack) {
    if (library?.hasShared == true) item {
      SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = Space.page).padding(bottom = 16.dp)) {
        LIBRARIES.forEachIndexed { i, (which, label) ->
          SegmentedButton(
            selected = library.showing == which, onClick = { onLibrary(which) },
            shape = SegmentedButtonDefaults.itemShape(i, LIBRARIES.size),
          ) { Text(stringResource(label), maxLines = 1, overflow = TextOverflow.Ellipsis) }
        }
      }
    }
    item {
      ContentGroup(PLACES.drop(1), inset = 56.dp, modifier = Modifier.padding(horizontal = Space.page)) { p ->
        ListRow(
          p.title(), chevron = true, onClick = { onOpen(p.key) },
          leading = { Icon(painterResource(p.icon), contentDescription = null, tint = mark(Palette.App.Photos), modifier = Modifier.size(24.dp)) },
          trailing = if (p.key == "hidden") ({ Icon(painterResource(R.drawable.ic_lock), contentDescription = stringResource(R.string.photos_locked), tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(16.dp)) }) else null,
        )
      }
    }
    if (albums.isNotEmpty()) {
      item { SectionHeader(stringResource(R.string.photos_albums)) }
      items(pairs.size) { r ->
        Row(horizontalArrangement = Arrangement.spacedBy(14.dp), modifier = Modifier.padding(horizontal = Space.page).padding(bottom = 16.dp)) {
          for (a in pairs[r]) AlbumTile(engine, a, Modifier.weight(1f)) { onOpen("album:${a.id}") }
          repeat(across - pairs[r].size) { Spacer(Modifier.weight(1f)) }
        }
      }
    }
    if (shared.isNotEmpty()) {
      item { SectionHeader(stringResource(R.string.photos_shared_albums)) }
      items(sharedPairs.size) { r ->
        Row(horizontalArrangement = Arrangement.spacedBy(14.dp), modifier = Modifier.padding(horizontal = Space.page).padding(bottom = 16.dp)) {
          for (a in sharedPairs[r]) SharedAlbumTile(engine, a, Modifier.weight(1f)) { onOpen("$SHARED${a.zone}") }
          repeat(across - sharedPairs[r].size) { Spacer(Modifier.weight(1f)) }
        }
      }
    }
  }
}

/** About how much width an album's cover takes with its gap, as two fill a phone. */
private val COVER_WIDTH = 190.dp

/** An album's or a shared album's cover: its photo, square, with the cover's corners. */
@Composable
private fun Cover(engine: AccountInterface, id: String?) {
  val context = LocalContext.current
  Box(Modifier.fillMaxWidth().aspectRatio(1f).clip(MaterialTheme.shapes.medium).background(MaterialTheme.colorScheme.surfaceContainerHigh)) {
    if (id != null) AsyncImage(rememberThumb(engine, id, COVER), contentDescription = null, imageLoader = Pictures.loader(context), contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
  }
}

/** A cover's picture: a half-width tile on a phone. */
private const val COVER = 360

/** A shared album: its newest photo, its name and how many it holds, as icloud.com lists them. */
@Composable
private fun SharedAlbumTile(engine: AccountInterface, a: PSharedAlbum, modifier: Modifier, onClick: () -> Unit) {
  Column(modifier.clickable(onClick = onClick).semantics(mergeDescendants = true) {}) {
    Cover(engine, a.cover)
    Text(a.title ?: stringResource(R.string.photos_shared_album), style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
    Text(
      pluralStringResource(R.plurals.photos_items, a.count.toInt(), a.count.toInt()),
      style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
  }
}

@Composable
private fun AlbumTile(engine: AccountInterface, a: PAlbum, modifier: Modifier, onClick: () -> Unit) {
  // Its newest photo and how many it holds, from its index.
  val cover by produceState<Pair<String?, Int>>(null to -1, a.id) {
    val idx = withContext(Dispatchers.IO) { runCatching { engine.photoIndex(PView.Album(a.id)) }.getOrNull() }
    value = idx?.ids?.firstOrNull() to (idx?.ids?.size ?: 0)
  }
  Column(modifier.clickable(onClick = onClick).semantics(mergeDescendants = true) {}) {
    Cover(engine, cover.first)
    Text(a.name, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
    if (cover.second >= 0) Text("${cover.second}", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
  }
}
