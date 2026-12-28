package io.github.yashwanthkamireddi.skykeep.ui.contacts

import android.provider.ContactsContract.CommonDataKinds.Email
import android.provider.ContactsContract.CommonDataKinds.Phone
import android.provider.ContactsContract.CommonDataKinds.StructuredPostal
import android.util.Base64

private fun esc(s: String) = s.trim().replace("\\", "\\\\").replace("\r\n", "\n").replace("\n", "\\n").replace(",", "\\,").replace(";", "\\;")

/**
 * A card as a vCard 3.0, the kind every contacts app opens (Apple's included): what the card
 * shows but its notes, which are the person's own and stay out of what is shared, as on iPhone.
 */
internal fun vCard(c: CardData, picture: ByteArray?): String {
  val out = StringBuilder("BEGIN:VCARD\r\nVERSION:3.0\r\n")
  fun line(s: String) { out.append(s).append("\r\n") }
  var item = 0
  /** A label of the person's own goes beside the value, as Apple writes it. */
  fun labelled(name: String, type: String?, label: String?, value: String) {
    if (value.isBlank()) return
    if (type != null || label.isNullOrBlank()) line("$name${type?.let { ";TYPE=$it" }.orEmpty()}:$value")
    else { item++; line("item$item.$name:$value"); line("item$item.X-ABLabel:${esc(label)}") }
  }
  line("N:${listOf(c.last, c.first, c.middle, c.prefix, c.suffix).joinToString(";", transform = ::esc)}")
  line("FN:${esc(fullName(c).ifEmpty { c.company })}")
  if (c.nickname.isNotBlank()) line("NICKNAME:${esc(c.nickname)}")
  if (c.company.isNotBlank() || c.department.isNotBlank()) line("ORG:${esc(c.company)};${esc(c.department)}")
  if (c.jobTitle.isNotBlank()) line("TITLE:${esc(c.jobTitle)}")
  if (fullName(c).isEmpty() && c.company.isNotBlank()) line("X-ABShowAs:COMPANY")
  for (p in c.phones) labelled("TEL", when (p.type) { Phone.TYPE_MOBILE -> "CELL"; Phone.TYPE_HOME -> "HOME"; Phone.TYPE_WORK -> "WORK"; Phone.TYPE_MAIN -> "MAIN"; else -> null }, p.label, esc(p.value))
  for (e in c.emails) labelled("EMAIL", when (e.type) { Email.TYPE_HOME -> "HOME"; Email.TYPE_WORK -> "WORK"; else -> null }, e.label, esc(e.value))
  for (u in c.urls) labelled("URL", null, u.label, u.value.trim())
  for (a in c.addresses) if (!a.blank) {
    val value = listOf("", "", a.street, a.city, a.region, a.postcode, a.country).joinToString(";", transform = ::esc)
    labelled("ADR", when (a.type) { StructuredPostal.TYPE_HOME -> "HOME"; StructuredPostal.TYPE_WORK -> "WORK"; else -> null }, a.label, value)
  }
  // A birthday without its year: 1604 with Apple's mark that the year is left out.
  c.birthday?.let { line(if (it.startsWith("--")) "BDAY;X-APPLE-OMIT-YEAR=1604:1604-${it.removePrefix("--")}" else "BDAY:$it") }
  if (picture != null) {
    line("PHOTO;ENCODING=b;TYPE=JPEG:")
    out.setLength(out.length - 2)
    for (part in Base64.encodeToString(picture, Base64.NO_WRAP).chunked(74)) out.append("\r\n ").append(part)
    out.append("\r\n")
  }
  line("END:VCARD")
  return out.toString()
}
