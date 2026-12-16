package io.github.yashwanthkamireddi.skykeep.ui

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import org.w3c.dom.Element

/**
 * Skykeep speaks the desktop's seven languages on Android too. A word added in English but missing
 * in German would show English in the middle of a German screen, and a translation that lost its
 * %1$d would crash or show the wrong number. Every key in values/strings.xml must be in each
 * language, with the same placeholders, and no language may keep a key English no longer has.
 */
class StringsParityTest {
  private val res = File("src/main/res")
  private val locales = listOf("de", "es", "fr", "in", "zh-rCN", "zh-rTW")

  /** One file's strings and plurals: key to the placeholders of each text it can show. */
  private class Table(val strings: Map<String, String>, val plurals: Map<String, Map<String, String>>)

  private fun read(dir: String): Table {
    val file = File(res, "$dir/strings.xml")
    assertTrue("$file is missing", file.isFile)
    val doc = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(file)
    val strings = linkedMapOf<String, String>()
    val plurals = linkedMapOf<String, Map<String, String>>()
    val root = doc.documentElement
    for (i in 0 until root.childNodes.length) {
      val e = root.childNodes.item(i) as? Element ?: continue
      if (e.getAttribute("translatable") == "false") continue
      val name = e.getAttribute("name")
      when (e.tagName) {
        "string" -> assertTrue("$dir: $name twice", strings.put(name, e.textContent) == null)
        "plurals" -> {
          val items = linkedMapOf<String, String>()
          val list = e.getElementsByTagName("item")
          for (j in 0 until list.length) {
            val item = list.item(j) as Element
            items[item.getAttribute("quantity")] = item.textContent
          }
          assertTrue("$dir: plural $name has no \"other\"", "other" in items)
          assertTrue("$dir: $name twice", plurals.put(name, items) == null)
        }
      }
    }
    return Table(strings, plurals)
  }

  /** %1$s, %2$d, %% … in order of number, so a translation may move them in its sentence. */
  private fun placeholders(text: String): List<String> =
    Regex("""%(\d+\$)?[-#+ 0,(]*\d*(\.\d+)?[a-zA-Z%]""").findAll(text).map { it.value }.filter { it != "%%" }.sorted().toList()

  @Test
  fun everyLanguageHasEveryKeyWithTheSamePlaceholders() {
    val base = read("values")
    val problems = mutableListOf<String>()
    for (text in base.strings.values + base.plurals.values.flatMap { it.values }) {
      // Two bare %s in one text can't be reordered by a translation: number them.
      if (Regex("""%[sd]""").findAll(text).count() > 1) problems += "values: number the placeholders in \"$text\""
    }
    for (locale in locales) {
      val dir = "values-$locale"
      val t = read(dir)
      for ((key, text) in base.strings) {
        val other = t.strings[key]
        if (other == null) problems += "$dir: missing string $key"
        else if (placeholders(other) != placeholders(text)) problems += "$dir: $key has ${placeholders(other)}, English has ${placeholders(text)}"
      }
      for ((key, items) in base.plurals) {
        val other = t.plurals[key]
        if (other == null) { problems += "$dir: missing plural $key"; continue }
        val want = placeholders(items.getValue("other"))
        if (placeholders(other.getValue("other")) != want) problems += "$dir: plural $key (other) has ${placeholders(other.getValue("other"))}, English has $want"
        for ((q, text) in other) if (!want.containsAll(placeholders(text))) problems += "$dir: plural $key ($q) has a placeholder English hasn't"
      }
      for (key in t.strings.keys - base.strings.keys) problems += "$dir: $key is no longer in English"
      for (key in t.plurals.keys - base.plurals.keys) problems += "$dir: plural $key is no longer in English"
    }
    if (problems.isNotEmpty()) fail(problems.joinToString("\n"))
  }

  /** The languages Android 13 offers in Settings are exactly the ones translated. */
  @Test
  fun theLanguageListMatchesTheTranslations() {
    val doc = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(File(res, "xml/locales_config.xml"))
    val list = doc.getElementsByTagName("locale")
    val named = (0 until list.length).map { (list.item(it) as Element).getAttribute("android:name") }
    val folders = locales.map { it.replace("-r", "-").replace("in", "id") }
    assertEquals(listOf("en") + folders, named)
  }
}
