//! Records a meeting as Kotib will hear it: the microphone into `siz.wav`, what the computer plays
//! into `ular.wav`, both 16 kHz mono and in step with each other. For measuring only; the app
//! itself writes no audio like this. Tell everyone in the meeting first.
//!
//! `cargo run --release -p yozma-audio --example meeting_record -- <new folder> [seconds] [--no-mic]`
//!
//! Without a number of seconds it goes on until Enter is pressed.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use yozma_audio::{MicChoice, MicSource, SystemSound};
use yozma_core::audio::SAMPLE_RATE;
use yozma_core::ports::{AudioEvent, AudioSource};

struct Wav {
    file: BufWriter<File>,
    samples: u32,
    /// Loudest sample since the last look.
    peak: u16,
}

impl Wav {
    fn create(path: &Path) -> std::io::Result<Self> {
        // `create_new`: never over a recording that is already there.
        let mut wav = Self { file: BufWriter::new(File::create_new(path)?), samples: 0, peak: 0 };
        wav.header()?;
        Ok(wav)
    }

    fn header(&mut self) -> std::io::Result<()> {
        let bytes = self.samples * 2;
        self.file.write_all(b"RIFF")?;
        self.file.write_all(&(36 + bytes).to_le_bytes())?;
        self.file.write_all(b"WAVEfmt ")?;
        self.file.write_all(&16u32.to_le_bytes())?;
        self.file.write_all(&1u16.to_le_bytes())?;
        self.file.write_all(&1u16.to_le_bytes())?;
        self.file.write_all(&SAMPLE_RATE.to_le_bytes())?;
        self.file.write_all(&(SAMPLE_RATE * 2).to_le_bytes())?;
        self.file.write_all(&2u16.to_le_bytes())?;
        self.file.write_all(&16u16.to_le_bytes())?;
        self.file.write_all(b"data")?;
        self.file.write_all(&bytes.to_le_bytes())
    }

    fn push(&mut self, chunk: &[i16]) -> std::io::Result<()> {
        for sample in chunk {
            self.peak = self.peak.max(sample.unsigned_abs());
            self.file.write_all(&sample.to_le_bytes())?;
        }
        self.samples += chunk.len() as u32;
        Ok(())
    }

    /// Puts the real length in the header. Done now and then too, so a crash loses little.
    fn settle(&mut self) -> std::io::Result<()> {
        self.file.seek(SeekFrom::Start(0))?;
        self.header()?;
        self.file.seek(SeekFrom::End(0))?;
        self.file.flush()
    }

    fn level(&mut self) -> String {
        let peak = std::mem::take(&mut self.peak);
        if peak == 0 { "jim".into() } else { format!("{:.0} dB", 20.0 * (f64::from(peak) / 32_768.0).log10()) }
    }

    fn seconds(&self) -> f64 {
        f64::from(self.samples) / f64::from(SAMPLE_RATE)
    }
}

enum Heard {
    You(Box<[i16]>),
    Them(Box<[i16]>),
    Stop,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let with_mic = !args.iter().any(|arg| arg == "--no-mic");
    let mut plain = args.iter().filter(|arg| !arg.starts_with("--"));
    let folder = Path::new(plain.next().ok_or("usage: meeting_record <new folder> [seconds] [--no-mic]")?);
    let limit = plain.next().map(|value| value.parse().map(Duration::from_secs)).transpose()?;

    std::fs::create_dir_all(folder)?;
    let mut them = Wav::create(&folder.join("ular.wav"))?;
    let mut you = if with_mic { Some(Wav::create(&folder.join("siz.wav"))?) } else { None };

    let (sender, heard) = mpsc::channel();
    let to = sender.clone();
    let system = SystemSound::start(move |chunk| {
        let _ = to.send(Heard::Them(chunk));
    })?;
    let started = Instant::now();

    // The microphone may open later than the system's sound: that much silence goes first.
    let mic_late = Arc::new(Mutex::new(Duration::ZERO));
    let mut source = MicSource::new(MicChoice::default());
    let mic = with_mic.then(|| {
        let (to, late) = (sender.clone(), mic_late.clone());
        source.start(Arc::new(move |event| match event {
            AudioEvent::Opened => *late.lock().unwrap() = started.elapsed(),
            AudioEvent::Chunk(chunk) => {
                let _ = to.send(Heard::You(chunk));
            }
            AudioEvent::Failed(code) => eprintln!("mikrofon: {}", code.as_str()),
        }))
    });

    if limit.is_none() {
        std::thread::spawn(move || {
            let _ = std::io::stdin().read_line(&mut String::new());
            let _ = sender.send(Heard::Stop);
        });
        println!("Yozilyapti. To'xtatish uchun Enter bosing.");
    }

    let mut shown = Instant::now();
    while limit.is_none_or(|limit| started.elapsed() < limit) {
        match heard.recv_timeout(Duration::from_millis(100)) {
            Ok(Heard::Them(chunk)) => them.push(&chunk)?,
            Ok(Heard::You(chunk)) => {
                if let Some(you) = &mut you {
                    if you.samples == 0 {
                        let late = mic_late.lock().unwrap().as_millis() as usize * SAMPLE_RATE as usize / 1_000;
                        you.push(&vec![0; late])?;
                    }
                    you.push(&chunk)?;
                }
            }
            Ok(Heard::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if shown.elapsed() >= Duration::from_secs(5) {
            shown = Instant::now();
            them.settle()?;
            let yours = match &mut you {
                Some(you) => {
                    you.settle()?;
                    you.level()
                }
                None => "-".into(),
            };
            println!("{:>5} s   siz: {yours:<8} ular: {}", started.elapsed().as_secs(), them.level());
        }
    }

    drop(mic);
    drop(system);
    let took = started.elapsed().as_secs_f64();
    them.settle()?;
    println!("ular.wav: {:.1} s, vaqt: {took:.1} s", them.seconds());
    if let Some(you) = &mut you {
        you.settle()?;
        println!("siz.wav:  {:.1} s", you.seconds());
    }
    Ok(())
}
