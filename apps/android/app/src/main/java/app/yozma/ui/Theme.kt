package app.yozma.ui

import android.content.res.Configuration
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import app.yozma.R

/**
 * Yozma's look, the same as the site and the desktop Hub (apps/site/src/styles/site.css): four
 * colours and no others, green, ink, clay and paper. Every other shade here is one of them mixed
 * with another. Onest for everything written; Lora in italics only for a spoken word.
 */
object Yozma {
    val Green = Color(0xFF1E4D38)
    /** The site's --green-deep: the dictation pill and the dark rooms. */
    val BarGreen = Color(0xFF153A2A)
    /** Paper, under its old name: what sits on green. */
    val Cream = Color(0xFFFDFBF7)
    /** Kept for what is alive: the voice, the caret, a correction. */
    val Clay = Color(0xFFD96B43)
    /** Green at 9% on paper, for chosen things and light accents. */
    val GreenSoft = Color(0xFFE9EBE6)
    /** Cards and fields. */
    val Paper = Color(0xFFFDFBF7)
    /** Behind the cards, the site's --paper-2. */
    val Backdrop = Color(0xFFF5F2EA)
    /** A card that needs attention: clay at 10% on paper. */
    val Notice = Color(0xFFF9EDE5)
    val Ink = Color(0xFF111111)
    val Muted = Color(0xFF5D5C57)
    val Faint = Color(0xFF8B8A85)
    val Line = Color(0xFFE5E3E0)
    val LineStrong = Color(0xFFCECCC9)

    val Sans = FontFamily(
        Font(R.font.onest_regular, FontWeight.Normal),
        Font(R.font.onest_semibold, FontWeight.SemiBold),
    )

    /** Lora under a name of its own, as its licence asks of a modified copy (tools/android/fonts.py). */
    val Serif = FontFamily(
        Font(R.font.serif_medium, FontWeight.Medium),
        Font(R.font.serif_medium_italic, FontWeight.Medium, FontStyle.Italic),
    )

    // Headlines are Onest 600 drawn tight, as on the site.
    val Title = TextStyle(fontFamily = Sans, fontWeight = FontWeight.SemiBold, fontSize = 32.sp, lineHeight = 38.sp, letterSpacing = (-0.04).em, color = Ink)
    val Heading = TextStyle(fontFamily = Sans, fontWeight = FontWeight.SemiBold, fontSize = 24.sp, lineHeight = 30.sp, letterSpacing = (-0.032).em, color = Ink)
    val Subheading = TextStyle(fontFamily = Sans, fontWeight = FontWeight.SemiBold, fontSize = 19.sp, lineHeight = 24.sp, letterSpacing = (-0.02).em, color = Ink)
    val Body = TextStyle(fontFamily = Sans, fontSize = 16.sp, lineHeight = 24.sp, color = Ink)
    val Small = TextStyle(fontFamily = Sans, fontSize = 13.sp, lineHeight = 18.sp, color = Muted)
    val Label = TextStyle(fontFamily = Sans, fontWeight = FontWeight.SemiBold, fontSize = 16.sp, color = Ink)
    /** Small capitals over a group of settings. */
    val Overline = TextStyle(fontFamily = Sans, fontWeight = FontWeight.SemiBold, fontSize = 12.sp, letterSpacing = 0.8.sp, color = Faint)
}

