//! Tries talking to an open assistant by hand:
//! `assistants open`, `assistants look <process> claude|codex`, `assistants tell <process> claude|codex <words>`,
//! `assistants page <window> <start of its address> <words>`.

#[cfg(windows)]
fn main() {
    use std::time::Instant;
    use yozma_win::assistants::{Kind, open, terminal, window};
    let args: Vec<String> = std::env::args().skip(1).collect();
    let word = |index: usize| args.get(index).map_or("", String::as_str);
    let kind = if word(2) == "codex" { Kind::Codex } else { Kind::Claude };
    let number = || word(1).parse::<i64>().expect("a number");
    let started = Instant::now();
    match word(0) {
        "open" => {
            for one in open() {
                println!("{one:?}");
            }
        }
        "look" => println!("{:?}", terminal::look(number() as u32, kind)),
        "tell" => println!("{:?}", terminal::tell(number() as u32, kind, word(3))),
        "page" => {
            static PAGE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
            PAGE.get_or_init(|| word(2).to_string());
            println!("{:?}", window::tell_page(number() as isize, word(3), |address| address.starts_with(PAGE.get().unwrap())));
        }
        _ => println!("open, look, tell or page"),
    }
    println!("{} ms", started.elapsed().as_millis());
}

#[cfg(not(windows))]
fn main() {}
