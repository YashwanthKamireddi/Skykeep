package io.github.yashwanthkamireddi.skykeep.ui.calendar

import java.net.URI

/** A video call an event holds a link to, and the service it is on. */
data class Meeting(val link: String, val service: String)

private class Service(val name: String, host: String, path: String) { val host = Regex(host); val path = Regex(path) }

/**
 * Each service by the shape of its join link, as the desktop knows them (calendar/model.ts):
 * hosts are matched whole, so `zoom.us.example.com` or `notzoom.us` are never taken for Zoom.
 */
private val SERVICES = listOf(
  Service("Zoom", "([a-z0-9-]+\\.)*zoom\\.(us|com)", "/(j|my|w|wc/join)/[\\w.-]+.*"),
  Service("Google Meet", "meet\\.google\\.com", "/[a-z]{3}-[a-z]{4}-[a-z]{3}\\b.*"),
  Service("Microsoft Teams", "teams\\.(microsoft|live)\\.com", "/(l/meetup-join|meet)/.*"),
  Service("Webex", "([a-z0-9-]+\\.)*webex\\.com", "/(meet|join|wbxmjs|[\\w-]+/j\\.php)\\b.*"),
  Service("FaceTime", "facetime\\.apple\\.com", "/join\\b.*"),
)

private val LINK = Regex("https?://[^\\s<>\"'()]*[^\\s<>\"'().,;:!?\\]}]", RegexOption.IGNORE_CASE)

/** The web addresses in [text], the punctuation after them left out. */
internal fun linksIn(text: String): List<MatchResult> = LINK.findAll(text).toList()

/** The call to join: the first service's link in the event's URL, then its place, then its notes. */
internal fun meetingOf(vararg texts: String?): Meeting? {
  for (text in texts) for (m in linksIn(text ?: continue)) {
    val uri = runCatching { URI(m.value) }.getOrNull() ?: continue
    if (!uri.scheme.equals("https", ignoreCase = true)) continue
    val host = uri.host?.lowercase() ?: continue
    SERVICES.firstOrNull { it.host.matches(host) && it.path.matches(uri.rawPath.orEmpty()) }?.let { return Meeting(m.value, it.name) }
  }
  return null
}
