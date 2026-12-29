//! Tells the assistants on this computer about Yozma, each in the way it is told: Claude Code by its own
//! command, Codex and the Claude app in their settings file. Only when the person presses the button, and
//! what is taken out again is only what was put in.

use super::signals;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const NAME: &str = "yozma";
const ARG: &str = "--mcp";
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assistant {
    ClaudeCode,
    Codex,
    /// Claude's own app.
    Claude,
}

impl Assistant {
    pub const ALL: [Self; 3] = [Self::ClaudeCode, Self::Codex, Self::Claude];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::Claude => "claude",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.as_str() == value)
    }
}

/// Where the assistants keep what they need, for this person.
pub struct Places {
    home: PathBuf,
    /// Claude Code's own folder.
    claude: PathBuf,
    /// Where apps keep their settings: `%APPDATA%`, `Application Support` or `~/.config`, and the same as a
    /// Windows app from the store sees it.
    apps: Vec<PathBuf>,
    /// Where commands are looked for.
    path: Vec<PathBuf>,
}

impl Places {
    pub fn here() -> Option<Self> {
        let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        let home = var(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
        #[cfg(windows)]
        let apps = {
            let mut apps: Vec<PathBuf> = var("APPDATA").into_iter().collect();
            // Claude's app from its installer lives in a package, with an `AppData` of its own.
            if let Some(packages) = var("LOCALAPPDATA").and_then(|local| std::fs::read_dir(local.join("Packages")).ok()) {
                let claude = packages.flatten().filter(|one| one.file_name().to_string_lossy().starts_with("Claude_"));
                apps.extend(claude.map(|one| one.path().join("LocalCache").join("Roaming")));
            }
            apps
        };
        #[cfg(target_os = "macos")]
        let apps = vec![home.join("Library").join("Application Support")];
        #[cfg(target_os = "linux")]
        let apps = vec![var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"))];
        let mut path: Vec<PathBuf> = var("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default();
        // An app started from the Dock or the menu does not get the terminal's PATH.
        path.extend([
            home.join(".local").join("bin"),
            home.join(".claude").join("local"),
            "/opt/homebrew/bin".into(),
            "/usr/local/bin".into(),
        ]);
        path.extend(var("APPDATA").map(|apps| apps.join("npm")));
        let claude = var("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude"));
        Some(Self { home, claude, apps, path })
    }

    fn command(&self, name: &str) -> Option<PathBuf> {
        let endings: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
        self.path
            .iter()
            .flat_map(|folder| endings.iter().map(move |ending| folder.join(format!("{name}{ending}"))))
            .find(|file| file.is_file())
    }

    fn claude_code_settings(&self) -> PathBuf {
        std::env::var_os("CLAUDE_CONFIG_DIR").map_or_else(|| self.home.clone(), PathBuf::from).join(".claude.json")
    }

    fn codex_settings(&self) -> PathBuf {
        std::env::var_os("CODEX_HOME").map_or_else(|| self.home.join(".codex"), PathBuf::from).join("config.toml")
    }

    /// The Claude app's folder, once it has been opened.
    fn claude_settings(&self) -> Option<PathBuf> {
        let folder = self.apps.iter().map(|apps| apps.join("Claude")).rfind(|folder| folder.is_dir())?;
        Some(folder.join("claude_desktop_config.json"))
    }

    /// Whether it is on this computer.
    pub fn has(&self, assistant: Assistant) -> bool {
        match assistant {
            Assistant::ClaudeCode => self.command("claude").is_some(),
            Assistant::Codex => self.codex_settings().parent().is_some_and(Path::is_dir),
            Assistant::Claude => self.claude_settings().is_some(),
        }
    }

    /// Whether it starts this very program. One moved since then has to be told again.
    pub fn knows(&self, assistant: Assistant, exe: &Path) -> bool {
        let exe = exe.to_string_lossy();
        match assistant {
            Assistant::ClaudeCode => json_names(&self.claude_code_settings(), &exe),
            Assistant::Claude => self.claude_settings().is_some_and(|file| json_names(&file, &exe)),
            Assistant::Codex => {
                let settings = std::fs::read_to_string(self.codex_settings()).unwrap_or_default();
                table_of(&settings).is_some_and(|table| settings[table].contains(&toml_text(&exe)))
            }
        }
    }

    /// Fails with `not_found`, or `failed`.
    pub fn connect(&self, assistant: Assistant, exe: &Path) -> Result<(), &'static str> {
        if !self.has(assistant) {
            return Err("not_found");
        }
        self.disconnect(assistant)?;
        let exe = exe.to_string_lossy();
        match assistant {
            Assistant::ClaudeCode => self
                .run_claude(&["mcp", "add", "--scope", "user", "--transport", "stdio", NAME, "--", &exe, ARG])
                .then_some(())
                .ok_or("failed"),
            Assistant::Codex => change(&self.codex_settings(), |settings| {
                let gap = if settings.is_empty() || settings.ends_with("\n\n") {
                    ""
                } else if settings.ends_with('\n') {
                    "\n"
                } else {
                    "\n\n"
                };
                Ok(format!("{settings}{gap}[mcp_servers.{NAME}]\ncommand = {}\nargs = [\"{ARG}\"]\n", toml_text(&exe)))
            }),
            Assistant::Claude => change(&self.claude_settings().ok_or("not_found")?, |settings| {
                with_servers(settings, |servers| {
                    servers.insert(NAME.into(), json!({ "command": exe, "args": [ARG] }));
                })
            }),
        }
    }

    pub fn disconnect(&self, assistant: Assistant) -> Result<(), &'static str> {
        match assistant {
            Assistant::ClaudeCode => {
                let there = read_json(&self.claude_code_settings()).is_some_and(|settings| settings["mcpServers"].get(NAME).is_some());
                if there && !self.run_claude(&["mcp", "remove", "--scope", "user", NAME]) {
                    return Err("failed");
                }
                Ok(())
            }
            Assistant::Codex => change(&self.codex_settings(), |settings| {
                let mut settings = settings.to_string();
                if let Some(table) = table_of(&settings) {
                    settings.replace_range(table, "");
                }
                Ok(settings)
            }),
            Assistant::Claude => match self.claude_settings() {
                Some(file) if file.is_file() => change(&file, |settings| {
                    with_servers(settings, |servers| {
                        servers.remove(NAME);
                    })
                }),
                _ => Ok(()),
            },
        }
    }

