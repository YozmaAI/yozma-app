package app.yozma

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SharedAudioTest {
    @Test
    fun telegramVoiceMessagesAndOtherAudioAreTaken() {
        assertTrue(SharedAudio.isAudio("audio/ogg"))
        assertTrue(SharedAudio.isAudio("audio/*"))
        assertTrue(SharedAudio.isAudio("Audio/MPEG"))
        assertTrue(SharedAudio.isAudio("application/ogg"))
        assertFalse(SharedAudio.isAudio("image/jpeg"))
        assertFalse(SharedAudio.isAudio("text/plain"))
        assertFalse(SharedAudio.isAudio(null))
    }

    @Test
    fun oneFileGoesToTextTheFirstOfSeveral() {
        assertEquals("a", SharedAudio.pick(SharedAudio.SEND, "audio/ogg", "a", null))
        assertEquals("b", SharedAudio.pick(SharedAudio.SEND_MULTIPLE, "audio/*", null, listOf("b", "c")))
        assertNull(SharedAudio.pick(SharedAudio.SEND_MULTIPLE, "audio/*", null, emptyList<String>()))
        assertNull(SharedAudio.pick(SharedAudio.SEND, "image/png", "a", null))
        assertNull(SharedAudio.pick("android.intent.action.VIEW", "audio/ogg", "a", null))
    }

    @Test
    fun aFreePlanSeesThePlansAndSetupComesFirst() {
        assertEquals(SharedAudio.Route.WAIT, SharedAudio.route(onboarded = false, filesOnPlan = true))
        assertEquals(SharedAudio.Route.PLANS, SharedAudio.route(onboarded = true, filesOnPlan = false))
        assertEquals(SharedAudio.Route.TRANSCRIBE, SharedAudio.route(onboarded = true, filesOnPlan = true))
        // Not known yet: the core asks the plan before it reads anything.
        assertEquals(SharedAudio.Route.TRANSCRIBE, SharedAudio.route(onboarded = true, filesOnPlan = null))
    }
}
