//! Which programs have a microphone open right now, as Core Audio tells it from macOS 14.2 on. It
//! says who, never what: no sound is read.

use crate::PlatformError;
use std::ffi::c_void;
use std::path::Path;
use std::ptr::null;

type AudioObjectId = u32;

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

const SYSTEM: AudioObjectId = 1;
const PROCESSES: u32 = u32::from_be_bytes(*b"prs#");
const PROCESS_PID: u32 = u32::from_be_bytes(*b"ppid");
const PROCESS_LISTENS: u32 = u32::from_be_bytes(*b"piri");
const GLOBAL: u32 = u32::from_be_bytes(*b"glob");
const LONGEST_PATH: usize = 4 * 1024;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyDataSize(
        object: AudioObjectId,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
    ) -> i32;
    fn AudioObjectGetPropertyData(
        object: AudioObjectId,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

unsafe extern "C" {
    fn proc_pidpath(pid: i32, buffer: *mut c_void, size: u32) -> i32;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicUser {
    /// The program's name in lower case.
    pub id: String,
    /// As the person knows it, such as "Google Chrome".
    pub name: String,
}

#[derive(Default)]
pub struct MicUse;

fn read<T: Default + Clone>(object: AudioObjectId, selector: u32, most: Option<usize>) -> Result<Vec<T>, PlatformError> {
    let address = Address { selector, scope: GLOBAL, element: 0 };
    let failed = |status: i32| PlatformError(format!("Core Audio said {status}"));
    let one = size_of::<T>();
    unsafe {
        let mut size = most.map_or(0, |count| count * one) as u32;
        if most.is_none() {
            let status = AudioObjectGetPropertyDataSize(object, &address, 0, null(), &mut size);
            if status != 0 {
                return Err(failed(status));
            }
        }
        let mut data = vec![T::default(); size as usize / one];
        let status = AudioObjectGetPropertyData(object, &address, 0, null(), &mut size, data.as_mut_ptr().cast());
        if status != 0 {
            return Err(failed(status));
        }
        // Someone may have left between the two calls.
        data.truncate(size as usize / one);
        Ok(data)
    }
}

impl MicUse {
    /// Fails on a Mac older than 14.2, which does not tell.
    pub fn new() -> Result<Self, PlatformError> {
        read::<AudioObjectId>(SYSTEM, PROCESSES, None).map(|_| Self)
    }

    /// Everyone but Yozma itself. A program using two microphones is there once.
    pub fn now(&self) -> Result<Vec<MicUser>, PlatformError> {
        let mut users: Vec<MicUser> = read::<AudioObjectId>(SYSTEM, PROCESSES, None)?
            .into_iter()
            .filter(|&process| {
                read::<u32>(process, PROCESS_LISTENS, Some(1)).is_ok_and(|listens| listens.first().is_some_and(|&on| on != 0))
            })
            .filter_map(|process| read::<i32>(process, PROCESS_PID, Some(1)).ok()?.first().copied())
            .filter(|&pid| pid != std::process::id() as i32)
            .filter_map(user_of)
            .collect();
        users.sort_by(|a, b| a.id.cmp(&b.id));
        users.dedup_by(|a, b| a.id == b.id);
        Ok(users)
    }
}

fn user_of(pid: i32) -> Option<MicUser> {
    let mut buffer = vec![0u8; LONGEST_PATH];
    let length = unsafe { proc_pidpath(pid, buffer.as_mut_ptr().cast(), LONGEST_PATH as u32) };
    let path = String::from_utf8_lossy(buffer.get(..usize::try_from(length).ok()?)?).into_owned();
    // The calls of FaceTime and of the iPhone run in the system's own programs.
    let name = match name_of(Path::new(&path))? {
        name if matches!(name.as_str(), "avconferenced" | "callservicesd") => "FaceTime".to_string(),
        name => name,
    };
    Some(MicUser { id: name.to_lowercase(), name })
}

/// Often it is a helper inside the app that listens: the outermost bundle names the app.
fn name_of(path: &Path) -> Option<String> {
    let bundle = path.ancestors().filter(|part| part.extension().is_some_and(|extension| extension == "app")).last();
    Some(bundle.unwrap_or(path).file_stem()?.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::name_of;
    use std::path::Path;

    #[test]
    fn a_helper_goes_by_the_name_of_its_app() {
        let helper = "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Helpers/Google Chrome Helper.app/Contents/MacOS/Google Chrome Helper";
        assert_eq!(name_of(Path::new(helper)).as_deref(), Some("Google Chrome"));
        assert_eq!(name_of(Path::new("/usr/libexec/avconferenced")).as_deref(), Some("avconferenced"));
    }
}
