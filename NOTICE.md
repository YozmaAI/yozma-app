# Uchinchi tomon qismlari

## tinyasr

Qurilmadagi nutqni matnga aylantirish [tinyasr](https://github.com/dkaraush/tinyasr) kutubxonasi va uning modellari bilan ishlaydi.

- Muallif: [dkaraush](https://github.com/dkaraush)
- Litsenziya: GNU General Public License v3.0 yoki keyingi versiya (kutubxona va `models/` ichidagi model fayllari)
- Modellar asosan [YODAS v3](https://huggingface.co/datasets/espnet/yodas3) (ESPnet, CC BY 3.0) to'plamida o'qitilgan
- Ovoz faolligini aniqlash: [Silero VAD](https://github.com/snakers4/silero-vad) (MIT)

## Sonora (WebRTC)

Kotib karnay ovozini mikrofondan [Sonora](https://github.com/dignifiedquire/sonora) bilan ajratadi. Bu [WebRTC](https://webrtc.org) aks-sado yo'qotuvchisining (AEC3) Rust versiyasi.

- Mualliflar: The WebRTC project authors, Sonora mualliflari
- Litsenziya: [BSD-3-Clause](https://github.com/dignifiedquire/sonora/blob/main/LICENSE)

## Anarlog va OpenWhispr

Kotib qo'ng'iroq boshlanganini va tugaganini ikki ochiq loyihaning qoidalari bilan payqaydi (`crates/yozma-core/src/calls.rs`). Kod Rust'da qayta yozilgan, vaqt chegaralari va mantiq o'shalardan olingan.

- Boshlanishi: [Anarlog](https://github.com/fastrepl/anarlog), MIT, Copyright (c) 2023-present Fastrepl, Inc.
- Tugashi: [OpenWhispr](https://github.com/OpenWhispr/openwhispr), MIT, Copyright (c) 2024 OpenWhispr Team

Boshqa Rust va npm kutubxonalari o'z litsenziyalari bilan `Cargo.lock` va `pnpm-lock.yaml` da ko'rsatilgan.