/** The main action: a green pill with paper text, as on the site. */
@Composable
fun PrimaryButton(text: String, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Box(
        modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .clip(RoundedCornerShape(50))
            .background(Yozma.Green)
            .clickable(onClick = onClick)
            .padding(horizontal = 20.dp, vertical = 14.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(text, style = Yozma.Label.copy(color = Yozma.Cream))
    }
}

@Composable
fun SecondaryButton(text: String, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Box(
        modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .clip(RoundedCornerShape(50))
            .background(Yozma.Paper)
            .border(BorderStroke(1.dp, Yozma.LineStrong), RoundedCornerShape(50))
            .clickable(onClick = onClick)
            .padding(horizontal = 20.dp, vertical = 14.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(text, style = Yozma.Label.copy(color = Yozma.Green))
    }
}

/**
 * The paper backdrop every screen sits on. Setup screens used to draw ribbons across the top; the
 * new look has no decoration without a job, so `ribbons` is accepted and no longer draws anything.
 */
@Composable
fun Backdrop(@Suppress("UNUSED_PARAMETER") ribbons: Boolean = false, content: @Composable BoxScope.() -> Unit) {
    Box(Modifier.fillMaxSize().background(Yozma.Backdrop)) {
        content()
    }
}

/** Whether the keyboard is up. Asked this way a screen is laid out again when it comes or goes, not at every step of its slide. */
@Composable
fun keyboardUp(): Boolean {
    val ime = WindowInsets.ime
    val density = LocalDensity.current
    return remember(ime, density) { derivedStateOf { ime.getBottom(density) > 0 } }.value
}

/** The keyboard is up and the phone lies on its side: there is room for the field being written in, and nothing else. */
@Composable
fun cramped(): Boolean = keyboardUp() && LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE

/** A paper card with a hairline edge and the site's 16 dp corners. */
@Composable
fun CardBox(
    modifier: Modifier = Modifier,
    color: Color = Yozma.Paper,
    padding: Dp = 18.dp,
    onClick: (() -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val shape = RoundedCornerShape(16.dp)
    Column(
        modifier
            .fillMaxWidth()
            .clip(shape)
            .background(color)
            .border(1.dp, if (color == Yozma.Paper) Yozma.Line else color, shape)
            .let { if (onClick != null) it.clickable(onClick = onClick) else it }
            .padding(padding),
        content = content,
    )
}

/**
 * A painting across the top of a page, from the same set as the site, with paper words on a green
 * shade at its left. The subject sits on the right and stays in view.
 */
@Composable
fun Banner(image: Int, title: String, body: String? = null, modifier: Modifier = Modifier, extra: @Composable ColumnScope.() -> Unit = {}) {
    Box(
        modifier
            .fillMaxWidth()
            .heightIn(min = 150.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(Yozma.BarGreen),
    ) {
        Image(
            painterResource(image),
            contentDescription = null,
            contentScale = ContentScale.Crop,
            alignment = Alignment.CenterEnd,
            modifier = Modifier.matchParentSize(),
        )
        Box(
            Modifier
                .matchParentSize()
                .background(Brush.horizontalGradient(0f to Color(0xD60D241A), 0.6f to Color(0x990D241A), 1f to Color(0x400D241A))),
        )
        Column(Modifier.padding(horizontal = 22.dp, vertical = 20.dp)) {
            Text(title, style = Yozma.Heading.copy(color = Yozma.Paper, fontSize = 26.sp, lineHeight = 32.sp))
            body?.let {
                Spacer(Modifier.height(6.dp))
                Text(it, style = Yozma.Small.copy(color = Yozma.Paper.copy(alpha = 0.86f), fontSize = 14.sp, lineHeight = 20.sp))
            }
            extra()
        }
    }
}

/** A back arrow in a white circle, and the page's name. */
@Composable
fun TopBar(title: String?, onBack: () -> Unit, trailing: @Composable RowScope.() -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        RoundIcon(onClick = onBack) {
            Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = t("common.back").removePrefix("← ").removeSuffix(" →"), tint = Yozma.Ink)
        }
        Text(title.orEmpty(), style = Yozma.Subheading, modifier = Modifier.weight(1f))
        trailing()
    }
}

/** A 44dp white circle for an icon button. */
@Composable
fun RoundIcon(onClick: () -> Unit, icon: @Composable () -> Unit) {
    Box(
        Modifier
            .size(44.dp)
            .clip(CircleShape)
            .background(Yozma.Paper)
            .border(1.dp, Yozma.Line, CircleShape)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { icon() }
}

/** A thin bar that fills with a share of 0..1. */
@Composable
fun Meter(share: Float, track: Color, fill: Color, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().height(6.dp).clip(RoundedCornerShape(3.dp)).background(track)) {
        Box(Modifier.fillMaxWidth(share.coerceIn(0f, 1f)).height(6.dp).clip(RoundedCornerShape(3.dp)).background(fill))
    }
}
