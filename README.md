# Yozma

**Yozma. Gapir.** Istalgan ilovada tugmani bosib gapiring, matn kursor turgan joyda paydo bo'ladi. O'zbek, rus va ingliz tillari, lotin yoki kirill yozuvi. Windows, macOS va Linux uchun desktop ilova, Android uchun alohida ilova.

Sayt: [yozma.app](https://yozma.app)

Bu repozitoriyada faqat ilovaning kodi bor. Server qismi bu yerda emas.

## In English

Yozma is voice typing for Uzbek, Russian and English. Hold a key in any app, speak, and the text appears at the cursor, in Latin or Cyrillic letters. Speech is turned into text on the computer itself; an account is needed, and optional paid plans add a cloud model and other extras.

- **Download:** [yozma.app](https://yozma.app/en/download/) or [Releases](https://github.com/YozmaAI/yozma-app/releases). Windows 10/11, macOS 11+ on Apple Silicon, Android 8+.
- **Uninstall on Windows:** Settings, Apps, Installed apps, Yozma, Uninstall.
- **Privacy policy:** [yozma.app/en/privacy](https://yozma.app/en/privacy/)
- **Code signing policy:** [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md)
- **License:** GNU GPL v3.0 or later. This repository holds the apps; the server is not part of it.

## Tuzilishi

| Papka | Vazifasi |
|---|---|
| `apps/desktop` | Tauri 2 ilova (Windows, macOS, Linux): tray va Hub oynasi |
| `apps/android` | Android ilova (Kotlin). Rust yadrosi `crates/yozma-mobile` orqali ulanadi |
| `crates/yozma-app` | Ilovaning hamma qismini birlashtiradi |
| `crates/yozma-local` | Qurilmaning o'zida nutqni matnga aylantirish ([tinyasr](https://github.com/dkaraush/tinyasr)) |
| `crates/yozma-cloud` | Serverga ulanish: kirish, tokenlar, zaxira yo'l |
| `crates/yozma-core` | OS'siz yadro: sessiya holati, xatolar |
| `crates/yozma-audio` | Mikrofon, 16 kHz, faqat xotirada |
| `crates/yozma-stt` | Bulutdagi nutq provayderlari (zaxira yo'l) |
| `crates/yozma-store` | Lokal SQLite: sessiyalar, shifrlangan matnlar, lug'at, sozlamalar |
| `crates/yozma-bar` | Native Yozma Bar (Windows'da Direct2D, macOS'da AppKit, Linux'da X11 va Cairo) |
| `crates/yozma-text` | O'zbek matn yadrosi: transliteratsiya, yangi alifbo, aralash gaplar |
| `crates/yozma-win` | OS qatlami: tugmalar, klaviatura, xavfsiz matn kiritish |
| `crates/yozma-mobile` | Android ilovasining Rust yadroga kirish yo'li (UniFFI) |
| `packages/shared` | Tariflar va limitlar |

## Talablar

- Windows 10/11, macOS 11+ yoki Linux (Ubuntu 22.04 va undan yangi)
- Node.js 24+, pnpm
- Rust (stable). Windows'da Microsoft C++ Build Tools. Linux'da: `sudo apt install build-essential cmake pkg-config libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libasound2-dev libssl-dev`

## Yig'ish

```bash
pnpm install
pnpm --filter @yozma/desktop build
cargo run -p yozma-desktop -- --hub
```

Qurilmadagi nutq modeli bilan yig'ish uchun tinyasr modellarini (`uz.tzf`, `en-ru-uk.tzf`, `silero_vad.onnx`) [tinyasr repozitoriyasidan](https://github.com/dkaraush/tinyasr/tree/main/models) yuklab, ochib, papkasini `YOZMA_TINYASR_DIR` ga yozing:

```bash
YOZMA_TINYASR_DIR=/yol/modellar cargo build -p yozma-desktop --features local-stt
```

Debug build shu kompyuterdagi serverga (`http://127.0.0.1:8787`), release build `api.yozma.app` ga ulanadi. Yig'ishda berilgan `YOZMA_API_URL` ikkalasining o'rnini bosadi. Debug nusxaning akkauntga kirishi o'rnatilgan Yozma'nikidan alohida saqlanadi. `YOZMA_SIGN_IN=ism` uni soxta rejimdagi lokal serverga brauzersiz kiritadi.

Linux'da ilova X11 orqali ishlaydi, Wayland'da ham (XWayland). Wayland boshqa ilovada bosilgan tugmani eshittirmaydi, shuning uchun Yozma bir marta parol so'rab udev qoidasini qo'yadi (`crates/yozma-win/src/linux/devices.rs`); paket o'chirilganda u ham o'chadi. `apps/desktop/e2e/linux.sh` ilovani ekransiz haqiqiy ish stolida sinaydi.

Android: `apps/android/build.ps1` (Android SDK, JDK 21 va `cargo-ndk` kerak).

## Testlar

```bash
cargo test --workspace
pnpm -r run test
```

## Maxfiylik tamoyillari

- Mikrofon faqat tugma bosilganda ochiq.
- Oddiy diktant qurilmaning o'zida matnga aylanadi. Server zaxira, bulut modeli, fayllar va qayta aylantirish uchun, ovozni saqlamaydi (alohida rozilik bilan ovoz berish bundan mustasno).
- Diktant ovozi va matni tarix bilan birga qurilmada, shifrlangan holda saqlanadi. Muddatini foydalanuvchi tanlaydi.
- Parol maydoniga matn hech qachon kiritilmaydi.

## Code signing policy

Windows o'rnatuvchisi qanday yig'ilishi va imzolanishi, kim ruxsat berishi: [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md).

## Litsenziya

Yozma ilovasi [GNU GPL v3.0 yoki keyingi versiya](LICENSE) asosida tarqatiladi. Uchinchi tomon qismlari: [NOTICE.md](NOTICE.md).