    /// Where Claude Code keeps its hooks, for its app as well, once it has been used.
    fn hooks(&self) -> Option<PathBuf> {
        self.claude.is_dir().then(|| self.claude.join("settings.json"))
    }

    /// Whether Claude Code lets this very program know how a turn goes on. `None` where there is no Claude Code.
    pub fn signals(&self, exe: &Path) -> Option<bool> {
        let settings = read_json(&self.hooks()?).unwrap_or_default();
        let exe = exe.to_string_lossy();
        let has = |event: &str| {
            groups(&settings["hooks"][event]).any(|group| groups(&group["hooks"]).any(|hook| hook["command"] == *exe && is_ours(hook)))
        };
        Some(SIGNALS.iter().all(|(event, _)| has(event)))
    }

    /// Asks Claude Code for that, or takes it out again. Fails with `not_found`, or `failed`.
    pub fn set_signals(&self, exe: &Path, on: bool) -> Result<(), &'static str> {
        let file = self.hooks().ok_or("not_found")?;
        if !on && !file.is_file() {
            return Ok(());
        }
        change(&file, |settings| with_signals(settings, on.then_some(exe)))
    }

    /// Yozma is being removed: whoever starts it would find nothing there. Everyone is told, as far as it goes.
    pub fn forget(&self) {
        let _ = self.set_signals(Path::new(""), false);
        for assistant in Assistant::ALL {
            let _ = self.disconnect(assistant);
        }
    }

    /// Whether it did what was asked. What it says is not kept: it names folders of the person's.
    fn run_claude(&self, args: &[&str]) -> bool {
        let Some(claude) = self.command("claude") else { return false };
        let mut command = Command::new(claude);
        command.args(args).current_dir(&self.home);
        command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
        let Ok(mut running) = command.spawn() else { return false };
        let began = Instant::now();
        loop {
            match running.try_wait() {
                Ok(Some(status)) => return status.success(),
                Ok(None) if began.elapsed() < PATIENCE => std::thread::sleep(Duration::from_millis(100)),
                _ => {
                    let _ = running.kill();
                    return false;
                }
            }
        }
    }
}

/// For any other assistant: what goes into its settings.
pub fn snippet(exe: &Path) -> String {
    let servers = json!({ "mcpServers": { NAME: { "command": exe.to_string_lossy(), "args": [ARG] } } });
    serde_json::to_string_pretty(&servers).expect("plain data")
}

