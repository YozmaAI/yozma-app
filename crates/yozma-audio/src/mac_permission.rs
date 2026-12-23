//! Whether macOS lets Yozma hear the microphone. It never says no to opening one: without the
//! permission the microphone opens as usual and gives nothing but zeros. So the permission is
//! looked at first, and asked for before the first microphone is opened.

use crate::MicPermission;
use block2::RcBlock;
use objc2::runtime::Bool;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use std::sync::mpsc;
use std::time::Duration;

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeAudio: &'static NSString;
}

/// The person may first have to find the question behind other windows.
const LONGEST_ANSWER: Duration = Duration::from_secs(60);

pub fn permission() -> MicPermission {
    let status: isize = unsafe { msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeAudio] };
    match status {
        0 => MicPermission::NotAsked,
        3 => MicPermission::Given,
        _ => MicPermission::Blocked,
    }
}

/// Shows the system's own question and waits for the answer: not for the thread that draws.
pub fn ask() {
    let (answered, answer) = mpsc::channel();
    let handler = RcBlock::new(move |given: Bool| {
        let _ = answered.send(given.as_bool());
    });
    let _: () = unsafe { msg_send![class!(AVCaptureDevice), requestAccessForMediaType: AVMediaTypeAudio, completionHandler: &*handler] };
    log::info!("mic: asked macOS for the microphone");
    log::info!("mic: macOS answered: {:?}", answer.recv_timeout(LONGEST_ANSWER));
}
