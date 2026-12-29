package io.github.yashwanthkamireddi.skykeep.ui

import android.accounts.Account
import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.sync.ContactsSync
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.AccountInterface

/** The account as shown: its name, its address, and its own card's picture, decoded small. */
@androidx.compose.runtime.Immutable
internal data class Profile(val name: String?, val email: String?, val picture: ImageBitmap?, val id: String?)

/**
 * The signed-in account, as the desktop's sidebar shows it: the person's own card's picture
 * (the card Contacts marks as theirs, read from this phone's Contacts, never fetched), their name
 * and their address, else the Apple ID. `key` reads it again (after a sync has brought the card);
 * `size` is how large the picture is drawn, so it is decoded no larger.
 */
@Composable
internal fun rememberProfile(engine: AccountInterface, account: Account?, key: Any? = null, size: Int = 44): Profile {
  val context = LocalContext.current
  // The Apple ID read off the main thread, as the rest is: the engine holds the session while it
  // asks Apple (Skykeep checks it on opening, and before every background sync), so reading it
  // here waited on the network, and the screen froze on a slow one. Until it is read, the phone
  // account's name, which is the Apple ID it was made for.
  val id by produceState(account?.name, account) {
    withContext(Dispatchers.IO) { runCatching { engine.appleId() }.getOrNull() }?.let { value = it }
  }
  val profile by produceState<Profile?>(null, account, key) {
    value = withContext(Dispatchers.IO) {
      runCatching {
        val p = engine.accountProfile()
        val px = (size * context.resources.displayMetrics.density).toInt().coerceAtLeast(1)
        val picture = p.meCard?.let { guid -> account?.let { ContactsSync.pictureOf(context.contentResolver, it, guid) } }
          ?.let { bytes ->
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
            // Decoded no larger than shown: a 720-pixel face for a 44-point circle.
            var sample = 1
            while (minOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= px) sample *= 2
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })
          }?.asImageBitmap()
        Profile(p.name?.takeIf { it.isNotBlank() }, p.email?.takeIf { it.isNotBlank() }, picture, null)
      }.getOrNull()
    }
  }
  return (profile ?: Profile(null, null, null, null)).copy(id = id)
}

/** The person's picture in a circle, else the first letter of their name (or Apple ID) on a soft disc. */
@Composable
internal fun Avatar(
  profile: Profile, size: Int,
  fill: androidx.compose.ui.graphics.Color = MaterialTheme.colorScheme.primaryContainer,
  ink: androidx.compose.ui.graphics.Color = MaterialTheme.colorScheme.onPrimaryContainer,
) {
  val picture = profile.picture
  if (picture != null) {
    Image(picture, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.size(size.dp).clip(CircleShape))
  } else {
    Box(Modifier.size(size.dp).background(fill, CircleShape), contentAlignment = Alignment.Center) {
      Text(
        ((profile.name ?: profile.id)?.firstOrNull() ?: 'i').uppercase(),
        // Sized to its circle, not to the text size: grown, it left the circle.
        style = MaterialTheme.typography.labelLarge.copy(fontSize = with(androidx.compose.ui.platform.LocalDensity.current) { (size * 0.46f).dp.toSp() }),
        color = ink,
      )
    }
  }
}

/** The account as a row: picture, name (else iCloud) and address (else the Apple ID). */
@Composable
fun AccountRow(
  engine: AccountInterface, account: Account?, key: Any? = null, size: Int = 44,
  trailing: @Composable RowScope.() -> Unit = {},
) {
  val profile = rememberProfile(engine, account, key, size)
  Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
    Avatar(profile, size)
    Column(Modifier.weight(1f)) {
      Text(profile.name ?: "iCloud", style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
      (profile.email ?: profile.id)?.let {
        Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
      }
    }
    trailing()
  }
}
