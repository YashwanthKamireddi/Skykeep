package io.github.yashwanthkamireddi.skykeep

import android.content.Context
import android.text.format.DateFormat
import java.time.format.DateTimeFormatter
import java.util.Locale

/**
 * Times as this phone writes them (#405): on its Settings › System › Date & time "Use 24-hour
 * format", in the language's own pattern. `ofLocalizedTime` knows only the language's clock, so
 * an English phone set to 24 hours still read "1:30 PM" in every list and widget.
 */
object Clock {
  /** Android's skeleton for an hour and minutes on each clock. */
  fun skeleton(twentyFour: Boolean): String = if (twentyFour) "Hm" else "hm"

  /** "13:30" or "1:30 PM", as the phone is set. */
  fun time(context: Context, locale: Locale = Locale.getDefault()): DateTimeFormatter =
    pattern(context, locale, "")

  /** A date and a time together in the language's order, the time on the phone's clock: `date`
   *  is the date's skeleton ("yMMMd" for medium, "yMMMMd" for long). */
  fun dateAndTime(context: Context, date: String, locale: Locale = Locale.getDefault()): DateTimeFormatter =
    pattern(context, locale, date)

  private fun pattern(context: Context, locale: Locale, date: String): DateTimeFormatter {
    val best = DateFormat.getBestDateTimePattern(locale, date + skeleton(DateFormat.is24HourFormat(context)))
    return DateTimeFormatter.ofPattern(best, locale)
  }
}
