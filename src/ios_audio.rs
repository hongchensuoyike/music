//! iOS audio-session interruptions and background playback, seen from the app.
//!
//! Rune's iOS host stops its display link and its poll when the screen locks, and the upstream
//! AudioQueue output uses a tight 3-buffer pool at the thread's default QoS. On modern iOS the
//! app is kept alive by the audio background mode, but its ordinary worker threads are throttled
//! while the screen is off, so playback starves at the hardware queue and the app's own poll
//! (track advance, load completion, sleep timer, lock-screen controls) never runs. The app keeps
//! that alive itself: a main-thread timer in the background invokes Rune's public iOS view hook
//! so `on_rest` keeps `State::poll` running, renews a UIKit background task while a song is
//! loading or playing, raises the audio worker thread's QoS, and queues `MPRemoteCommand` events
//! instead of relying on Rune's background wake path.
//!
//! Raw Objective-C pointers stop here: every other module stays under `#![deny(unsafe_code)]`.

#![allow(unsafe_code)]

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::now_playing::RemoteCommand;

/// Whether playback or a song load still needs the app alive in the background.
static BACKGROUND_WANTED: AtomicBool = AtomicBool::new(false);
/// Set only while the app-side background timer pokes Rune's `on_rest` hook.
static FORCED_TICK: AtomicBool = AtomicBool::new(false);
/// Remote commands received from the lock screen / headset, drained by `State::poll`.
static REMOTE_COMMANDS: Mutex<VecDeque<RemoteCommand>> = Mutex::new(VecDeque::new());
/// Cheap lock-free check for the background tick to notice a queued remote command.
static REMOTE_PENDING: AtomicBool = AtomicBool::new(false);
/// Waker stored from `setup`, so a remote command wakes the foreground event loop.
static REMOTE_WAKER: Mutex<Option<rune::Waker>> = Mutex::new(None);

/// Starts observing audio-session interruptions and background lifecycle. Call once during
/// setup; `waker` schedules a poll so an interruption is picked up even while the app sits idle.
pub(crate) fn install(waker: rune::Waker) {
    if let Ok(mut slot) = REMOTE_WAKER.lock() {
        *slot = Some(waker.clone());
    }
    imp::install(waker);
}

/// Consumes a pending "the system took our audio" notification.
pub(crate) fn take_interrupted() -> bool {
    imp::take_interrupted()
}

/// Claims the shared playback session again before starting audio.
pub(crate) fn ensure_active() -> bool {
    imp::ensure_active()
}

/// Records whether the app still has playback work that must survive the screen locking.
pub(crate) fn set_background_wanted(wanted: bool) {
    BACKGROUND_WANTED.store(wanted, Ordering::Release);
}

/// Queues a transport command from the system Now Playing surface and wakes the app. The command
/// is applied in `poll`, which our background tick keeps running while the screen is locked.
pub(crate) fn submit_remote_command(command: RemoteCommand) {
    if let Ok(mut queue) = REMOTE_COMMANDS.lock() {
        queue.push_back(command);
        REMOTE_PENDING.store(true, Ordering::Release);
    }
    let waker = REMOTE_WAKER.lock().ok().and_then(|slot| slot.clone());
    if let Some(waker) = waker {
        waker();
    }
    imp::tick_if_background();
}

/// Drains remote commands queued since the last poll.
pub(crate) fn take_remote_commands() -> Vec<RemoteCommand> {
    match REMOTE_COMMANDS.lock() {
        Ok(mut queue) => {
            let drained = queue.drain(..).collect();
            if queue.is_empty() {
                REMOTE_PENDING.store(false, Ordering::Release);
            }
            drained
        }
        Err(_) => Vec::new(),
    }
}

/// Runs the app's poll for a forced background tick, or only refreshes the background-wanted flag
/// when Rune invokes `on_rest` for its own reasons (idle rest, background entry, memory pressure).
pub(crate) fn rest_hook(s: &mut crate::model::State, tx: &mut rune::Tx) -> bool {
    if !cfg!(target_os = "ios") {
        return false;
    }
    if FORCED_TICK.load(Ordering::Acquire) {
        let clock = tx.clock();
        // A scratch Tx keeps background-only wakes/scrolls out of Rune's frame state: no frame
        // will run to drain them while the screen stays locked.
        let mut tick_tx = rune::Tx::default();
        let changed = s.poll(clock, &mut tick_tx);
        imp::update_background_task();
        changed
    } else {
        s.sync_background_wanted();
        imp::update_background_task();
        false
    }
}

