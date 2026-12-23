package app.yozma.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * The tabs' own signs along the bottom, drawn as one family: thin round lines on a 24-unit grid, in
 * the manner of the app's letters. Each says what its tab holds. They are tinted where they are used.
 */
object TabIcons {
    private fun icon(name: String, vararg paths: String): ImageVector {
        val builder = ImageVector.Builder(name = name, defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f)
        for (path in paths) {
            builder.addPath(
                pathData = addPathNodes(path),
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.8f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            )
        }
        return builder.build()
    }

    /** A house with its door. */
    val Home: ImageVector by lazy {
        icon("home", "M4,10.8L12,4l8,6.8V18.5a1.7,1.7 0 0 1 -1.7,1.7H5.7A1.7,1.7 0 0 1 4,18.5z", "M9.6,20.2v-5.6h4.8v5.6")
    }

    /** An open book. */
    val Dictionary: ImageVector by lazy {
        icon("dictionary", "M12,6.6C10.2,5.3 7.8,4.8 4,4.8v13c3.8,0 6.2,0.5 8,1.8c1.8,-1.3 4.2,-1.8 8,-1.8v-13c-3.8,0 -6.2,0.5 -8,1.8z", "M12,6.6v13")
    }

    /** A bolt: a word said, and the whole text is there. */
    val Snippets: ImageVector by lazy { icon("snippets", "M13.2,3.8L5.6,13.4h5.6l-0.9,6.8l7.9,-9.8h-5.7z") }

    /** A sheet with its lines. */
    val Notes: ImageVector by lazy {
        icon(
            "notes",
            "M7,3.8h10a2,2 0 0 1 2,2v12.4a2,2 0 0 1 -2,2H7a2,2 0 0 1 -2,-2V5.8a2,2 0 0 1 2,-2z",
            "M8.7,8.6h6.6", "M8.7,12h6.6", "M8.7,15.4h3.8",
        )
    }

    /** A voice, which is what the files are. */
    val Files: ImageVector by lazy { icon("files", "M4.4,10.4v3.2", "M8.2,7.2v9.6", "M12,4.2v15.6", "M15.8,8v8", "M19.6,10.6v2.8") }
}