fn read_json(file: &Path) -> Option<Value> {
    serde_json::from_str(std::fs::read_to_string(file).ok()?.trim_start_matches('\u{feff}')).ok()
}

fn json_names(file: &Path, exe: &str) -> bool {
    read_json(file).is_some_and(|settings| settings["mcpServers"][NAME]["command"] == exe)
}

/// Writes the settings anew if they change, with what was there kept beside them once. Written whole to another
/// file first: a computer that goes off in the middle must not cost anyone their settings.
fn change(file: &Path, how: impl Fn(&str) -> Result<String, &'static str>) -> Result<(), &'static str> {
    let before = match std::fs::read_to_string(file) {
        Ok(before) => before,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return Err("failed"),
    };
    let after = how(&before)?;
    if after == before {
        return Ok(());
    }
    let beside = |ending: &str| file.with_file_name(format!("{}{ending}", file.file_name().unwrap_or_default().to_string_lossy()));
    let write = || -> std::io::Result<()> {
        if !before.is_empty() && !beside(".before-yozma").exists() {
            std::fs::write(beside(".before-yozma"), &before)?;
        }
        std::fs::write(beside(".yozma-new"), &after)?;
        std::fs::rename(beside(".yozma-new"), file)
    };
    write().map_err(|error| {
        log::error!("an assistant's settings could not be written: {error}");
        "failed"
    })
}

/// Settings that are there but cannot be read are left alone.
fn with_servers(settings: &str, how: impl Fn(&mut Map<String, Value>)) -> Result<String, &'static str> {
    let text = settings.trim_start_matches('\u{feff}');
    let mut all: Value = if text.trim().is_empty() { json!({}) } else { serde_json::from_str(text).map_err(|_| "failed")? };
    let root = all.as_object_mut().ok_or("failed")?;
    let had = root.contains_key("mcpServers");
    let servers = root.entry("mcpServers").or_insert_with(|| json!({})).as_object_mut().ok_or("failed")?;
    let before = servers.clone();
    how(servers);
    if *servers == before {
        return Ok(settings.into());
    }
    if servers.is_empty() && !had {
        root.remove("mcpServers");
    }
    Ok(serde_json::to_string_pretty(&all).expect("plain data"))
}

/// What Claude Code is asked to tell of, and which of it.
const SIGNALS: [(&str, bool); 4] = [("UserPromptSubmit", false), ("Stop", false), ("StopFailure", false), ("Notification", true)];

fn groups(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn is_ours(hook: &Value) -> bool {
    hook["args"] == json!([signals::ARGUMENT])
}

/// Everybody else's hooks stay as they are, and in their order.
fn with_signals(settings: &str, exe: Option<&Path>) -> Result<String, &'static str> {
    let text = settings.trim_start_matches('\u{feff}');
    let mut all: Value = if text.trim().is_empty() { json!({}) } else { serde_json::from_str(text).map_err(|_| "failed")? };
    let before = all.clone();
    let root = all.as_object_mut().ok_or("failed")?;
    let hooks = root.entry("hooks").or_insert_with(|| json!({})).as_object_mut().ok_or("failed")?;
    for list in hooks.values_mut().filter_map(Value::as_array_mut) {
        list.retain_mut(|group| {
            let Some(inner) = group["hooks"].as_array_mut() else { return true };
            let had = inner.len();
            inner.retain(|hook| !is_ours(hook));
            // A group that was empty before is not for us to tidy.
            had == inner.len() || !inner.is_empty()
        });
    }
    if let Some(exe) = exe {
        for (event, of_kind) in SIGNALS {
            // In the background: Claude does not wait for us.
            let hook =
                json!({ "type": "command", "command": exe.to_string_lossy(), "args": [signals::ARGUMENT], "async": true, "timeout": 10 });
            let mut group = json!({ "hooks": [hook] });
            if of_kind {
                group = json!({ "matcher": signals::QUESTIONS.join("|"), "hooks": group["hooks"] });
            }
            hooks.entry(event).or_insert_with(|| json!([])).as_array_mut().ok_or("failed")?.push(group);
        }
    }
    let emptied = |name: &String, list: &Value| list == &json!([]) && before["hooks"][name] != json!([]);
    hooks.retain(|name, list| !emptied(name, list));
    if hooks.is_empty() && before.get("hooks") != Some(&json!({})) {
        root.retain(|name, _| name != "hooks");
    }
    if all == before { Ok(settings.into()) } else { Ok(serde_json::to_string_pretty(&all).expect("plain data")) }
}

