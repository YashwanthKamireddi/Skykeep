package io.github.yashwanthkamireddi.skykeep.shots

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Shader
import java.io.File
import java.lang.reflect.Proxy
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneId
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.SGroup
import uniffi.quince_mobile.SHit
import uniffi.quince_mobile.SMark
import uniffi.quince_mobile.AccountProfile
import uniffi.quince_mobile.DItem
import uniffi.quince_mobile.DataAccessNow
import uniffi.quince_mobile.DataState
import uniffi.quince_mobile.NAttachment
import uniffi.quince_mobile.NDoc
import uniffi.quince_mobile.NFolder
import uniffi.quince_mobile.NItem
import uniffi.quince_mobile.NSpan
import uniffi.quince_mobile.NUnlock
import uniffi.quince_mobile.NotSent
import uniffi.quince_mobile.PAlbum
import uniffi.quince_mobile.PIndex
import uniffi.quince_mobile.PLibrary
import uniffi.quince_mobile.PLibraryChoice
import uniffi.quince_mobile.PSharedAlbum
import uniffi.quince_mobile.PSize
import uniffi.quince_mobile.PView
import uniffi.quince_mobile.RCounts
import uniffi.quince_mobile.RItem
import uniffi.quince_mobile.RList
import uniffi.quince_mobile.RView

/** What the engine doesn't answer here: refused, as a screen sees a refusal. */
private val refuse = Proxy.newProxyInstance(
  AccountInterface::class.java.classLoader, arrayOf(AccountInterface::class.java),
) { _, m, _ -> throw UnsupportedOperationException("demo engine: ${m.name}") } as AccountInterface

private fun epoch(daysAgo: Long, hour: Int = 9, minute: Int = 41): Long =
  LocalDate.now().minusDays(daysAgo).atTime(LocalTime.of(hour, minute)).atZone(ZoneId.systemDefault()).toEpochSecond()

/**
 * A made-up library for the screenshot tests: a few notes, lists, photos and files, as the
 * engine hands them to the screens. Nothing here is anyone's data. `empty` answers every list
 * empty, for the empty states.
 */
class DemoEngine(private val empty: Boolean = false) : AccountInterface by refuse {
  override fun appleId(): String = "alex@example.com"
  override fun accountTag(): String = "demo"
  override fun hasSession(): Boolean = true
  override fun accountProfile() = AccountProfile("Alex Morgan", "alex@example.com", null)
  override fun dataAccessStanding() = DataAccessNow(DataState.OPEN, emptyList(), null)
  override fun outboxRefused(): List<NotSent> = emptyList()
  override fun unsentChanges(): UInt = 0u

  // Notes
  private val folders = listOf(
    NFolder("f-recipes", "Recipes", null, 4u, false),
    NFolder("f-travel", "Travel", null, 3u, false),
    NFolder("f-work", "Work", null, 6u, false),
    NFolder("TrashFolder-CloudKit", "Recently Deleted", null, 2u, true),
  )
  private val noteItems = listOf(
    NItem("n1", "f-travel", "Lisbon in spring", "Tram 28 early, before the crowds. Pastéis at Manteigaria.", epoch(0, 8, 12), true, false),
    NItem("n-rtl", "f-trips-rtl", "رحلة الربيع", "حجز الفندق (3 ليال)", epoch(80), false, false),
    NItem("n2", "f-recipes", "Weeknight dal", "Red lentils, cumin, ginger, a squeeze of lime at the end", epoch(0, 7, 30), false, false),
    NItem("n3", "f-work", "Quarterly review", "Wins, misses, what we change next quarter", epoch(1), false, false),
    NItem("n4", "f-work", "Interview questions", "Tell me about a decision you reversed", epoch(3), false, false),
    NItem("n5", "f-recipes", "Sourdough schedule", "Feed at 9, bulk until 3, shape, fridge overnight", epoch(5), false, false),
    NItem("n6", "f-travel", "Packing list", "Passport, adapters, the good headphones", epoch(12), false, false),
    NItem("n7", null, "Gift ideas", null, epoch(20), false, true),
    NItem("n8", "f-work", "Reading list", "Designing Data-Intensive Applications; The Making of Prince of Persia", epoch(70), false, false),
    NItem("n-rtl", "f-travel", "رحلة الربيع", "حجز الفندق (3 ليال)", epoch(80), false, false),
  )
  override fun noteFolders() = if (empty) emptyList() else folders
  override fun notes(folderGuid: String?) = if (empty) emptyList() else noteItems.filter { folderGuid == null || it.folderGuid == folderGuid }
  override fun searchNotes(query: String) = noteItems.filter { it.title.contains(query, true) }

