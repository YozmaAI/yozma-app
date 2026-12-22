//! Which programs have a microphone open right now, from the sound sessions Windows keeps. It says
//! who, never what: no sound is read.

use std::collections::HashSet;
use std::marker::PhantomData;
use std::path::Path;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
    MMDeviceEnumerator, eCapture,
};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::core::{HSTRING, Interface as _, PWSTR, Result, w};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicUser {
    /// The program's file name in lower case, without `.exe`.
    pub id: String,
    /// As its maker calls it, such as "Google Chrome".
    pub name: String,
}

/// Lives on a thread of its own, which it sets up for the system's sound calls.
pub struct MicUse {
    devices: IMMDeviceEnumerator,
    /// Last, so that COM is still there when `devices` lets go.
    _com: Com,
}

struct Com(PhantomData<*const ()>);

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

impl MicUse {
    pub fn new() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let com = Com(PhantomData);
            Ok(Self { devices: CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?, _com: com })
        }
    }

    /// Everyone but Yozma itself. A program using two microphones is there once.
    pub fn now(&self) -> Result<Vec<MicUser>> {
        let mut pids = HashSet::new();
        unsafe {
            let devices = self.devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
            for index in 0..devices.GetCount()? {
                // One that was unplugged a moment ago hides nobody on the others.
                let _ = devices.Item(index).and_then(|device| active_sessions(&device, &mut pids));
            }
        }
        // 0 is a session shared by several programs: there is nobody to name.
        pids.remove(&0);
        pids.remove(&std::process::id());
        let mut users: Vec<MicUser> = pids.into_iter().filter_map(user_of).collect();
        users.sort_by(|a, b| a.id.cmp(&b.id));
        users.dedup_by(|a, b| a.id == b.id);
        Ok(users)
    }
}

unsafe fn active_sessions(device: &IMMDevice, pids: &mut HashSet<u32>) -> Result<()> {
    unsafe {
        let sessions = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?.GetSessionEnumerator()?;
        for index in 0..sessions.GetCount()? {
            let Ok(session) = sessions.GetSession(index).and_then(|session| session.cast::<IAudioSessionControl2>()) else { continue };
            if session.GetState().is_ok_and(|state| state == AudioSessionStateActive)
                && let Ok(pid) = session.GetProcessId()
            {
                pids.insert(pid);
            }
        }
    }
    Ok(())
}

fn user_of(pid: u32) -> Option<MicUser> {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    let read = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_FORMAT(0), PWSTR(buffer.as_mut_ptr()), &mut length);
        let _ = CloseHandle(process);
        read
    };
    read.ok()?;
    let path = String::from_utf16_lossy(&buffer[..length as usize]);
    let stem = Path::new(&path).file_stem()?.to_string_lossy().into_owned();
    Some(MicUser { id: stem.to_lowercase(), name: description_of(&path).unwrap_or(stem) })
}

/// The description in the program's own file, in the first language it has one.
fn description_of(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    let mut data = vec![0u8; unsafe { GetFileVersionInfoSizeW(&path, None) } as usize];
    if data.is_empty() {
        return None;
    }
    let (mut at, mut length) = (std::ptr::null_mut(), 0u32);
    unsafe {
        GetFileVersionInfoW(&path, None, data.len() as u32, data.as_mut_ptr().cast()).ok()?;
        if !VerQueryValueW(data.as_ptr().cast(), w!(r"\VarFileInfo\Translation"), &mut at, &mut length).as_bool() || length < 4 {
            return None;
        }
        let [language, page] = at.cast::<[u16; 2]>().read_unaligned();
        let entry = HSTRING::from(format!(r"\StringFileInfo\{language:04x}{page:04x}\FileDescription"));
        if !VerQueryValueW(data.as_ptr().cast(), &entry, &mut at, &mut length).as_bool() || at.is_null() {
            return None;
        }
        // The length counts characters, with the closing zero among them.
        let text: Vec<u16> = (0..length as usize).map(|index| at.cast::<u16>().add(index).read_unaligned()).collect();
        let text = String::from_utf16_lossy(&text);
        let text = text.trim_matches(['\0', ' ']);
        (!text.is_empty() && text.chars().count() <= 60).then(|| text.to_string())
    }
}
