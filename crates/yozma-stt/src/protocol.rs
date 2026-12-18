//! The Gemini Live wire format, separate from the socket so it can be tested on its own.
//! Field names follow what the official SDK sends for the v1alpha constrained endpoint.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use yozma_core::audio::wipe_samples;
use yozma_core::ports::SttRequest;

pub const ACTIVITY_START: &str = r#"{"realtimeInput":{"activityStart":{}}}"#;
pub const ACTIVITY_END: &str = r#"{"realtimeInput":{"activityEnd":{}}}"#;

/// The transcribe models have no system instruction, so this request is everything they are told.
pub fn transcription_config(request: &SttRequest) -> Value {
    let mut config = json!({
        "mode": request.mode.as_str(),
        "languageCodes": request.language_hints,
    });
    if !request.vocabulary.is_empty() {
        config["customVocabulary"] = json!(request.vocabulary);
    }
    config
}

pub fn transcription_mode(request: &SttRequest) -> &'static str {
    request.mode.as_str()
}

pub fn setup_message(model: &str, request: &SttRequest) -> String {
    json!({
        "setup": {
            "model": format!("models/{model}"),
            "generationConfig": { "responseModalities": ["TEXT"] },
            // The user's finger decides when speech ends, not a voice detector.
            "realtimeInputConfig": { "automaticActivityDetection": { "disabled": true } },
            "inputAudioTranscription": transcription_config(request),
        }
    })
    .to_string()
}

pub fn pcm_bytes(samples: &[i16]) -> Vec<u8> {
    samples.iter().flat_map(|sample| sample.to_le_bytes()).collect()
}

pub fn audio_message(samples: &[i16]) -> String {
    let data = STANDARD.encode(pcm_bytes(samples));
    format!(r#"{{"realtimeInput":{{"audio":{{"data":"{data}","mimeType":"audio/pcm;rate=16000"}}}}}}"#)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ServerMessage {
    pub setup_complete: bool,
    /// Pieces of the final transcript, in order.
    pub text: Option<String>,
    /// The model has said everything. This API signals it with `generationComplete`;
    /// `turnComplete` does not arrive for transcription, but is honoured if it ever does.
    pub complete: bool,
    /// The server's answer to our end of activity. It comes after the transcript, within 3 ms on
    /// all 62 benchmark clips measured. If the model heard no speech, it is the only thing that
    /// comes: there is no empty transcript and no `generationComplete`, ever.
    pub activity_ended: bool,
}

pub fn parse_server_message(bytes: &[u8]) -> Option<ServerMessage> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let content = &value["serverContent"];
    Some(ServerMessage {
        setup_complete: value.get("setupComplete").is_some(),
        text: content["inputTranscription"]["text"].as_str().map(String::from),
        complete: content["generationComplete"].as_bool() == Some(true) || content["turnComplete"].as_bool() == Some(true),
        activity_ended: value["voiceActivity"]["type"].as_str() == Some("ACTIVITY_END"),
    })
}

/// File mode answers in `parts[].audioTranscription.text`, not in the usual `text`.
pub fn file_response_text(body: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let parts = value["candidates"][0]["content"]["parts"].as_array()?;
    let text: String =
        parts.iter().filter_map(|part| part["audioTranscription"]["text"].as_str().or_else(|| part["text"].as_str())).collect();
    Some(text.trim().to_string())
}

/// A 16 kHz mono WAV in memory, for the one-shot endpoint. Never written anywhere.
pub fn wav_bytes(samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&16_000u32.to_le_bytes());
    out.extend_from_slice(&32_000u32.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    out
}

pub fn file_request_body(wav: &[u8], request: &SttRequest) -> String {
    json!({
        "contents": [{ "parts": [{ "inlineData": { "mimeType": "audio/wav", "data": STANDARD.encode(wav) } }] }],
        "generationConfig": { "audioTranscriptionConfig": transcription_config(request) },
    })
    .to_string()
}