/// Raises the Rune audio worker thread's effective QoS while playback runs. Rune names that
/// thread `rune-audio-output`; on iOS its default QoS gets app-napped once the screen locks.
pub(crate) fn prioritize_audio_worker() {
    imp::raise_audio_worker_qos();
}

#[cfg(target_os = "ios")]
mod imp {
    use super::*;
    use block2::RcBlock;
    use objc2::msg_send;
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::MainThreadMarker;
    use objc2_foundation::{NSError, NSString, NSTimer};
    use std::cell::RefCell;
    use std::ffi::{c_char, c_void};
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::ptr::{self, NonNull};
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering as AtomicOrdering};
    use std::sync::Once;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// `AVAudioSessionInterruptionTypeBegan` (`Ended` is `0`).
    const INTERRUPTION_TYPE_BEGAN: usize = 1;
    /// `UIApplicationStateBackground`.
    const UI_APPLICATION_STATE_BACKGROUND: isize = 2;
    /// UIKit's `UIBackgroundTaskInvalid`.
    const INVALID_BACKGROUND_TASK: usize = usize::MAX;
    /// Renew before UIKit's ~30 s window expires.
    const BACKGROUND_TASK_RENEW_MS: u64 = 25_000;
    /// Poll cadence while the screen is locked.
    const BACKGROUND_TICK_SECS: f64 = 0.10;
    /// `QOS_CLASS_USER_INTERACTIVE`.
    const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVAudioSessionInterruptionNotification: &'static NSString;
        static AVAudioSessionInterruptionTypeKey: &'static NSString;
    }

    unsafe extern "C" {
        fn pthread_from_mach_thread_np(thread: u32) -> *mut c_void;
        fn pthread_getname_np(thread: *mut c_void, name: *mut c_char, len: usize) -> i32;
        fn pthread_override_qos_class_start_np(
            thread: *mut c_void,
            qos_class: u32,
            relative_priority: i32,
        ) -> *mut c_void;
        fn pthread_override_qos_class_end_np(override_: *mut c_void) -> i32;
        fn task_threads(task: u32, act_list: *mut *mut u32, count: *mut u32) -> i32;
        fn mach_port_deallocate(task: u32, name: u32) -> i32;
        fn vm_deallocate(target: u32, address: usize, size: usize) -> i32;
        static mach_task_self_: u32;
    }

    static INSTALL: Once = Once::new();
    static INTERRUPTED: AtomicBool = AtomicBool::new(false);

    static BACKGROUND_TASK: AtomicUsize = AtomicUsize::new(INVALID_BACKGROUND_TASK);
    static BACKGROUND_TASK_STARTED_MS: AtomicU64 = AtomicU64::new(0);
    static AUDIO_QOS_OVERRIDE: Mutex<Option<usize>> = Mutex::new(None);

    thread_local! {
        static BACKGROUND_TIMER: RefCell<Option<Retained<NSTimer>>> = const { RefCell::new(None) };
    }

    fn now_epoch_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    fn app_state() -> isize {
        if MainThreadMarker::new().is_none() {
            return UI_APPLICATION_STATE_BACKGROUND;
        }
        // SAFETY: `UIApplication.sharedApplication` and `applicationState` are main-thread UIKit
        // queries and the class/selector exist on every iOS version this app supports.
        unsafe {
            let Some(cls) = AnyClass::get(c"UIApplication") else {
                return UI_APPLICATION_STATE_BACKGROUND;
            };
            let app: Retained<AnyObject> = msg_send![cls, sharedApplication];
            msg_send![&*app, applicationState]
        }
    }

    fn app_is_background() -> bool {
        app_state() == UI_APPLICATION_STATE_BACKGROUND
    }

    fn begin_background_task() {
        if MainThreadMarker::new().is_none() {
            return;
        }
        let now = now_epoch_ms();
        let current = BACKGROUND_TASK.load(AtomicOrdering::Acquire);
        if current != INVALID_BACKGROUND_TASK {
            let started = BACKGROUND_TASK_STARTED_MS.load(AtomicOrdering::Acquire);
            if now.saturating_sub(started) < BACKGROUND_TASK_RENEW_MS {
                return;
            }
        }
        // SAFETY: UIKit is linked by Rune's iOS host; `beginBackgroundTaskWithExpirationHandler:`
        // is a main-thread `UIApplication` selector and UIKit copies the expiration block.
        unsafe {
            let Some(cls) = AnyClass::get(c"UIApplication") else {
                return;
            };
            let app: Retained<AnyObject> = msg_send![cls, sharedApplication];
            let expiration = RcBlock::new(|| end_background_task());
            let task: usize =
                msg_send![&*app, beginBackgroundTaskWithExpirationHandler: &*expiration];
            if task != INVALID_BACKGROUND_TASK {
                BACKGROUND_TASK.store(task, AtomicOrdering::Release);
                BACKGROUND_TASK_STARTED_MS.store(now, AtomicOrdering::Release);
                if current != INVALID_BACKGROUND_TASK && current != task {
                    let _: () = msg_send![&*app, endBackgroundTask: current];
                }
            }
        }
    }

    fn end_background_task() {
        let task = BACKGROUND_TASK.swap(INVALID_BACKGROUND_TASK, AtomicOrdering::AcqRel);
        BACKGROUND_TASK_STARTED_MS.store(0, AtomicOrdering::Release);
        if task == INVALID_BACKGROUND_TASK || MainThreadMarker::new().is_none() {
            return;
        }
        // SAFETY: ends the task started in `begin_background_task` on the main thread.
        unsafe {
            let Some(cls) = AnyClass::get(c"UIApplication") else {
                return;
            };
            let app: Retained<AnyObject> = msg_send![cls, sharedApplication];
            let _: () = msg_send![&*app, endBackgroundTask: task];
        }
    }

    pub(crate) fn update_background_task() {
        if MainThreadMarker::new().is_none() {
            return;
        }
        if app_is_background() {
            start_timer();
            if BACKGROUND_WANTED.load(Ordering::Acquire) {
                begin_background_task();
            } else {
                end_background_task();
            }
        } else {
            stop_timer();
            end_background_task();
        }
    }

    /// Finds the app's `RuneView` (the window's root view controller's view) so we can call
    /// Rune's public iOS lifecycle hook without posting a system-wide notification.
    unsafe fn rune_view_ptr() -> *mut c_void {
        // SAFETY: main-thread UIKit queries; `RuneView` is registered by the Rune iOS host when
        // it builds the window's root view.
        unsafe {
            let Some(view_cls) = AnyClass::get(c"RuneView") else {
                return ptr::null_mut();
            };
            let Some(app_cls) = AnyClass::get(c"UIApplication") else {
                return ptr::null_mut();
            };
            let app: Retained<AnyObject> = msg_send![app_cls, sharedApplication];
            let Some(windows): Option<Retained<AnyObject>> = msg_send![&*app, windows] else {
                return ptr::null_mut();
            };
            let count: usize = msg_send![&*windows, count];
            for index in 0..count {
                let window: *mut AnyObject = msg_send![&*windows, objectAtIndex: index];
                if window.is_null() {
                    continue;
                }
                let controller: *mut AnyObject = msg_send![window, rootViewController];
                if controller.is_null() {
                    continue;
                }
                let view: *mut AnyObject = msg_send![controller, view];
                if view.is_null() {
                    continue;
                }
                let is_rune: Bool = msg_send![view, isKindOfClass: view_cls];
                if is_rune.as_bool() {
                    return view.cast::<c_void>();
                }
            }
            ptr::null_mut()
        }
    }

    unsafe extern "C" {
        fn rune_ios_view_memory_warning(view_ptr: *mut c_void);
    }

    fn force_tick() {
        if MainThreadMarker::new().is_none() {
            return;
        }
        FORCED_TICK.store(true, Ordering::SeqCst);
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let view = unsafe { rune_view_ptr() };
            if !view.is_null() {
                // SAFETY: `view` is the live RuneView on the main thread; Rune's exported FFI
                // forwards a memory-warning event which invokes our `on_rest` hook.
                unsafe { rune_ios_view_memory_warning(view) };
            }
        }));
        FORCED_TICK.store(false, Ordering::SeqCst);
    }

    fn start_timer() {
        if MainThreadMarker::new().is_none() {
            return;
        }
        let running = BACKGROUND_TIMER
            .with(|cell| cell.borrow().as_ref().is_some_and(|timer| timer.isValid()));
        if running {
            return;
        }
        let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
            let _ = catch_unwind(AssertUnwindSafe(background_tick));
        });
        // SAFETY: schedules a repeating Foundation timer on the main run loop; the block is
        // copied by Foundation and owns no borrowed references.
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_repeats_block(
                BACKGROUND_TICK_SECS,
                true,
                &block,
            )
        };
        BACKGROUND_TIMER.with(|cell| {
            *cell.borrow_mut() = Some(timer);
        });
    }

    fn stop_timer() {
        BACKGROUND_TIMER.with(|cell| {
            if let Some(timer) = cell.borrow_mut().take() {
                timer.invalidate();
            }
        });
    }

    fn background_tick() {
        // Active means a foreground transition has taken over; the foreground observer also
        // stops this timer, this is just a guard against a stale fire.
        if app_state() == 0 {
            stop_timer();
            end_background_task();
            return;
        }
        if !app_is_background() {
            return;
        }
        if BACKGROUND_WANTED.load(Ordering::Acquire) || REMOTE_PENDING.load(Ordering::Acquire) {
            force_tick();
        }
        update_background_task();
    }

    pub(crate) fn tick_if_background() {
        if !app_is_background() {
            return;
        }
        // The command's own poll (through `on_rest`) updates the wanted flag and restarts the
        // timer / background task if the command started playback or a load.
        force_tick();
        update_background_task();
    }

    pub(crate) fn raise_audio_worker_qos() {
        // SAFETY: ends a previous override on an old worker (if any) and walks this task's own
        // thread list; each thread port is deallocated after the query.
        unsafe {
            if let Ok(mut slot) = AUDIO_QOS_OVERRIDE.lock() {
                if let Some(previous) = slot.take() {
                    let _ = pthread_override_qos_class_end_np(previous as *mut c_void);
                }
            }
            let task = mach_task_self_;
            let mut list: *mut u32 = ptr::null_mut();
            let mut count: u32 = 0;
            if task_threads(task, &mut list, &mut count) != 0 || list.is_null() {
                return;
            }
            let mut found: Option<*mut c_void> = None;
            for index in 0..count as usize {
                let port = *list.add(index);
                let thread = pthread_from_mach_thread_np(port);
                if !thread.is_null() {
                    let mut name = [0 as c_char; 64];
                    if pthread_getname_np(thread, name.as_mut_ptr(), name.len()) == 0 {
                        let bytes =
                            std::slice::from_raw_parts(name.as_ptr().cast::<u8>(), name.len());
                        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
                        if &bytes[..end] == b"rune-audio-output" {
                            let override_ = pthread_override_qos_class_start_np(
                                thread,
                                QOS_CLASS_USER_INTERACTIVE,
                                0,
                            );
                            if !override_.is_null() {
                                found = Some(override_);
                            }
                        }
                    }
                }
                let _ = mach_port_deallocate(task, port);
            }
            let _ = vm_deallocate(
                task,
                list as usize,
                count as usize * std::mem::size_of::<u32>(),
            );
            if let Some(override_) = found {
                if let Ok(mut slot) = AUDIO_QOS_OVERRIDE.lock() {
                    *slot = Some(override_ as usize);
                }
            }
        }
    }

    /// Starts observing audio-session interruptions and background lifecycle. Call once during
    /// setup; `waker` schedules a poll so an interruption is picked up even while idle.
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
                    object: ptr::null::<AnyObject>(),
                    queue: ptr::null::<AnyObject>(),
                    usingBlock: &*block
                ];

                let enter = RcBlock::new(move |_note: *mut AnyObject| {
                    let _ = catch_unwind(AssertUnwindSafe(|| {
                        if MainThreadMarker::new().is_some() {
                            start_timer();
                            if BACKGROUND_WANTED.load(Ordering::Acquire) {
                                begin_background_task();
                            }
                        }
                    }));
                });
                let leave = RcBlock::new(move |_note: *mut AnyObject| {
                    let _ = catch_unwind(AssertUnwindSafe(|| {
                        if MainThreadMarker::new().is_some() {
                            stop_timer();
                            end_background_task();
                        }
                    }));
                });
                for (name_text, block_ref) in [
                    ("UIApplicationDidEnterBackgroundNotification", &enter),
                    ("UIApplicationWillEnterForegroundNotification", &leave),
                ] {
                    let observer_name = NSString::from_str(name_text);
                    let _token: Option<Retained<AnyObject>> = msg_send![
                        &*center,
                        addObserverForName: &*observer_name,
                        object: ptr::null::<AnyObject>(),
                        queue: ptr::null::<AnyObject>(),
                        usingBlock: &**block_ref
                    ];
                }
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
    pub(crate) fn tick_if_background() {}
    pub(crate) fn update_background_task() {}
    pub(crate) fn raise_audio_worker_qos() {}
}
