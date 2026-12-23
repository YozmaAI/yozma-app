package app.yozma.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.yozma.Invites
import app.yozma.core.InviteInfo

/** What a friend's code came to when typed in. */
enum class CodeOutcome { DONE, INVALID, PROBLEM }

/** The short line on the home screen that opens the invite screen. */
@Composable
fun InviteCard(info: InviteInfo, onOpen: () -> Unit) {
    val trial = info.mode == "plus_trial"
    val line = when {
        info.mode == "discount" -> t("invite.cardDiscount", info.discountPercent)
        trial && info.trialGranted -> t("invite.trialDone", info.trialDays)
        trial -> t("invite.cardTrial", minOf(info.qualified, info.trialFriends), info.trialFriends, info.trialDays)
        else -> t("invite.cardBody", spaced(info.rewardWords.toLong()))
    }
    CardBox(Modifier.padding(top = 12.dp), padding = 16.dp, onClick = onOpen) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(t("invite.nav"), style = Yozma.Label)
                Spacer(Modifier.height(2.dp))
                Text(line, style = Yozma.Small.copy(fontSize = 14.sp, lineHeight = 20.sp))
            }
            Text("›", style = Yozma.Label.copy(color = Yozma.Faint, fontSize = 22.sp))
        }
    }
}

/** What inviting friends gives, the link to share, and how far along it is. */
@Composable
fun InviteScreen(state: AppState, actions: Actions) {
    val info = state.invite ?: return
    val trial = info.mode == "plus_trial"
    val discount = info.mode == "discount"
    val words = spaced(info.rewardWords.toLong())

    Column(
        Modifier
            .fillMaxSize()
            .background(Yozma.Backdrop)
            .systemBarsPadding()
            .imePadding(),
    ) {
        TopBar(t("invite.title"), onBack = { state.inviteOpen = false })
        Column(
            Modifier
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp)
                .padding(bottom = 20.dp),
        ) {
            Text(
                when {
                    discount -> t("invite.bodyDiscount", info.discountPercent)
                    trial -> t("invite.bodyTrial", words, info.trialFriends, info.trialDays)
                    else -> t("invite.body", words)
                },
                style = Yozma.Body,
                modifier = Modifier.padding(start = 4.dp, end = 4.dp, top = 4.dp, bottom = 14.dp),
            )

            CardBox(padding = 16.dp) {
                Text(t("invite.linkLabel").uppercase(), style = Yozma.Overline)
                Spacer(Modifier.height(6.dp))
                SelectionContainer {
                    Text(info.link, style = Yozma.Label.copy(color = Yozma.Green), maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
                Spacer(Modifier.height(14.dp))
                PrimaryButton(t("invite.share")) { actions.shareInvite(info.link) }
                Spacer(Modifier.height(10.dp))
                SecondaryButton(t("invite.copy")) { actions.copy(info.link) }
                Spacer(Modifier.height(12.dp))
                Text(t("invite.say", Invites.TRIGGER), style = Yozma.Small.copy(fontSize = 14.sp, lineHeight = 20.sp))
            }

            Spacer(Modifier.height(12.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Stat(info.invited.toString(), t("invite.invited"), Modifier.weight(1f))
                if (discount) {
                    Stat(info.discountBought.toString(), t("invite.bought"), Modifier.weight(1f))
                    Stat(info.discountAvailable.toString(), t("invite.discounts"), Modifier.weight(1f))
                } else {
                    Stat(info.qualified.toString(), t("invite.qualified"), Modifier.weight(1f))
                    Stat(spaced(info.bonusWords.toLong()), t("invite.earned"), Modifier.weight(1f))
                }
            }

            if (discount && info.discountAvailable > 0uL) {
                CardBox(Modifier.padding(top = 12.dp), padding = 16.dp) {
                    Text(t("invite.discountReady", info.discountPercent, info.discountAvailable), style = Yozma.Body)
                }
            }

            if (trial) {
                val progress = minOf(info.qualified, info.trialFriends).toInt()
                CardBox(Modifier.padding(top = 12.dp), padding = 16.dp) {
                    Text(
                        if (info.trialGranted) t("invite.trialDone", info.trialDays)
                        else t("invite.trialProgress", progress, info.trialFriends, info.trialDays, spaced(info.trialWords.toLong())),
                        style = Yozma.Body,
                    )
                    Spacer(Modifier.height(10.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        repeat(info.trialFriends.toInt().coerceIn(0, 10)) { index ->
                            Box(
                                Modifier
                                    .size(12.dp)
                                    .clip(CircleShape)
                                    .background(if (index < progress) Yozma.Green else Yozma.LineStrong),
                            )
                        }
                    }
                }
            }

            Text(t(if (discount) "invite.fineDiscount" else "invite.fine"), style = Yozma.Small, modifier = Modifier.padding(start = 4.dp, end = 4.dp, top = 14.dp))

            if (info.canEnterCode) FriendCode(actions)
        }
    }
}

@Composable
private fun Stat(value: String, label: String, modifier: Modifier) {
    CardBox(modifier, padding = 14.dp) {
        Text(value, style = Yozma.Heading.copy(fontSize = 22.sp), maxLines = 1)
        Spacer(Modifier.height(2.dp))
        Text(label, style = Yozma.Small, maxLines = 2)
    }
}

/** For someone who installed Yozma without the link: a friend's code, typed once in the first days. */
@Composable
private fun FriendCode(actions: Actions) {
    var code by remember { mutableStateOf("") }
    var waiting by remember { mutableStateOf(false) }
    var outcome by remember { mutableStateOf<CodeOutcome?>(null) }

    CardBox(Modifier.padding(top = 16.dp), padding = 16.dp) {
        if (outcome == CodeOutcome.DONE) {
            Text(t("invite.codeDone"), style = Yozma.Body.copy(color = Yozma.Green))
            return@CardBox
        }
        Text(t("invite.codeTitle"), style = Yozma.Label)
        when (outcome) {
            CodeOutcome.INVALID -> Text(t("invite.codeInvalid"), style = Yozma.Small.copy(color = Yozma.Clay), modifier = Modifier.padding(top = 6.dp))
            CodeOutcome.PROBLEM -> Text(t("invite.codeProblem"), style = Yozma.Small.copy(color = Yozma.Clay), modifier = Modifier.padding(top = 6.dp))
            else -> {}
        }
        Spacer(Modifier.height(10.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            OutlinedTextField(
                value = code,
                onValueChange = { code = it.take(32) },
                placeholder = { Text("K7M2QX", style = Yozma.Body.copy(color = Yozma.Faint)) },
                textStyle = Yozma.Body,
                singleLine = true,
                modifier = Modifier.weight(1f),
                shape = RoundedCornerShape(12.dp),
                colors = OutlinedTextFieldDefaults.colors(
                    focusedBorderColor = Yozma.Green,
                    unfocusedBorderColor = Yozma.LineStrong,
                    cursorColor = Yozma.Green,
                    focusedContainerColor = Yozma.Paper,
                    unfocusedContainerColor = Yozma.Paper,
                ),
            )
            Spacer(Modifier.width(10.dp))
            SecondaryButton(t("invite.apply"), Modifier.width(120.dp)) {
                if (code.isNotBlank() && !waiting) {
                    waiting = true
                    outcome = null
                    actions.enterInviteCode(code.trim()) { result ->
                        waiting = false
                        outcome = result
                        if (result == CodeOutcome.DONE) code = ""
                    }
                }
            }
        }
    }
}
