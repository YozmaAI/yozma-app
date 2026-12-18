package app.yozma

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The same rules as the desktop's invite.test.ts. */
class InvitesTest {
    private val day = 24L * 60 * 60 * 1000
    private val now = 100 * day

    @Test
    fun theScreenOpensOnTheFirstVisitThenWeekly() {
        assertTrue(Invites.due(true, "words", false, null, now))
        assertFalse(Invites.due(true, "words", false, now - 6 * day, now))
        assertTrue(Invites.due(true, "words", false, now - 7 * day, now))
    }

    @Test
    fun neverWhileOffOrOnceThePlusWeekIsEarned() {
        assertFalse(Invites.due(false, "words", false, null, now))
        assertFalse(Invites.due(true, "plus_trial", true, null, now))
        assertTrue(Invites.due(true, "plus_trial", false, null, now))
        // In words mode the trial flag means nothing.
        assertTrue(Invites.due(true, "words", true, null, now))
    }

    @Test
    fun theInvitePhraseIsFoundWhateverTheSpacing() {
        assertTrue(Invites.isInviteTrigger("mening Yozma taklifim"))
        assertTrue(Invites.isInviteTrigger("  Mening   yozma TAKLIFIM "))
        assertFalse(Invites.isInviteTrigger("mening taklifim"))
    }
}
