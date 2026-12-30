package doppio.android

import doppio.android.text.reviewOf
import java.io.File
import java.time.LocalDateTime
import java.time.ZoneId
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.longOrNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

@Serializable
private data class Case(val name: String, val highlights: List<JsonArray>, val goal: Int, val list: List<String>, val done: Int, val more: Int, val start: String? = null)

class ReviewTest {
    private fun local(time: String) = LocalDateTime.parse(time).atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()

    @Test fun `the review of a day is the one the web app shows`() {
        val cases = Json.decodeFromString<List<Case>>(File(System.getProperty("review.cases")!!).readText())
        assertTrue(cases.size > 5)
        for (case in cases) {
            val all = case.highlights.map { row ->
                val (id, document, at, reviewed) = row
                val time = reviewed.jsonPrimitive.let { if (it.isString) local(it.content) else it.longOrNull }
                highlight(id.jsonPrimitive.content, document.jsonPrimitive.content, highlightedAt = at.jsonPrimitive.long, reviewedAt = time)
                    .copy(reviewIntervalDays = row.getOrNull(4)?.jsonPrimitive?.int)
            }
            for (order in listOf(all, all.reversed())) {
                val review = reviewOf(order, start = case.start?.let(::local) ?: 100, goal = case.goal)
                assertEquals(case.name, case.list, review.list.map { it.id })
                assertEquals(case.name, case.done to case.more, review.done to review.more)
            }
        }
    }
}
