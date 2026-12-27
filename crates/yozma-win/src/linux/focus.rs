//! What kind of thing has the focus, from AT-SPI, which screen readers use. Apps tell of a change as it
//! happens and nobody can be asked for it later, so a thread listens and keeps the last one.
//!
//! Not every app takes part. Where nothing is known the text is pasted, as on the other systems.

use crate::insert::FocusKind;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use zbus::blocking::connection::Builder;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::zvariant::OwnedValue;
use zbus::{MatchRule, names::OwnedUniqueName, zvariant::OwnedObjectPath};

const REGISTRY: &str = "org.a11y.atspi.Registry";
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const TEXT: &str = "org.a11y.atspi.Text";

const ROLE_PASSWORD_TEXT: u32 = 40;
const STATE_EDITABLE: u32 = 7;
const STATE_FOCUSED: u32 = 12;
/// An app that is slow to answer is not waited for longer than this.
const PATIENCE: Duration = Duration::from_millis(300);
/// Reads at most this many characters: a dictation's field, not a book.
const MAX_FIELD_CHARS: i32 = 50_000;

/// Something in some app: who to ask, and for what.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    app: OwnedUniqueName,
    path: OwnedObjectPath,
}

static FOCUSED: Mutex<Option<Place>> = Mutex::new(None);
static BUS: OnceLock<Connection> = OnceLock::new();

/// Begins to listen, once.
pub(crate) fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let listen = || {
            if let Err(error) = listen() {
                log::info!("no one tells what has the focus: {error}");
            }
        };
        let _ = std::thread::Builder::new().name("yozma-focus".into()).spawn(listen);
    });
}

fn listen() -> zbus::Result<()> {
    let session = Connection::session()?;
    let answer = session.call_method(Some("org.a11y.Bus"), "/org/a11y/bus", Some("org.a11y.Bus"), "GetAddress", &())?;
    let address: String = answer.body().deserialize()?;
    let bus = Builder::address(address.as_str())?.method_timeout(PATIENCE).build()?;
    let rule = MatchRule::builder().msg_type(Type::Signal).interface("org.a11y.atspi.Event.Object")?.member("StateChanged")?;
    let events = MessageIterator::for_match_rule(rule.build(), &bus, Some(64))?;
    bus.call_method(Some(REGISTRY), "/org/a11y/atspi/registry", Some(REGISTRY), "RegisterEvent", &"object:state-changed:focused")?;
    let _ = BUS.set(bus);
    log::info!("apps tell what has the focus");
    for message in events {
        let message = message?;
        let header = message.header();
        let (Some(app), Some(path)) = (header.sender(), header.path()) else { continue };
        // The rest of the body differs between versions of AT-SPI, and is of no use here.
        let Some((state, on)) = first_two(&message) else { continue };
        if state != "focused" {
            continue;
        }
        let place = Place { app: app.to_owned().into(), path: path.to_owned().into() };
        let mut focused = FOCUSED.lock().unwrap();
        if on {
            *focused = Some(place);
        } else if focused.as_ref() == Some(&place) {
            *focused = None;
        }
    }
    Ok(())
}

fn first_two(message: &zbus::Message) -> Option<(String, bool)> {
    let body = message.body();
    let fields = body.deserialize::<zbus::zvariant::Structure<'_>>().ok()?.into_fields();
    let state = String::try_from(fields.first()?.try_clone().ok()?).ok()?;
    let on = i32::try_from(fields.get(1)?.try_clone().ok()?).ok()?;
    Some((state, on != 0))
}

fn ask<T>(place: &Place, interface: &str, method: &str) -> zbus::Result<T>
where
    T: for<'a> serde::Deserialize<'a> + zbus::zvariant::Type,
{
    let bus = BUS.get().ok_or(zbus::Error::InterfaceNotFound)?;
    bus.call_method(Some(place.app.as_ref()), place.path.as_ref(), Some(interface), method, &())?.body().deserialize()
}

fn kind_from(role: u32, states: &[u32]) -> FocusKind {
    let has = |state: u32| states.get(state as usize / 32).is_some_and(|bits| bits & (1 << (state % 32)) != 0);
    if !has(STATE_FOCUSED) {
        // It is in a window that is no longer in front.
        FocusKind::Unknown
    } else if role == ROLE_PASSWORD_TEXT {
        FocusKind::Password
    } else if has(STATE_EDITABLE) {
        FocusKind::Editable
    } else {
        FocusKind::Unknown
    }
}

fn is_silence(error: &zbus::Error) -> bool {
    matches!(error, zbus::Error::InputOutput(error) if error.kind() == std::io::ErrorKind::TimedOut)
}

pub(crate) fn kind() -> FocusKind {
    let Some(place) = FOCUSED.lock().unwrap().clone() else { return FocusKind::Unknown };
    let answer = ask::<u32>(&place, ACCESSIBLE, "GetRole").and_then(|role| Ok((role, ask::<Vec<u32>>(&place, ACCESSIBLE, "GetState")?)));
    match answer {
        Ok((role, states)) => kind_from(role, &states),
        Err(error) if is_silence(&error) => FocusKind::Undetermined,
        Err(_) => FocusKind::Unknown,
    }
}

/// The text of the focused field, and what identifies the field, so a later read can tell it is still
/// the same one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldText {
    pub identity: (String, String),
    pub text: String,
}

/// `None` for a password field, a field that is not a text field, or nothing focused. Call it from a
/// background thread.
pub fn read_focused_field() -> Option<FieldText> {
    if kind() != FocusKind::Editable {
        return None;
    }
    let place = FOCUSED.lock().unwrap().clone()?;
    let bus = BUS.get()?;
    let count = bus
        .call_method(
            Some(place.app.as_ref()),
            place.path.as_ref(),
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(TEXT, "CharacterCount"),
        )
        .ok()?;
    let count = i32::try_from(count.body().deserialize::<OwnedValue>().ok()?).ok()?;
    if count > MAX_FIELD_CHARS {
        return None;
    }
    let text = bus.call_method(Some(place.app.as_ref()), place.path.as_ref(), Some(TEXT), "GetText", &(0_i32, count)).ok()?;
    let text: String = text.body().deserialize().ok()?;
    Some(FieldText { identity: (place.app.to_string(), place.path.to_string()), text })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOCUSED_BIT: u32 = 1 << STATE_FOCUSED;
    const EDITABLE_BIT: u32 = 1 << STATE_EDITABLE;

    #[test]
    fn a_password_field_is_known_whatever_else_it_is() {
        assert_eq!(kind_from(ROLE_PASSWORD_TEXT, &[FOCUSED_BIT | EDITABLE_BIT, 0]), FocusKind::Password);
        assert_eq!(kind_from(79, &[FOCUSED_BIT | EDITABLE_BIT, 0]), FocusKind::Editable);
        assert_eq!(kind_from(43, &[FOCUSED_BIT, 0]), FocusKind::Unknown);
    }

    #[test]
    fn a_field_left_behind_in_another_window_says_nothing() {
        assert_eq!(kind_from(ROLE_PASSWORD_TEXT, &[EDITABLE_BIT, 0]), FocusKind::Unknown);
        assert_eq!(kind_from(ROLE_PASSWORD_TEXT, &[]), FocusKind::Unknown);
    }
}
