package doppio.android.ui

import android.annotation.SuppressLint
import android.content.Context
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import doppio.android.R
import doppio.android.api.Anchor
import doppio.android.api.Ink
import doppio.android.api.ReadingPosition
import doppio.android.api.WireJson
import doppio.android.store.IMAGES
import doppio.android.store.Images
import doppio.android.sync.Body
import java.io.InputStream
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

@Serializable
data class PageNotice(
    val text: String,
    val hint: String? = null,
    val failed: Boolean = false,
    /** There is an original page to open instead. A file has none. */
    val original: Boolean = false,
)

@Serializable
data class PageBody(val document: String, val contentId: Long)

@Serializable
data class PageMark(val id: String, val quote: String, val anchor: Anchor?, val color: Ink)

/** Sizes are in dp, which the page knows as CSS pixels. */
@Serializable
data class Look(val theme: String, val size: String, val width: String, val fontScale: Float, val top: Float, val bottom: Float)

/** A place in the text, in UTF-16 units, and how far below the reading line it was. */
@Serializable
data class Line(val offset: Int, val below: Float)

@Serializable
data class Start(
    val highlight: String? = null,
    val line: Line? = null,
    val progress: Double = 0.0,
    val position: ReadingPosition? = null,
)

/** What the page shows. `reader/reader.ts` reads it. */
@Serializable
data class PageState(
    val title: String,
    val byline: List<String>,
    val feed: String?,
    val tags: List<String>,
    val notice: PageNotice?,
    val body: PageBody?,
    /** A book or a PDF, where progress is a place in the text. In an article it is how far the page was scrolled. */
    val book: Boolean,
    val highlights: List<PageMark>,
    val next: String?,
    val archivable: Boolean,
    val look: Look,
    val start: Start,
)

/** Selected text, ready to become a highlight. */
@Serializable
data class Picked(val quote: String, val anchor: Anchor)

/** What the page says. */
@Serializable
sealed interface PageEvent {
    @Serializable @SerialName("ready") data object Ready : PageEvent
    @Serializable @SerialName("started") data class Started(val progress: Double? = null, val searchable: Boolean = false) : PageEvent
    @Serializable @SerialName("matches") data class Matches(val position: Int, val total: Int) : PageEvent
    @Serializable @SerialName("scroll") data class Scroll(
        val progress: Double,
        val tucked: Boolean,
        val past: Boolean,
        val readingContentId: Long? = null,
    ) : PageEvent
    /** `progress` is only known in a book. */
    @Serializable @SerialName("line") data class At(
        val line: Line? = null,
        val progress: Double? = null,
        val position: ReadingPosition? = null,
        val length: Int = 0,
    ) : PageEvent
    @Serializable @SerialName("selection") data class Selection(val picked: Picked? = null) : PageEvent
    /** To highlight the selection or the paragraph the keyboard is at. `made` is a highlight that is there already. */
    @Serializable @SerialName("take") data class Take(val picked: Picked? = null, val note: Boolean, val made: String? = null) : PageEvent
    @Serializable @SerialName("mark") data class Mark(val id: String) : PageEvent
    @Serializable @SerialName("unplaced") data class Unplaced(val ids: Set<String>) : PageEvent
    @Serializable @SerialName("feed") data object Feed : PageEvent
    @Serializable @SerialName("tags") data object Tags : PageEvent
    @Serializable @SerialName("imageFailed") data class ImageFailed(val path: String) : PageEvent
    @Serializable @SerialName("refetch") data object Refetch : PageEvent
    @Serializable @SerialName("original") data object Original : PageEvent
    @Serializable @SerialName("archive") data object Archive : PageEvent
    @Serializable @SerialName("next") data object Next : PageEvent
    @Serializable @SerialName("end") data object End : PageEvent
}

/** A name that belongs to no server. Every request to it is answered here. */
private const val HOST = "appassets.androidplatform.net"

/**
 * The page an article is read on. It has no network: its script, its fonts, the text and the
 * pictures all come from this device, and a picture that is not here yet comes through `Images`.
 */
@SuppressLint("SetJavaScriptEnabled", "ViewConstructor")
class Page(
    context: Context,
    private val images: Images,
    private val browse: (String) -> Unit,
    /** Android took away the process that draws the page. This view is dead and another has to take its place. */
    private val gone: () -> Unit,
    private val hear: (PageEvent) -> Unit,
) : WebView(context) {
    private val texts = ConcurrentHashMap<String, String>()

    init {
        settings.javaScriptEnabled = true
        settings.allowFileAccess = false
        settings.allowContentAccess = false
        settings.textZoom = 100
        settings.setSupportZoom(false)
        settings.isAlgorithmicDarkeningAllowed = false
        webViewClient = Client()
    }

    fun start(): Boolean {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) return false
        WebViewCompat.addWebMessageListener(this, "native", setOf("https://$HOST")) { _, message, _, isMainFrame, _ ->
            if (isMainFrame) message.data?.let { hear(WireJson.decodeFromString<PageEvent>(it)) }
        }
        loadUrl("https://$HOST/index.html")
        return true
    }

    fun show(state: PageState, body: Body.Ready?) {
        if (body != null) texts[pathOf(state.body!!)] = body.html
        run("show(${WireJson.encodeToString(state)})")
    }

    fun resume(position: ReadingPosition) = run("resume(${WireJson.encodeToString(position)})")
    fun jump(highlight: String) = run("jump(${WireJson.encodeToString(highlight)})")
    fun find(query: String?, by: Int = 0) = run("find(${WireJson.encodeToString(query)},$by)")
    fun turnPage(by: Int) = run("turnPage($by)")
    fun stepBlock(by: Int) = run("stepBlock($by)")
    fun take(note: Boolean) = run("take($note)")
    fun deselect() = run("deselect()")

    /** JSON may hold two characters that end a line in a script. */
    private fun run(call: String) =
        evaluateJavascript("doppio.${call.replace("\u2028", "\\u2028").replace("\u2029", "\\u2029")}", null)

    private fun pathOf(body: PageBody) = "/article/${body.document}/${body.contentId}"

    private inner class Client : WebViewClient() {
        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            if (request.hasGesture()) browse(request.url.toString())
            return true
        }

        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            gone()
            return true
        }

        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse {
            val path = request.url.path.orEmpty()
            val found = if (request.url.host == HOST) answer(path, request.url.encodedPath.orEmpty()) else null
            return found ?: WebResourceResponse("text/plain", "utf-8", 404, "Not here", emptyMap(), "".byteInputStream())
        }

        private fun answer(path: String, encoded: String): WebResourceResponse? = when {
            path in ASSETS -> response(ASSETS.getValue(path), context.assets.open("reader$path"))
            path in FONTS -> response("font/ttf", context.resources.openRawResource(FONTS.getValue(path)))
            path.startsWith("/article/") -> texts[path]?.let { response("text/plain", it.byteInputStream()) }
            encoded.startsWith(IMAGES) -> runBlocking { images.open(encoded) }?.let { response("image/*", it.inputStream()) }
            else -> null
        }

        private fun response(type: String, data: InputStream) = WebResourceResponse(type, "utf-8", data)
    }

    private companion object {
        val ASSETS = mapOf("/index.html" to "text/html", "/reader.js" to "text/javascript", "/reader.css" to "text/css")
        val FONTS: Map<String, Int> = mapOf(
            "/font/literata.ttf" to R.font.literata,
            "/font/literata_italic.ttf" to R.font.literata_italic,
            "/font/schibsted_grotesk.ttf" to R.font.schibsted_grotesk,
        )
    }
}
