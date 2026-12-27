//! Keyboards as the kernel gives them, for Wayland, where no app may hear keys pressed in another or
//! send keys to it. Both take the person's permission, given once with their password: a udev rule that
//! lets whoever sits at the computer read its keyboards and make a virtual one.

use super::session::{PlatformError, failed};
use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, Device, EventType, InputEvent, KeyCode};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

const OWN_NAME: &str = "Yozma keyboard";
const UINPUT: &str = "/dev/uinput";
/// A desktop needs a moment to notice a keyboard that has just been plugged in.
const SETTLE: Duration = Duration::from_millis(500);
/// Some apps lose a modifier that comes in the same instant as its key.
const BETWEEN: Duration = Duration::from_millis(6);

#[cfg(test)]
pub(crate) const RULE_FILE: &str = "/etc/udev/rules.d/70-yozma.rules";

/// Run as root, once, by `pkexec`. The rule gives access to the person at the screen and to nobody
/// signed in from elsewhere, and is taken away with the package.
pub(crate) const ALLOW_SCRIPT: &str = r#"set -e
cat > /etc/udev/rules.d/70-yozma.rules <<'RULE'
# Yozma: the person at this computer may read its keyboards and type through a virtual one.
KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"
SUBSYSTEM=="input", KERNEL=="event*", ENV{ID_INPUT_KEYBOARD}=="1", TAG+="uaccess"
RULE
echo uinput > /etc/modules-load.d/yozma.conf
modprobe uinput || true
udevadm control --reload
udevadm trigger --action=change --subsystem-match=input
udevadm trigger --action=change --subsystem-match=misc --sysname-match=uinput
udevadm settle --timeout=5 || true
"#;

fn is_keyboard(device: &Device) -> bool {
    device.name() != Some(OWN_NAME)
        && device.supported_keys().is_some_and(|keys| {
            [KeyCode::KEY_ENTER, KeyCode::KEY_A, KeyCode::KEY_Z, KeyCode::KEY_RIGHTCTRL].iter().all(|key| keys.contains(*key))
        })
}

/// The keyboards that may be read now, all but Yozma's own.
pub(crate) fn keyboards() -> Vec<(PathBuf, Device)> {
    evdev::enumerate().filter(|(_, device)| is_keyboard(device)).collect()
}

/// Whether keys can be both heard and sent.
pub(crate) fn are_allowed() -> bool {
    std::fs::OpenOptions::new().write(true).open(UINPUT).is_ok() && !keyboards().is_empty()
}

static KEYBOARD: Mutex<Option<VirtualDevice>> = Mutex::new(None);

fn plug_in() -> Result<VirtualDevice, PlatformError> {
    let mut keys = AttributeSet::<KeyCode>::new();
    // A whole keyboard: a desktop takes something with four keys for a remote control, and ignores it.
    for code in KeyCode::KEY_ESC.code()..=KeyCode::KEY_DELETE.code() {
        keys.insert(KeyCode::new(code));
    }
    let device = VirtualDevice::builder().and_then(|builder| builder.name(OWN_NAME).with_keys(&keys)).and_then(|builder| builder.build());
    let device = device.map_err(failed)?;
    std::thread::sleep(SETTLE);
    Ok(device)
}

/// Ahead of time, so that the first paste does not wait for it.
pub(crate) fn prepare() {
    let mut keyboard = KEYBOARD.lock().unwrap();
    if keyboard.is_none() {
        match plug_in() {
            Ok(device) => *keyboard = Some(device),
            Err(error) => log::warn!("no keyboard to type with: {error}"),
        }
    }
}

/// Presses these keys in order and lets them go the other way round.
pub(crate) fn press(codes: &[u16]) -> Result<(), PlatformError> {
    let mut keyboard = KEYBOARD.lock().unwrap();
    if keyboard.is_none() {
        *keyboard = Some(plug_in()?);
    }
    let Some(device) = keyboard.as_mut() else { return Err(PlatformError("no keyboard to type with".into())) };
    let steps = codes.iter().map(|code| (*code, 1)).chain(codes.iter().rev().map(|code| (*code, 0)));
    let mut result = Ok(());
    for (code, value) in steps {
        // A key once pressed must be let go, whatever went wrong between.
        let sent = device.emit(&[InputEvent::new(EventType::KEY.0, code, value)]).map_err(failed);
        result = result.and(sent);
        std::thread::sleep(BETWEEN);
    }
    if result.is_err() {
        *keyboard = None;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_goes_where_the_package_takes_it_away_from() {
        assert!(ALLOW_SCRIPT.contains(&format!("cat > {RULE_FILE} ")));
        assert!(ALLOW_SCRIPT.contains(r#"TAG+="uaccess""#), "only whoever is at the screen");
        assert!(!ALLOW_SCRIPT.contains("MODE="), "never everybody");
    }

    #[test]
    fn the_script_is_one_a_shell_can_read() {
        let read = std::process::Command::new("sh").args(["-n", "-c", ALLOW_SCRIPT]).status().unwrap();
        assert!(read.success());
    }
}