  // Search: the engine's groups for "lis", as the library's index finds them.
  override fun search(query: String, each: UInt, only: String?, skip: UInt): List<SGroup> {
    if (empty || !query.trim().startsWith("lis", true)) return emptyList()
    fun hit(id: String, title: String, detail: String? = null, at: Long? = null, within: String? = null) =
      SHit(id, within, title, listOf(SMark(0u, 3u)), detail, emptyList(), at, false, false)
    return listOf(
      SGroup("notes", 1u, listOf(hit("n1", "Lisbon in spring", "Tram 28 early, before the crowds.", epoch(0, 8, 12)))),
      SGroup("reminders", 2u, listOf(hit("r9", "Lisbon tram pass", at = epoch(-2, 9, 0), within = "l-trip"), hit("r10", "List the tile museums", within = "l-trip"))),
      SGroup("drivews", 1u, listOf(SHit("d4", "root", "Lisbon itinerary.pdf", listOf(SMark(0u, 3u)), "PDF document", emptyList(), epoch(0, 9, 5), false, false))),
      SGroup("photos", 14u, (1..3).map { SHit("p$it", null, "Lisbon", listOf(SMark(0u, 3u)), null, emptyList(), epoch(it * 3L, 12, 0), true, false) }),
    ).filter { only == null || it.app == only }
  }
  override fun note(guid: String): NDoc {
    // Gift ideas is locked: its words come only from noteUnlock, with the password "demo".
    if (guid == "n7") return NDoc(guid, null, "Gift ideas", "", emptyList(), pinned = false, locked = true, editable = false, modifiedAt = epoch(20))
    // Each line with its paragraph style: 0 title, 2 heading, 103 checklist (ticked or not), 100 bullet.
    // Read from the right (#818): each line's mark at the right, an English line still from the left.
    val lines = if (guid == "n-rtl") listOf(
      "رحلة الربيع" to (0u to null), "قبل السفر" to (2u to null),
      "حجز الفندق (3 ليال)" to (103u to true), "شراء تذاكر القطار" to (103u to false),
      "Check in online" to (103u to false), "قميص قطني" to (100u to null), "حذاء مريح للمشي" to (100u to null),
      "نلتقي عند باب المتحف في الساعة 9:30، ثم نتناول الغداء قرب النهر." to (null to null),
    ) else listOf(
      "Lisbon in spring" to (0u to null), "Things to do" to (2u to null),
      "Tram 28 early, before the crowds" to (103u to true), "Pastéis at Manteigaria" to (103u to true),
      "Sunset at Miradouro da Senhora do Monte" to (103u to false), "Book the LX Factory brunch" to (103u to false),
      "Pack" to (2u to null), "Linen shirt" to (100u to null), "Walking shoes" to (100u to null),
      "Ask Rita about the tile museum; she went last May and loved the azulejo rooms." to (null to null),
    )
    var at = 0u
    val spans = lines.mapNotNull { (line, s) ->
      val (style, checked) = s
      val span = style?.let { NSpan(at, line.length.toUInt() + 1u, it, 0u, checked, false, false, false, false, null, null, false, null) }
      at += line.length.toUInt() + 1u
      span
    }
    return NDoc(guid, "f-travel", lines[0].first, lines.joinToString("\n") { it.first }, spans, pinned = true, locked = false, editable = true, modifiedAt = epoch(0, 8, 12))
  }
  override fun noteAttachment(id: String): NAttachment = throw UnsupportedOperationException()
  override fun noteUnlock(guid: String, password: String?): NUnlock = when (password) {
    "demo" -> NUnlock.Opened(
      NDoc(guid, null, "Gift ideas", "Gift ideas\nRita: the azulejo tile book\nDad: a good bread knife", listOf(NSpan(0u, 11u, 0u, 0u, null, false, false, false, false, null, null, false, null)), pinned = false, locked = true, editable = false, modifiedAt = epoch(20)),
    )
    null -> NUnlock.Password(null)
    else -> NUnlock.Password("the dog's name")
  }
  override fun notesLockNow() {}

  // Reminders
  private val lists = listOf(
    RList("l-home", "Home", "#34C759", 5u),
    RList("l-groceries", "Groceries", "#FF9500", 7u),
    RList("l-work", "Work", "#007AFF", 4u),
    RList("l-trip", "Lisbon trip", "#AF52DE", 3u),
  )
  override fun reminderLists() = if (empty) emptyList() else lists
  override fun reminderCounts() = if (empty) RCounts(0u, 0u, 0u, 0u, 0u) else RCounts(4u, 9u, 2u, 19u, 31u)
  override fun reminders(view: RView): List<RItem> = if (empty) emptyList() else listOf(
    RItem("r1", "l-groceries", "Oat milk", null, null, false, false, 0, null, null, false),
    RItem("r2", "l-groceries", "Lemons", "Unwaxed, for the dal", null, false, false, 0, null, null, false),
    RItem("r3", "l-groceries", "Sourdough flour", null, epoch(0, 18, 0), false, true, 5, null, null, false),
    RItem("r4", "l-groceries", "Coffee beans", null, epoch(-1, 0, 0), true, false, 0, null, null, true),
    RItem("r5", "l-groceries", "Basil", null, epoch(2, 0, 0), true, false, 1, null, null, false),
    RItem("r6", "l-groceries", "Parmesan", null, null, false, false, 0, null, "r5", false),
    RItem("r7", "l-groceries", "Eggs", null, null, false, false, 0, null, null, false),
  )
  override fun reminderTick(guid: String, done: Boolean) {}