/// Queued audio is overwritten as soon as it has been encoded for sending.
pub fn encode_and_wipe(mut samples: Vec<i16>) -> String {
    let message = audio_message(&samples);
    wipe_samples(&mut samples);
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use yozma_core::settings::SttMode;

    fn request(vocabulary: &[&str]) -> SttRequest {
        SttRequest {
            language_hints: vec!["uz-UZ".into(), "en-US".into()],
            vocabulary: vocabulary.iter().map(ToString::to_string).collect(),
            mode: SttMode::Smart,
            ..Default::default()
        }
    }

    #[test]
    fn setup_asks_for_manual_endpointing_and_the_chosen_languages() {
        let value: Value = serde_json::from_str(&setup_message("gemini-3.5-transcribe-live", &request(&["Payme"]))).unwrap();
        let setup = &value["setup"];
        assert_eq!(setup["model"], "models/gemini-3.5-transcribe-live");
        assert_eq!(setup["generationConfig"]["responseModalities"][0], "TEXT");
        assert_eq!(setup["realtimeInputConfig"]["automaticActivityDetection"]["disabled"], true);
        let transcription = &setup["inputAudioTranscription"];
        assert_eq!(transcription["mode"], "SMART");
        assert_eq!(transcription["languageCodes"], json!(["uz-UZ", "en-US"]));
        assert_eq!(transcription["customVocabulary"], json!(["Payme"]));
    }

    #[test]
    fn an_empty_vocabulary_is_left_out() {
        let value: Value = serde_json::from_str(&setup_message("m", &request(&[]))).unwrap();
        assert!(value["setup"]["inputAudioTranscription"].get("customVocabulary").is_none());
    }

    #[test]
    fn audio_is_little_endian_base64() {
        let value: Value = serde_json::from_str(&audio_message(&[1, -1])).unwrap();
        let audio = &value["realtimeInput"]["audio"];
        assert_eq!(audio["mimeType"], "audio/pcm;rate=16000");
        assert_eq!(STANDARD.decode(audio["data"].as_str().unwrap()).unwrap(), [1, 0, 255, 255]);
    }

    #[test]
    fn server_messages_are_understood() {
        assert!(parse_server_message(br#"{"setupComplete":{}}"#).unwrap().setup_complete);
        let text = parse_server_message(br#"{"serverContent":{"inputTranscription":{"text":"salom"}}}"#).unwrap();
        assert_eq!(text.text.as_deref(), Some("salom"));
        assert!(!text.complete);
        assert!(parse_server_message(br#"{"serverContent":{"generationComplete":true}}"#).unwrap().complete);
        assert!(parse_server_message(br#"{"serverContent":{"turnComplete":true}}"#).unwrap().complete);
        assert_eq!(parse_server_message(b"not json"), None);
    }

    #[test]
    fn the_end_of_activity_is_told_apart_from_its_start() {
        let end = br#"{"serverContent":{"speechState":"NON_SPEECH"},"voiceActivity":{"type":"ACTIVITY_END","audioOffset":"3s"}}"#;
        assert!(parse_server_message(end).unwrap().activity_ended);
        let start = br#"{"serverContent":{"speechState":"SPEECH"},"voiceActivity":{"type":"ACTIVITY_START","audioOffset":"0s"}}"#;
        assert!(!parse_server_message(start).unwrap().activity_ended);
        assert!(!parse_server_message(br#"{"serverContent":{"generationComplete":true}}"#).unwrap().activity_ended);
    }

    #[test]
    fn interim_text_is_not_mistaken_for_the_final() {
        let message = parse_server_message(br#"{"serverContent":{"interimInputTranscription":{"text":"sal"}}}"#).unwrap();
        assert_eq!(message.text, None);
    }

    #[test]
    fn file_mode_text_is_read_from_audio_transcription() {
        let body = br#"{"candidates":[{"content":{"parts":[{"audioTranscription":{"text":" Salom "}},{"audioTranscription":{"text":"dunyo"}}]}}]}"#;
        assert_eq!(file_response_text(body).as_deref(), Some("Salom dunyo"));
        let plain = br#"{"candidates":[{"content":{"parts":[{"text":"Salom"}]}}]}"#;
        assert_eq!(file_response_text(plain).as_deref(), Some("Salom"));
        assert_eq!(file_response_text(br#"{"candidates":[]}"#), None);
    }

    #[test]
    fn the_wav_header_describes_the_samples() {
        let wav = wav_bytes(&[0; 100]);
        assert_eq!(wav.len(), 244);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]), 200);
    }
}
