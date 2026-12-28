//! Links, starting at login, one running copy, and the permission Wayland wants.

use super::devices;
use super::session::{PlatformError, failed, is_wayland};
use crate::access::Typing;
use std::ffi::OsString;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// There is no address for these: each desktop has a program of its own (`open_uri`).
pub const MIC_SETTINGS: &str = "settings:sound";
pub const SOUND_SETTINGS: &str = "settings:sound";
pub const KEYBOARD_SETTINGS: &str = "settings:keyboard";
pub const TYPING_SETTINGS: &str = KEYBOARD_SETTINGS;

/// X11 lets every app hear and send keys. Wayland lets none, until the person allows it here.
pub fn typing() -> Typing {
    if !is_wayland() || devices::are_allowed() { Typing::All } else { Typing::No }
}

/// "Ubuntu 24.04.1 LTS, x11", for a message to us.
pub fn name_and_version() -> String {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release.lines().find_map(|line| line.strip_prefix("PRETTY_NAME=")).unwrap_or("Linux").trim_matches('"').to_string();
    format!("{name}, {}", if is_wayland() { "wayland" } else { "x11" })
}

/// Only a Mac, and a new one, allows it app by app.
pub fn gives_typing_app_by_app() -> bool {
    false
}

/// The desktop asks for the person's password, and the rule in `devices` is put in its place. Returns
/// at once: the page looks for itself whether it has been given.
pub fn ask_for_typing() {
    if typing() == Typing::All {
        return;
    }
    let asked = host_command("pkexec").args(["/bin/sh", "-c", devices::ALLOW_SCRIPT]).stdin(Stdio::null()).spawn();
    match asked {
        Ok(mut child) => {
            let _ = std::thread::Builder::new().name("yozma-permission".into()).spawn(move || match child.wait() {
                Ok(status) => log::info!("typing: the permission was {}", if status.success() { "given" } else { "not given" }),
                Err(error) => log::warn!("typing: no answer about the permission: {error}"),
            });
        }
        Err(error) => log::error!("typing: nothing here can ask for the password: {error}"),
    }
}

pub fn build_mark() -> Option<String> {
    None
}

pub fn forget_older_build() {}

/// Opens this app again once it has quit, which the caller does next: only one copy runs at a time.
pub fn open_again_after_quit(hub: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let program = app_image().unwrap_or_else(|| without_deleted(&exe));
    let wait_and_open = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec "$2" "$3""#;
    let mut shell = host_command("/bin/sh");
    shell.args(["-c", wait_and_open, "sh"]).arg(std::process::id().to_string()).arg(program).arg(if hub { "--hub" } else { "--quiet" });
    start(shell)
}

/// What the kernel calls a program whose file an update has just replaced.
fn without_deleted(exe: &Path) -> PathBuf {
    let name = exe.to_string_lossy();
    PathBuf::from(name.strip_suffix(" (deleted)").unwrap_or(&name))
}

/// Before anything else, and before any other thread: GTK and WebKit read these as they start.
pub fn prepare_display() {
    let is_set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    let mut set = Vec::new();
    // On Wayland a window cannot choose its place, and Yozma's cards have theirs beside the bar.
    if is_set("DISPLAY") && !is_set("GDK_BACKEND") {
        set.push(("GDK_BACKEND", "x11"));
    }
    // With NVIDIA's own driver WebKit draws its pages empty this way.
    if Path::new("/proc/driver/nvidia/version").exists() && !is_set("WEBKIT_DISABLE_DMABUF_RENDERER") {
        set.push(("WEBKIT_DISABLE_DMABUF_RENDERER", "1"));
    }
    for (name, value) in set {
        // SAFETY: called first in `main`, while there is one thread.
        unsafe { std::env::set_var(name, value) };
    }
}

/// What a package does as it is installed, for an AppImage, which nobody installs: its picture for the
/// list of apps, and the login entry pointed at where the file lies now.
pub fn settle_in(exe: &Path, icon: &[u8]) {
    if exe.starts_with("/usr") {
        return;
    }
    let picture = data_home().join("icons/hicolor/512x512/apps/yozma.png");
    let there = std::fs::metadata(&picture).is_ok_and(|file| file.len() == icon.len() as u64);
    if !there
        && let Some(folder) = picture.parent()
        && let Err(error) = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&picture, icon))
    {
        log::warn!("no picture for the list of apps: {error}");
    }
    if login_entry("Yozma").exists()
        && let Err(error) = set_run_at_login("Yozma", Some(exe))
    {
        log::warn!("the login entry stays as it was: {error}");
    }
}