  // Photos
  private val photoIds = (0 until 60).map { "p$it" }
  override fun photoIndex(view: PView): PIndex {
    if (empty) return PIndex(emptyList(), emptyList(), ByteArray(0))
    val ids = if (view is PView.Library) photoIds else photoIds.take(9)
    val taken = ids.indices.map { epoch(it.toLong() * 3, 12, 0) }
    // A video every eleventh, a favourite every seventh.
    val marks = ByteArray(ids.size) { i -> ((if (i % 11 == 3) 1 else 0) or (if (i % 7 == 2) 4 else 0)).toByte() }
    return PIndex(ids, taken, marks)
  }
  override fun photoAlbums() = if (empty) emptyList() else listOf(
    PAlbum("a1", "Lisbon", false, null), PAlbum("a2", "Family", false, null),
    PAlbum("a3", "Recipes", false, null), PAlbum("a4", "Screens", false, null),
  )
  override fun photoSharedAlbums() = if (empty) emptyList() else listOf(PSharedAlbum("s1", "Summer 2026", 48u, "p4", false))
  override fun photoLibrary() = PLibraryChoice(PLibrary.BOTH, false)
  override fun photoFile(id: String, size: PSize, path: String): Boolean {
    picture(id.removePrefix("p").toIntOrNull() ?: 0, if (size == PSize.MEDIUM) 900 else 240, File(path))
    return true
  }

  // Drive
  override fun driveRoot() = "root"
  override fun driveSpace(): List<ULong> = listOf(38_400_000_000uL, 50_000_000_000uL)
  override fun driveSearch(query: String) = emptyList<DItem>()
  override fun driveChildren(folder: String, fresh: Boolean): List<DItem> = if (empty || folder != "root") emptyList() else listOf(
    DItem("d1", "root", "Documents", true, null, epoch(2), 24, null),
    DItem("d2", "root", "Desktop", true, null, epoch(1), 8, null),
    DItem("d3", "root", "Keynote", true, null, epoch(9), 3, null),
    DItem("d4", "root", "Lisbon itinerary.pdf", false, 2_400_000, epoch(0, 9, 5), null, null),
    DItem("d5", "root", "Budget 2027.numbers", false, 380_000, epoch(4), null, null),
    DItem("d6", "root", "Sunset.heic", false, 3_100_000, epoch(16), null, null),
    DItem("d7", "root", "Voice memo.m4a", false, 820_000, epoch(30), null, null),
  )

  companion object {
    /** A made-up photo: a sky, a sun and hills, in one of a few palettes. */
    fun picture(seed: Int, px: Int, out: File) {
      val skies = listOf(
        intArrayOf(0xFF8EC5FC.toInt(), 0xFFE0C3FC.toInt(), 0xFF3A6073.toInt()),
        intArrayOf(0xFFFFB88C.toInt(), 0xFFDE6262.toInt(), 0xFF2C3E50.toInt()),
        intArrayOf(0xFF74EBD5.toInt(), 0xFF9FACE6.toInt(), 0xFF355C7D.toInt()),
        intArrayOf(0xFFF6D365.toInt(), 0xFFFDA085.toInt(), 0xFF5D4157.toInt()),
        intArrayOf(0xFFA1C4FD.toInt(), 0xFFC2E9FB.toInt(), 0xFF3B6E4F.toInt()),
        intArrayOf(0xFF2B5876.toInt(), 0xFF4E4376.toInt(), 0xFF0F2027.toInt()),
      )
      val (top, bottom, land) = skies[seed % skies.size].let { Triple(it[0], it[1], it[2]) }
      val b = Bitmap.createBitmap(px, px, Bitmap.Config.ARGB_8888)
      val c = Canvas(b)
      val p = Paint(Paint.ANTI_ALIAS_FLAG)
      p.shader = LinearGradient(0f, 0f, 0f, px.toFloat(), top, bottom, Shader.TileMode.CLAMP)
      c.drawRect(0f, 0f, px.toFloat(), px.toFloat(), p)
      p.shader = null
      p.color = 0xCCFFFFFF.toInt()
      c.drawCircle(px * (0.25f + (seed % 5) * 0.12f), px * 0.32f, px * 0.08f, p)
      for (layer in 0..1) {
        p.color = if (layer == 0) (land and 0x00FFFFFF) or 0x99000000.toInt() else land
        val path = Path()
        path.moveTo(0f, px * (0.62f + layer * 0.1f))
        val k = (seed * 37 + layer * 13) % 7
        path.cubicTo(px * 0.3f, px * (0.45f + k * 0.02f), px * 0.6f, px * (0.8f - k * 0.02f), px.toFloat(), px * (0.55f + layer * 0.12f))
        path.lineTo(px.toFloat(), px.toFloat()); path.lineTo(0f, px.toFloat()); path.close()
        c.drawPath(path, p)
      }
      out.parentFile?.mkdirs()
      out.outputStream().use { b.compress(Bitmap.CompressFormat.JPEG, 90, it) }
    }
  }
}
