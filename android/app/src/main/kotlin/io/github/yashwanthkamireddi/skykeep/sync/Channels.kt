package io.github.yashwanthkamireddi.skykeep.sync

import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import io.github.yashwanthkamireddi.skykeep.R

/**
 * Skykeep's four notification channels, made together when the app opens so each is in the
 * phone's settings before anything is posted (before, each appeared only once it was first used):
 * - [REMINDERS] (high): each reminder's alert at its time, with Completed and the two snoozes.
 * - [TRANSFERS] (low): Send to iPhone and Photos' Upload while they go, and how they went.
 * - [ACCOUNT] (default, silent): Apple ended the session and wants a sign-in.
 * - [BACKGROUND] (min): work Android runs in the foreground (a sync asked for now before
 *   Android 12). Routine syncs never post anything.
 * Made again before each post too: Android keeps a person's settings for a channel that exists
 * and takes only its name and description, so they follow a change of Skykeep's language.
 */
object Channels {
  const val REMINDERS = "reminders"
  const val TRANSFERS = "transfers"
  const val ACCOUNT = "account"
  const val BACKGROUND = "background"

  fun ensure(context: Context) {
    val manager = context.getSystemService(NotificationManager::class.java) ?: return
    runCatching {
      manager.createNotificationChannels(
        listOf(
          NotificationChannel(REMINDERS, context.getString(R.string.app_reminders), NotificationManager.IMPORTANCE_HIGH).apply {
            description = context.getString(R.string.alert_channel_description)
          },
          NotificationChannel(TRANSFERS, context.getString(R.string.sync_channel_transfers), NotificationManager.IMPORTANCE_LOW).apply {
            description = context.getString(R.string.sync_channel_transfers_description)
          },
          NotificationChannel(ACCOUNT, context.getString(R.string.sync_channel_account), NotificationManager.IMPORTANCE_DEFAULT).apply {
            description = context.getString(R.string.sync_channel_account_description)
            setSound(null, null)
          },
          NotificationChannel(BACKGROUND, context.getString(R.string.sync_channel_syncing), NotificationManager.IMPORTANCE_MIN).apply {
            description = context.getString(R.string.sync_channel_syncing_description)
          },
        ),
      )
    }
  }
}
