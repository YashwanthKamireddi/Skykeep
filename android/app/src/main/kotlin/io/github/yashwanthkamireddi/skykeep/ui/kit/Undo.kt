package io.github.yashwanthkamireddi.skykeep.ui.kit

import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Undo for whatever was just removed (a note, a reminder): one message at a time over the bar,
 * with Undo, for 4 seconds, on the app's own scope so it outlives the page that asked (a note
 * deleted from its editor offers Undo on the folder it goes back to). [offer] runs the reversal
 * through the engine if Undo is tapped, and [settled] either way once the moment is over: that is
 * when a sync is asked for, so a change undone before it went is never sent at all.
 */
@Stable
class UndoCenter(private val scope: CoroutineScope) {
  val snackbar = SnackbarHostState()
  private var shown: Job? = null

  fun offer(message: String, action: String, undo: suspend () -> Unit, settled: () -> Unit = {}) {
    // A newer removal replaces the one on screen; that one's moment is over (its change stays).
    shown?.cancel()
    snackbar.currentSnackbarData?.dismiss()
    shown = scope.launch(Dispatchers.Main) {
      try {
        if (snackbar.showSnackbar(message, actionLabel = action, duration = SnackbarDuration.Short) == SnackbarResult.ActionPerformed) {
          withContext(Dispatchers.IO) { undo() }
        }
      } finally {
        settled()
      }
    }
  }
}

/** The app's [UndoCenter], provided by the shell; one per screen of Skykeep. */
val LocalUndo = staticCompositionLocalOf<UndoCenter?> { null }

/** Where the Undo message shows: over the floating bar, at the foot of every tab. */
@Composable
fun UndoSnackbar(center: UndoCenter, modifier: Modifier = Modifier) {
  SnackbarHost(center.snackbar, modifier) { Snackbar(it) }
}
