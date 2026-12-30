package doppio.android.ui

import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** The icons of web/src/ui/Icon.svelte. */
enum class Glyph(private val path: String) {
    INBOX("M3.5 13.5 6.2 5.5h11.6l2.7 8M3.5 13.5V19h17v-5.5M3.5 13.5h5l1 2.2h5l1-2.2h5"),
    LATER("M12 20.5a8.5 8.5 0 1 0 0-17 8.5 8.5 0 0 0 0 17ZM12 7.5V12l3 2"),
    ARCHIVE("M3.5 5h17v4h-17ZM5 9v10h14V9M9.5 13h5"),
    FEED("M5 5.5a13.5 13.5 0 0 1 13.5 13.5M5 11a8 8 0 0 1 8 8M6 18.2h.01"),
    HIGHLIGHTS("m14.5 4.5 5 5-8 8H6.5v-5ZM6.5 20.5h11"),
    SEARCH("M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13ZM15.5 15.5l5 5"),
    FILTER("M3 5h18M6 12h12M10 19h4"),
    RELATED("M9 15l6-6M7.5 11l-2 2a4 4 0 0 0 5.5 5.5l2-2M11 7.5l2-2a4 4 0 0 1 5.5 5.5l-2 2"),
    SETTINGS("M4 7h9M17 7h3M4 17h3M11 17h9M15 4.5v5M9 14.5v5"),
    PLUS("M12 5v14M5 12h14"),
    CHECK("m5 12.5 4.5 4.5L19 7.5"),
    MORE("M4.7 12a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0ZM11.2 12a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0ZM17.7 12a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0Z"),
    CLOSE("m6 6 12 12M18 6 6 18"),
    BACK("m14.5 5-7 7 7 7"),
    CHECKS("m2.5 12.5 4.5 4.5 8.5-9.5M12 17l9.5-9.5"),
    NEXT("m9.5 5 7 7-7 7"),
    NOTE("M5 4.5h14v11H12l-4 4v-4H5ZM8.5 9h7M8.5 12h4"),
    DOWNLOAD("M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5"),
    COPY("M8.5 8.5h11v11h-11ZM15.5 8.5v-4h-11v11h4"),
    TRASH("M5 7h14M9.5 7V4.5h5V7M7 7l.8 12.5h8.4L17 7M10.5 10.5v6M13.5 10.5v6"),
    UP("m6 14.5 6-6 6 6"),
    DOWN("m6 9.5 6 6 6-6"),
    UNSEEN("M12 16.5a4.5 4.5 0 1 0 0-9 4.5 4.5 0 0 0 0 9Z"),
    OPEN("M13.5 4.5h6v6M19.5 4.5l-8 8M17 14v5.5H4.5V7H10"),
    OFFLINE("M4 4l16 16M7.5 9.2A4.5 4.5 0 0 0 8 18h8.8M10 6.8A5.5 5.5 0 0 1 17 11a3.8 3.8 0 0 1 2.8 5.2"),
    TEXT("M3 18.5 8 5.5l5 13M4.7 14h6.6M20.5 18.5v-7M20.5 15a3 3.5 0 1 1-6 0 3 3.5 0 0 1 6 0Z"),
    LIST("M3.5 5h17v14h-17ZM9.5 5v14"),
    TAG("M4.5 12.2V4.5h7.7l7.3 7.3-7.7 7.7ZM8.5 8.5h.01"),
    ;

    val vector: ImageVector by lazy {
        ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).addPath(
            pathData = addPathNodes(path),
            stroke = SolidColor(Color.Black),
            strokeLineWidth = 1.7f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        ).build()
    }
}

/** Without a label, the words next to the icon have to say what it means. */
@Composable
fun Glyph(glyph: Glyph, modifier: Modifier = Modifier, label: String? = null, size: Dp = 22.dp, tint: Color = LocalContentColor.current) =
    Icon(glyph.vector, label, modifier.size(size), tint)
