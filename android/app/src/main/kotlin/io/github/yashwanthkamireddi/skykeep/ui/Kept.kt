package io.github.yashwanthkamireddi.skykeep.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewmodel.compose.viewModel

/**
 * What each tab last read from the library, kept while Skykeep's screen is open: through a switch
 * to another tab and through a rotation, which a ViewModel outlives. A tab shown again draws its
 * last rows in its first frame, so its saved scroll position lands on the rows it was at (with an
 * empty list for a frame, the list clamped it to the top), and the read that follows only brings
 * what changed. Emptied when the signed-in screens close (sign-out; [MainScreens]), so one Apple
 * Account's library is never drawn for another.
 */
internal class Kept : ViewModel() {
  val states = HashMap<String, MutableState<*>>()
}

/** `key`'s kept value, the same state object each time the tab is shown; `initial` the first time. */
@Suppress("UNCHECKED_CAST")
@Composable
internal fun <T> rememberKept(key: String, initial: () -> T): MutableState<T> {
  val kept = viewModel { Kept() }
  return remember(kept, key) { kept.states.getOrPut(key) { mutableStateOf(initial()) } as MutableState<T> }
}
