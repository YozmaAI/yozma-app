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

Kotib qo'ng'iroq boshlanganini va tugaganini payqashda (`crates/yozma-core/src/calls.rs`) va uchrashuvlardan qidirishda ikki ochiq loyihaning qoidalariga tayanadi. Kod Rust'da qayta yozilgan, vaqt chegaralari va mantiq o'shalardan olingan. Uchrashuv turlari, tayyor buyruqlar va xulosani o'zi yozish chegarasi (`crates/yozma-app/src/talks.rs`) ham ulardan.

- Boshlanishi va qidiruvda nomi mos kelganini oldinga chiqarish (`crates/yozma-app/src/find.rs`): [Anarlog](https://github.com/fastrepl/anarlog), MIT, Copyright (c) 2023-present Fastrepl, Inc.
- Tugashi, uchrashuvlardan qidiruv (`crates/yozma-text/src/search.rs`), kalendardan eslatish qoidasi (`crates/yozma-app/src/calendar.rs`) va uchrashuv havolalari ro'yxati (`crates/yozma-calendar/src/links.rs`): [OpenWhispr](https://github.com/OpenWhispr/openwhispr), MIT, Copyright (c) 2024 OpenWhispr Team

## Ovozlarni ajratish

Kotib suhbatdoshlarni ovozidan ajratadi (`crates/yozma-voices`), hammasi qurilmaning o'zida.

- Usul va kodning asosi: [Anarlog](https://github.com/fastrepl/anarlog) `pyannote-local`, MIT, Copyright (c) 2023-present Fastrepl, Inc.
- Kim qachon gapirganini belgilovchi model: [pyannote segmentation 3.0](https://huggingface.co/pyannote/segmentation-3.0), MIT, Copyright (c) 2022 CNRS
- Ovoz izi modeli: [3D-Speaker CAM++](https://github.com/modelscope/3D-Speaker), Apache-2.0
- Modellarni ishga tushiruvchi kutubxona: [RTen](https://github.com/robertknight/rten), MIT yoki Apache-2.0

Boshqa Rust va npm kutubxonalari o'z litsenziyalari bilan `Cargo.lock` va `pnpm-lock.yaml` da ko'rsatilgan.

## OpenWhispr va Hex (Mac tugmasi)

Mac'da Fn tugmasini eshitish va ruxsatlar qoidasi (`crates/yozma-win/src/mac/hook.rs`, `system.rs`) shu ikki loyihaning yo'lini o'rganib yozilgan:

- [OpenWhispr](https://github.com/OpenWhispr/openwhispr), MIT, Copyright (c) 2024 OpenWhispr Team
- [Hex](https://github.com/kitlangton/Hex), MIT, Copyright (c) 2025 Kit Langton
