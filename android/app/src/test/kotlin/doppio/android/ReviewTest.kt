package doppio.android

import doppio.android.text.reviewOf
import java.io.File
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.longOrNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

@Serializable
private data class Case(val name: String, val highlights: List<JsonArray>, val goal: Int, val list: List<String>, val done: Int, val more: Int)

class ReviewTest {
    /** The cases of web/src/lib/review.test.ts, in which the day begins at 100. */
    @Test fun `the review of a day is the one the web app shows`() {
        val cases = Json.decodeFromString<List<Case>>(File(System.getProperty("review.cases")!!).readText())
        assertTrue(cases.size > 5)
        for (case in cases) {
            val all = case.highlights.map { (id, document, at, reviewed) ->
                highlight(id.jsonPrimitive.content, document.jsonPrimitive.content, highlightedAt = at.jsonPrimitive.long, reviewedAt = reviewed.jsonPrimitive.longOrNull)
            }
            for (order in listOf(all, all.reversed())) {
                val review = reviewOf(order, start = 100, goal = case.goal)
                assertEquals(case.name, case.list, review.list.map { it.id })
                assertEquals(case.name, case.done to case.more, review.done to review.more)
            }
        }
    }
}
