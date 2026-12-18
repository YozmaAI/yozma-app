package app.yozma

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Build
import kotlin.math.abs

/**
 * The microphone at 16 kHz mono, the format the desktop app sends. Every tenth of a second it
 * hands a chunk to `onChunk` and keeps nothing itself.
 *
 * Android does not refuse a background app the microphone: it hands it silence, and from API 29 it
 * says so. `onSilenced` fires once if that happens, so the dictation can fail with the truth
 * instead of sending silence to the server.
 */
class Recorder(private val onChunk: (ShortArray) -> Unit, private val onSilenced: () -> Unit) {
    private var record: AudioRecord? = null
    private var thread: Thread? = null
    @Volatile private var running = false
    @Volatile var peak = 0
        private set
    var error: String? = null
        private set

    @SuppressLint("MissingPermission") // Checked by the caller; a SecurityException is caught below.
    fun start(): Boolean {
        peak = 0
        error = null
        val minBuffer = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
        if (minBuffer <= 0) {
            error = "getMinBufferSize=$minBuffer"
            return false
        }
        val created = try {
            AudioRecord(
                MediaRecorder.AudioSource.VOICE_RECOGNITION,
                RATE,
                AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT,
                maxOf(minBuffer, CHUNK * 2 * 4),
            )
        } catch (e: Exception) {
            error = "AudioRecord: ${e.javaClass.simpleName}"
            return false
        }
        if (created.state != AudioRecord.STATE_INITIALIZED) {
            error = "AudioRecord holati ${created.state}"
            created.release()
            return false
        }
        try {
            created.startRecording()
        } catch (e: Exception) {
            error = "startRecording: ${e.javaClass.simpleName}"
            created.release()
            return false
        }
        if (created.recordingState != AudioRecord.RECORDSTATE_RECORDING) {
            error = "recordingState=${created.recordingState}"
            created.release()
            return false
        }
        record = created
        running = true
        thread = Thread({ loop(created) }, "yozma-mic").also { it.start() }
        return true
    }

    private fun loop(source: AudioRecord) {
        val buffer = ShortArray(CHUNK)
        var chunks = 0
        while (running) {
            val read = source.read(buffer, 0, buffer.size)
            if (read <= 0) {
                if (read < 0) error = "read=$read"
                continue
            }
            for (i in 0 until read) {
                val value = abs(buffer[i].toInt())
                if (value > peak) peak = value
            }
            onChunk(buffer.copyOf(read))
            chunks++
            // Asked once the stream is flowing: before that there may be no configuration yet.
            if (chunks == 3 && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q &&
                source.activeRecordingConfiguration?.isClientSilenced == true
            ) {
                onSilenced()
            }
        }
        buffer.fill(0)
    }

    fun stop() {
        running = false
        thread?.join(500)
        thread = null
        record?.let {
            try {
                it.stop()
            } catch (_: Exception) {
            }
            it.release()
        }
        record = null
    }

    companion object {
        const val RATE = 16_000
        /** A tenth of a second. */
        const val CHUNK = 1_600
    }
}
