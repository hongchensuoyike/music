//! iOS audio-session interruptions, seen from the app.
//!
//! Rune's `AudioClipPlayer` reports `is_playing()` from its own playback phase. When iOS
//! interrupts the audio session (another app takes the audio, a call, Siri), the system stops
//! pulling buffers from the output queue, but the player keeps claiming it is playing and the
//! transport stays on "pause". This module watches `AVAudioSessionInterruptionNotification`,
//! wakes the app so `poll` can show the paused state (and also reconcile a frozen position),
//! and re-activates the session before playback starts again. Other platforms use the no-op
//! implementations at the bottom.
//!
//! Raw Objective-C pointers stop here: every other module stays under `#![deny(unsafe_code)]`.

#![allow(unsafe_code)]

#[cfg(target_os = "ios")]
mod imp {
    use block2::RcBlock;
    use objc2::msg_send;
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::{NSError, NSString};
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Once;

    /// `AVAudioSessionInterruptionTypeBegan` (`Ended` is `0`).
    const INTERRUPTION_TYPE_BEGAN: usize = 1;

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVAudioSessionInterruptionNotification: &'static NSString;
        static AVAudioSessionInterruptionTypeKey: &'static NSString;
    }

    static INSTALL: Once = Once::new();
    static INTERRUPTED: AtomicBool = AtomicBool::new(false);

    /// Starts observing audio-session interruptions. Call once during setup; `waker` schedules
    /// a poll so an interruption is picked up even while the app sits idle on the list.
    pub(crate) fn install(waker: rune::Waker) {
        INSTALL.call_once(|| {
            let Some(center_cls) = AnyClass::get(c"NSNotificationCenter") else {
                return;
            };
            let block = RcBlock::new(move |note: *mut AnyObject| {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    // SAFETY: `AVAudioSessionInterruptionTypeKey` is an immutable static NSString.
                    let began =
                        unsafe { notification_uint(note, AVAudioSessionInterruptionTypeKey) }
                            == Some(INTERRUPTION_TYPE_BEGAN);
                    if began {
                        INTERRUPTED.store(true, Ordering::Release);
                        waker();
                    }
                }));
            });
            // SAFETY: the default center lives for the process, the name is an immutable static
            // NSString, object/queue are null (deliver on the posting thread for any sender), and
            // the center retains the observer until it is removed (we keep it for the app's life).
            unsafe {
                let center: Retained<AnyObject> = msg_send![center_cls, defaultCenter];
                let name = AVAudioSessionInterruptionNotification;
                let _token: Option<Retained<AnyObject>> = msg_send![
                    &*center,
                    addObserverForName: name,
                    object: std::ptr::null::<AnyObject>(),
                    queue: std::ptr::null::<AnyObject>(),
                    usingBlock: &*block
                ];
            }
        });
    }

    /// Consumes a pending "the system took our audio" notification.
    pub(crate) fn take_interrupted() -> bool {
        INTERRUPTED.swap(false, Ordering::AcqRel)
    }

    /// Claims the shared playback session again before starting audio. Returns `false` when
    /// iOS still hands the audio to someone else; the caller leaves the transport paused rather
    /// than starting a queue that cannot pull buffers.
    pub(crate) fn ensure_active() -> bool {
        autoreleasepool(|_| {
            let Some(cls) = AnyClass::get(c"AVAudioSession") else {
                return true;
            };
            // SAFETY: `AVAudioSession.sharedInstance` is a process-lifetime singleton and
            // `setActive:error:` matches AVFAudio's Objective-C signature.
            unsafe {
                let session: Retained<AnyObject> = msg_send![cls, sharedInstance];
                let active_res: Result<(), Retained<NSError>> =
                    msg_send![&*session, setActive: Bool::YES, error: _];
                // An active session supersedes any interruption notification still queued:
                // starting playback must never be undone by one from before this moment.
                if active_res.is_ok() {
                    INTERRUPTED.store(false, Ordering::Release);
                }
                active_res.is_ok()
            }
        })
    }

    /// # Safety
    /// `note` must be null or a live `NSNotification` pointer delivered by the notification
    /// center.
    unsafe fn notification_uint(note: *mut AnyObject, key: &NSString) -> Option<usize> {
        if note.is_null() {
            return None;
        }
        // SAFETY: `note` is a live `NSNotification`; `userInfo` and `objectForKey:` return
        // retained Foundation objects, and `AVAudioSession` numeric keys hold an NSNumber.
        unsafe {
            let note = &*note;
            let info: Option<Retained<AnyObject>> = msg_send![note, userInfo];
            let info = info?;
            let val: Option<Retained<AnyObject>> = msg_send![&*info, objectForKey: key];
            let val = val?;
            let number: usize = msg_send![&*val, unsignedIntegerValue];
            Some(number)
        }
    }
}

#[cfg(not(target_os = "ios"))]
mod imp {
    pub(crate) fn install(_waker: rune::Waker) {}
    pub(crate) fn take_interrupted() -> bool {
        false
    }
    pub(crate) fn ensure_active() -> bool {
        true
    }
}

pub(crate) use imp::{ensure_active, install, take_interrupted};