/// Only a Mac app can be run from the image it came in.
pub fn is_misplaced() -> bool {
    false
}

/// Only a Mac has a key that does something of its own when let go.
pub fn fn_key_is_free() -> bool {
    true
}

/// `$XDG_DATA_HOME`, or where it is when nobody has set it.
pub fn data_home() -> PathBuf {
    folder("XDG_DATA_HOME", ".local/share")
}

fn config_home() -> PathBuf {
    folder("XDG_CONFIG_HOME", ".config")
}

fn folder(variable: &str, usual: &str) -> PathBuf {
    let set = std::env::var_os(variable).map(PathBuf::from).filter(|path| path.is_absolute());
    set.unwrap_or_else(|| std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from).join(usual))
}

/// The AppImage this runs from, if it does. The program itself is then in a folder that is gone once
/// it closes, so links and the login have to be given this file.
pub fn app_image() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|path| path.is_file())
}

/// What a variable is once everything from the AppImage's own folder is taken out of it.
fn without_app_dir(value: &str, app_dir: &str) -> Option<String> {
    let kept: Vec<&str> = value.split(':').filter(|part| !part.starts_with(app_dir)).collect();
    (!kept.is_empty()).then(|| kept.join(":"))
}

/// A program of this computer. An AppImage brings its own libraries and points everything it starts at
/// them, and a browser started that way fails or misbehaves.
pub fn host_command(program: &str) -> Command {
    let mut command = Command::new(program);
    if let Some(app_dir) = std::env::var("APPDIR").ok().filter(|dir| !dir.is_empty()) {
        for (name, value) in std::env::vars().filter(|(_, value)| value.contains(&app_dir)) {
            match without_app_dir(&value, &app_dir) {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        command.env_remove("APPIMAGE").env_remove("APPDIR").env_remove("ARGV0");
    }
    command.env_remove("GDK_BACKEND");
    command
}

/// Started and not waited for, but gathered up once it ends.
fn start(mut command: Command) -> bool {
    let started = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let Ok(mut child) = started else { return false };
    let _ = std::thread::Builder::new().name("yozma-child".into()).spawn(move || child.wait());
    true
}

pub fn open_uri(uri: &str) {
    let opened = match uri.strip_prefix("settings:") {
        Some(page) => settings_programs(page).into_iter().any(|(program, args)| {
            let mut command = host_command(program);
            command.args(args);
            start(command)
        }),
        None => {
            let mut command = host_command("xdg-open");
            command.arg(uri);
            start(command)
        }
    };
    if !opened {
        log::warn!("nothing here opens {}", if uri.starts_with("settings:") { uri } else { "a link" });
    }
}

/// Tried in this order: only the desktop's own is there, as a rule.
fn settings_programs(page: &str) -> Vec<(&'static str, Vec<&'static str>)> {
    if page == "keyboard" {
        return vec![("gnome-control-center", vec!["keyboard"]), ("systemsettings", vec!["kcm_keyboard"])];
    }
    vec![
        ("gnome-control-center", vec!["sound"]),
        ("systemsettings", vec!["kcm_pulseaudio"]),
        ("cinnamon-settings", vec!["sound"]),
        ("mate-volume-control", vec![]),
        ("pavucontrol", vec![]),
    ]
}

/// As the desktop entry format wants a path: in quotes, with what is special inside them escaped.
fn quoted(path: &Path) -> String {
    let mut out = String::from("\"");
    for ch in path.to_string_lossy().chars() {
        match ch {
            '"' | '`' | '$' | '\\' => {
                // Once for the quoting, and once more because every value is unescaped first.
                out.push_str("\\\\");
                out.push(ch);
                if ch == '\\' {
                    out.push('\\');
                }
            }
            // A single one would stand for a file to open.
            '%' => out.push_str("%%"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn write_entry(path: &Path, text: &str) -> Result<(), PlatformError> {
    if std::fs::read_to_string(path).is_ok_and(|there| there == text) {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(failed)?;
    }
    std::fs::write(path, text).map_err(failed)
}

/// Yozma in the desktop's own list of apps, which also opens `scheme://` links. The package brings an
/// entry of its own; an AppImage has nobody else to write one.
pub fn register_url_scheme(scheme: &str, _description: &str, exe: &Path) -> Result<(), PlatformError> {
    if exe.starts_with("/usr") {
        return Ok(());
    }
    let file_name = format!("app.yozma.{scheme}-handler.desktop");
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Yozma\nExec={} %u\nIcon=yozma\nTerminal=false\nCategories=Utility;\nStartupWMClass=Yozma\nMimeType=x-scheme-handler/{scheme};\n",
        quoted(&app_image().unwrap_or_else(|| exe.to_path_buf()))
    );
    let folder = data_home().join("applications");
    write_entry(&folder.join(&file_name), &entry)?;
    let mut refresh = host_command("update-desktop-database");
    refresh.arg(&folder);
    start(refresh);
    let mut default = host_command("xdg-mime");
    default.args(["default", &file_name, &format!("x-scheme-handler/{scheme}")]);
    if start(default) { Ok(()) } else { Err(PlatformError("xdg-mime is not here".into())) }
}

fn login_entry(name: &str) -> PathBuf {
    config_home().join("autostart").join(format!("{}.desktop", name.to_lowercase()))
}

/// `None` takes it away again.
pub fn set_run_at_login(name: &str, exe: Option<&Path>) -> Result<(), PlatformError> {
    let path = login_entry(name);
    let Some(exe) = exe else {
        return match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(failed(error)),
            _ => Ok(()),
        };
    };
    let program = quoted(&app_image().unwrap_or_else(|| exe.to_path_buf()));
    write_entry(
        &path,
        &format!("[Desktop Entry]\nType=Application\nName={name}\nExec={program}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"),
    )
}

pub fn show_error(title: &str, text: &str) {
    eprintln!("{title}: {text}");
    let ways: [(&str, Vec<OsString>); 3] = [
        ("zenity", vec!["--error".into(), format!("--title={title}").into(), "--no-markup".into(), format!("--text={text}").into()]),
        ("kdialog", vec!["--title".into(), title.into(), "--error".into(), text.into()]),
        ("notify-send", vec![title.into(), text.into()]),
    ];
    for (program, args) in ways {
        if host_command(program).args(args).status().is_ok() {
            return;
        }
    }
}

/// Held for as long as the app runs. The system lets go of it however the app ends.
pub struct SingleInstance(#[allow(dead_code)] File);

/// This person's own folder for what lasts as long as they are signed in.
pub fn runtime_dir() -> PathBuf {
    let own = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|path| path.is_dir());
    own.unwrap_or_else(|| {
        // The temporary folder is everybody's, so it has to be one nobody else can write in.
        let folder = data_home().join("Yozma").join("run");
        let _ = std::fs::create_dir_all(&folder);
        folder
    })
}

impl SingleInstance {
    pub fn acquire(name: &str) -> Option<Self> {
        let safe: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
        let file = File::create(runtime_dir().join(format!("{safe}.lock"))).ok()?;
        // SAFETY: a file that is open for the whole call.
        (unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0).then_some(Self(file))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_started_from_an_appimage_get_the_computers_own_libraries() {
        let app = "/tmp/.mount_YozmaAb12";
        assert_eq!(without_app_dir("/tmp/.mount_YozmaAb12/usr/lib:/opt/lib", app).as_deref(), Some("/opt/lib"));
        assert_eq!(without_app_dir("/tmp/.mount_YozmaAb12/usr/lib", app), None);
        assert_eq!(without_app_dir("/usr/share", app).as_deref(), Some("/usr/share"));
    }

    #[test]
    fn a_program_replaced_while_it_ran_is_opened_by_its_name() {
        assert_eq!(without_deleted(Path::new("/usr/bin/Yozma (deleted)")), Path::new("/usr/bin/Yozma"));
        assert_eq!(without_deleted(Path::new("/usr/bin/Yozma")), Path::new("/usr/bin/Yozma"));
    }

    #[test]
    fn a_path_with_anything_in_it_stays_one_word() {
        assert_eq!(quoted(Path::new("/home/a/Yozma 0.5.5.AppImage")), "\"/home/a/Yozma 0.5.5.AppImage\"");
        assert_eq!(quoted(Path::new("/home/$x/100%")), "\"/home/\\\\$x/100%%\"");
    }

    #[test]
    fn only_one_copy_runs() {
        let name = format!("Yozma test {}", std::process::id());
        let first = SingleInstance::acquire(&name);
        assert!(first.is_some());
        assert!(SingleInstance::acquire(&name).is_none());
        drop(first);
        assert!(SingleInstance::acquire(&name).is_some());
    }
}