/// A path as TOML takes it as it is written, unless it has a quote in it.
fn toml_text(text: &str) -> String {
    if text.contains('\'') { Value::from(text).to_string() } else { format!("'{text}'") }
}

/// Where our table stands in Codex's settings, up to the next one, with the tables under it.
fn table_of(settings: &str) -> Option<std::ops::Range<usize>> {
    let ours = |line: &str| {
        let name = line.trim().strip_prefix("[mcp_servers.").and_then(|rest| rest.split([']', '.']).next());
        name.is_some_and(|name| name.trim_matches(['"', '\'']) == NAME)
    };
    let (mut at, mut start) = (0, None);
    for line in settings.split_inclusive('\n') {
        match start {
            None if ours(line) => start = Some(at),
            Some(start) if line.trim_start().starts_with('[') && !ours(line) => return Some(start..at),
            _ => {}
        }
        at += line.len();
    }
    start.map(|start| start..at)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Home(Places, PathBuf);

    impl Home {
        fn new(name: &str) -> Self {
            let home = std::env::temp_dir().join(format!("yozma-connect-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&home);
            std::fs::create_dir_all(home.join("apps").join("Claude")).unwrap();
            std::fs::create_dir_all(home.join(".codex")).unwrap();
            Self(Places { home: home.clone(), claude: home.join(".claude"), apps: vec![home.join("apps")], path: Vec::new() }, home)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }

    #[test]
    fn codex_is_told_and_only_our_part_goes_again() {
        let home = Home::new("codex");
        let file = home.1.join(".codex").join("config.toml");
        let theirs = "model = \"gpt\"\n\n[mcp_servers.other]\ncommand = \"npx\"\n\n[mcp_servers.yozma-notes]\ncommand = \"x\"";
        std::fs::write(&file, theirs).unwrap();
        let (exe, moved) = (Path::new(r"C:\Users\O'Brien\Yozma.exe"), Path::new(r"D:\Yozma\Yozma.exe"));
        assert!(home.0.has(Assistant::Codex) && !home.0.knows(Assistant::Codex, exe));
        for exe in [exe, exe, moved] {
            home.0.connect(Assistant::Codex, exe).unwrap();
            assert!(home.0.knows(Assistant::Codex, exe));
        }
        assert!(!home.0.knows(Assistant::Codex, exe), "it was told of the new place");
        let now = std::fs::read_to_string(&file).unwrap();
        assert!(now.starts_with(theirs) && now.matches("[mcp_servers.yozma]").count() == 1, "{now}");
        assert!(now.ends_with("[mcp_servers.yozma]\ncommand = 'D:\\Yozma\\Yozma.exe'\nargs = [\"--mcp\"]\n"), "{now}");
        std::fs::write(&file, format!("{now}\n[mcp_servers.yozma.env]\nA = \"1\"\n\n[history]\nsave = true\n")).unwrap();
        home.0.disconnect(Assistant::Codex).unwrap();
        let left = std::fs::read_to_string(&file).unwrap();
        assert!(
            !left.contains("mcp_servers.yozma]") && !left.contains("yozma.env") && left.ends_with("[history]\nsave = true\n"),
            "{left}"
        );
        assert_eq!(std::fs::read_to_string(home.1.join(".codex").join("config.toml.before-yozma")).unwrap(), theirs);
    }

    #[test]
    fn the_claude_app_keeps_everything_else_and_broken_settings_are_left_alone() {
        let home = Home::new("claude");
        let file = home.1.join("apps").join("Claude").join("claude_desktop_config.json");
        let exe = Path::new("/Applications/Yozma.app/Contents/MacOS/Yozma");
        home.0.connect(Assistant::Claude, exe).unwrap();
        assert!(home.0.knows(Assistant::Claude, exe), "without any settings before");
        std::fs::write(&file, "\u{feff}{\"theme\":\"dark\",\"mcpServers\":{\"other\":{\"command\":\"npx\"}}}").unwrap();
        home.0.connect(Assistant::Claude, exe).unwrap();
        let now = read_json(&file).unwrap();
        assert_eq!((&now["theme"], &now["mcpServers"]["other"]["command"]), (&json!("dark"), &json!("npx")));
        assert_eq!(now["mcpServers"]["yozma"], json!({ "command": exe.to_string_lossy(), "args": ["--mcp"] }));
        home.0.disconnect(Assistant::Claude).unwrap();
        assert_eq!(read_json(&file).unwrap()["mcpServers"], json!({ "other": { "command": "npx" } }));
        std::fs::write(&file, "{ \"theme\": ").unwrap();
        assert_eq!(home.0.connect(Assistant::Claude, exe), Err("failed"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ \"theme\": ");
    }

    #[test]
    fn claude_code_is_asked_to_tell_and_keeps_its_own_hooks_as_they_were() {
        let home = Home::new("signals");
        let (exe, moved) = (Path::new(r"C:\Y\Yozma.exe"), Path::new(r"D:\Y\Yozma.exe"));
        assert_eq!(home.0.signals(exe), None, "no Claude Code here");
        assert_eq!(home.0.set_signals(exe, true), Err("not_found"));
        let folder = home.1.join(".claude");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("settings.json");
        assert_eq!((home.0.signals(exe), home.0.set_signals(exe, false)), (Some(false), Ok(())));
        assert!(!file.exists(), "nothing to take out, nothing written");
        let theirs = r#"{
  "theme": "dark",
  "hooks": {
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "say done"
          }
        ]
      }
    ],
    "PreToolUse": []
  },
  "env": {
    "A": "1"
  }
}"#;
        std::fs::write(&file, theirs).unwrap();
        for exe in [exe, exe, moved] {
            home.0.set_signals(exe, true).unwrap();
            assert_eq!(home.0.signals(exe), Some(true));
        }
        assert_eq!(home.0.signals(exe), Some(false), "it was told of the new place");
        let now = read_json(&file).unwrap();
        assert_eq!(now["hooks"]["Stop"].as_array().unwrap().len(), 2);
        assert_eq!(now["hooks"]["Stop"][1]["hooks"][0]["args"], json!(["--signal"]));
        assert!(now["hooks"]["Notification"][0]["matcher"].as_str().unwrap().contains("permission_prompt"));
        home.0.set_signals(moved, false).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs, "to the letter, in its own order");
        std::fs::write(&file, "{}").unwrap();
        home.0.set_signals(exe, true).unwrap();
        home.0.forget();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
        std::fs::write(&file, "{ // izoh\n}").unwrap();
        assert_eq!(home.0.set_signals(exe, true), Err("failed"), "what cannot be read is left alone");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ // izoh\n}");
    }

    /// With a settings folder of its own, so that the person's stay as they are:
    /// `CLAUDE_CONFIG_DIR=<new folder> cargo test -p yozma-app --lib the_real_claude_code -- --ignored`
    #[test]
    #[ignore = "needs Claude Code"]
    fn the_real_claude_code_is_told_and_forgets() {
        let folder = PathBuf::from(std::env::var_os("CLAUDE_CONFIG_DIR").expect("a settings folder of its own"));
        let (places, exe) = (Places::here().unwrap(), std::env::current_exe().unwrap());
        assert!(places.has(Assistant::ClaudeCode) && !places.knows(Assistant::ClaudeCode, &exe));
        for _ in 0..2 {
            assert_eq!(places.connect(Assistant::ClaudeCode, &exe), Ok(()));
            assert!(places.knows(Assistant::ClaudeCode, &exe));
        }
        let told = &read_json(&folder.join(".claude.json")).unwrap()["mcpServers"][NAME];
        assert_eq!((&told["args"], &told["command"]), (&json!([ARG]), &json!(exe.to_string_lossy())));
        assert_eq!(places.disconnect(Assistant::ClaudeCode), Ok(()));
        assert!(!places.knows(Assistant::ClaudeCode, &exe));
    }

    #[test]
    fn who_is_not_here_is_not_told() {
        let home = Home::new("none");
        assert!(!home.0.has(Assistant::ClaudeCode));
        assert_eq!(home.0.connect(Assistant::ClaudeCode, Path::new("Yozma")), Err("not_found"));
        assert_eq!(Assistant::parse("claude-code"), Some(Assistant::ClaudeCode));
        let snippet: Value = serde_json::from_str(&snippet(Path::new(r"C:\Y\Yozma.exe"))).unwrap();
        assert_eq!(snippet["mcpServers"]["yozma"]["command"], r"C:\Y\Yozma.exe");
    }
}
