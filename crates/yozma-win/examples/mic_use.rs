//! Prints which programs have a microphone open, each time that changes, for a minute.

use std::time::{Duration, Instant};
use yozma_win::mic_use::MicUse;

fn main() {
    let mic = MicUse::new().expect("this system does not tell");
    let (began, mut before, mut spent, mut looks) = (Instant::now(), None, Duration::ZERO, 0);
    let seconds = std::env::args().nth(1).and_then(|seconds| seconds.parse().ok()).unwrap_or(60);
    while began.elapsed() < Duration::from_secs(seconds) {
        let look = Instant::now();
        let users = mic.now().expect("the list");
        spent += look.elapsed();
        looks += 1;
        if before.as_ref() != Some(&users) {
            println!("{:5.1} s  {users:?}", began.elapsed().as_secs_f32());
            before = Some(users);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    println!("{looks} looks, {:.1} ms each", spent.as_secs_f64() * 1_000.0 / f64::from(looks));
}
