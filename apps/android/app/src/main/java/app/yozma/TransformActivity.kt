package app.yozma

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import app.yozma.core.TransformItem
import app.yozma.ui.I18n
import app.yozma.ui.Yozma
import app.yozma.ui.t

/**
 * Android's text-selection menu, in any app: select text, choose "Yozma", pick an edit. The
 * result replaces the selection where the app allows it, and is copied where it does not. No
 * accessibility service is involved: the app hands the text over and takes it back itself.
 */
class TransformActivity : ComponentActivity() {
    private var status by mutableStateOf<String?>(null)
    private var busy by mutableStateOf(false)
    private var items by mutableStateOf<List<TransformItem>>(emptyList())
    /** Free, as the account last said: edits by a model are for paid plans. Unknown counts as not. */
    private var free by mutableStateOf(false)
    /** The way to the plans, after an edit by a model was asked for on Free. */
    private var showPlans by mutableStateOf(false)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        I18n.init(this)
        val text = intent.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)?.toString().orEmpty()
        val readOnly = intent.getBooleanExtra(Intent.EXTRA_PROCESS_TEXT_READONLY, false)
        if (text.isBlank()) {
            finish()
            return
        }
        Core.run(this, { it.transforms() }) { result -> result.onSuccess { items = it } }
        Core.run(this, { it.account() }) { result -> result.onSuccess { free = it.plan == "free" } }

        setContent {
            Box(
                Modifier
                    .fillMaxSize()
                    .background(Color.Black.copy(alpha = 0.35f))
                    .clickable(enabled = !busy) { finish() },
                contentAlignment = Alignment.BottomCenter,
            ) {
                Column(
                    Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp))
                        .background(Yozma.Paper)
                        // A tap on the sheet itself must not close it.
                        .clickable(enabled = false) {}
                        .navigationBarsPadding()
                        .padding(20.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text(t("transform.title"), style = Yozma.Heading)
                    Text(text, style = Yozma.Small, maxLines = 2)
                    Spacer(Modifier.height(8.dp))
                    items.forEach { item ->
                        Text(
                            if (free && item.needsModel) "🔒 " + label(item) else label(item),
                            style = Yozma.Label.copy(color = if (busy) Yozma.Muted else Yozma.Ink),
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(12.dp))
                                .clickable(enabled = !busy) { run(item, text, readOnly) }
                                .padding(vertical = 14.dp, horizontal = 8.dp),
                        )
                    }
                    status?.let {
                        Spacer(Modifier.height(8.dp))
                        Text(it, style = Yozma.Body.copy(color = Yozma.Green))
                    }
                    if (showPlans) {
                        Text(
                            t("settings.plans"),
                            style = Yozma.Label.copy(color = Yozma.Green),
                            modifier = Modifier
                                .clickable { startActivity(Intent(Intent.ACTION_VIEW, android.net.Uri.parse("https://yozma.app/#pricing"))) }
                                .padding(vertical = 8.dp),
                        )
                    }
                }
            }
        }
    }

    private fun label(item: TransformItem) = when (item.key) {
        "script" -> t("transform.script")
        "alphabet" -> t("transform.alphabet")
        "polish" -> t("transform.polish")
        "formal" -> t("transform.formal")
        else -> item.name
    }

    private fun run(item: TransformItem, text: String, readOnly: Boolean) {
        // Edits by a model are for paid plans; the backend says so too, should this be out of date.
        if (free && item.needsModel) {
            status = t("transform.locked")
            showPlans = true
            return
        }
        showPlans = false
        busy = true
        status = if (!item.needsModel) null else t("transform.working")
        Core.run(this, { it.runTransform(item.key, text) }) { result ->
            busy = false
            result.onSuccess { edited ->
                if (readOnly) {
                    getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Yozma", edited))
                    status = t("transform.copied")
                } else {
                    setResult(RESULT_OK, Intent().putExtra(Intent.EXTRA_PROCESS_TEXT, edited))
                    finish()
                }
            }.onFailure {
                Diag.log("Transform bo'lmadi: ${it.javaClass.simpleName}")
                if (it is app.yozma.core.MobileException.PlanRequired) {
                    free = true
                    showPlans = true
                    status = t("transform.locked")
                } else {
                    status = t("transform.failed")
                }
            }
        }
    }
}
