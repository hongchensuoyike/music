//! System Now Playing metadata and remote transport controls.
//!
//! On iOS, [`set_now_playing`] publishes track metadata, artwork and playback state to
//! `MPNowPlayingInfoCenter` (the lock screen, Control Center, Dynamic Island and CarPlay), and
//! [`set_remote_command_handler`] routes `MPRemoteCommandCenter` commands (play/pause, next,
//! previous, scrubbing) back to the app. Other platforms treat both calls as no-ops.

#![allow(unsafe_code)]

use std::sync::Arc;

/// Metadata and playback state shown by the system Now Playing surfaces.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowPlayingInfo {
    /// Song title.
    pub title: String,
    /// Artist or performer.
    pub artist: String,
    /// Album title, when known.
    pub album: String,
    /// Total duration of the current track in milliseconds.
    pub duration_ms: u64,
    /// Current playback position in milliseconds.
    pub elapsed_ms: u64,
    /// Whether audio is currently playing (sets the system playback rate).
    pub playing: bool,
    /// Zero-based position of the song in the library queue, when known.
    pub queue_index: Option<u32>,
    /// Total songs in the library queue, when known.
    pub queue_count: Option<u32>,
    /// Cover image bytes (PNG, JPEG or WebP), when the song has one.
    pub artwork: Option<Arc<[u8]>>,
}

/// A transport command initiated from the system Now Playing UI or a headset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "ios"), allow(dead_code))] // only the iOS remote center builds one
pub enum RemoteCommand {
    /// Play the current track.
    Play,
    /// Pause playback.
    Pause,
    /// Toggle between playing and paused.
    TogglePlayPause,
    /// Advance to the next track.
    NextTrack,
    /// Return to the previous track.
    PreviousTrack,
    /// Seek to an absolute position in milliseconds.
    SeekMs(u64),
}

pub(crate) type RemoteHandler = Arc<dyn Fn(RemoteCommand) + Send + Sync + 'static>;

/// Publishes `info` as the app's Now Playing item, or clears it when `None`.
///
/// Call on the main thread. On platforms without a system Now Playing surface this does nothing.
pub fn set_now_playing(info: Option<&NowPlayingInfo>) {
    #[cfg(target_os = "ios")]
    imp::set_now_playing(info);
    #[cfg(not(target_os = "ios"))]
    let _ = info;
}

/// Ensures iOS plays audio through the playback audio session (so the Ring/Silent switch does
/// not mute music and the app keeps playing with the screen locked). No-op elsewhere.
pub fn ensure_playback_session() {
    #[cfg(target_os = "ios")]
    imp::ensure_playback_session();
}

/// Installs (or clears) the handler receiving remote transport commands from the system.
///
/// Call on the main thread during app startup. On platforms without system remote controls this
/// does nothing.
pub fn set_remote_command_handler(handler: Option<Box<dyn Fn(RemoteCommand) + Send + Sync>>) {
    let handler: Option<RemoteHandler> = handler.map(Arc::from);
    #[cfg(target_os = "ios")]
    imp::set_remote_command_handler(handler);
    #[cfg(not(target_os = "ios"))]
    let _ = handler;
}

#[cfg(target_os = "ios")]
mod imp {
    use super::{NowPlayingInfo, RemoteCommand, RemoteHandler};
    use block2::RcBlock;
    use objc2::encode::{Encode, Encoding};
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::{NSData, NSMutableDictionary, NSNumber, NSObject, NSString};
    use std::cell::RefCell;
    use std::ptr;
    use std::sync::{Arc, Mutex, OnceLock};

    #[link(name = "MediaPlayer", kind = "framework")]
    unsafe extern "C" {
        static MPMediaItemPropertyTitle: &'static NSString;
        static MPMediaItemPropertyArtist: &'static NSString;
        static MPMediaItemPropertyAlbumTitle: &'static NSString;
        static MPMediaItemPropertyPlaybackDuration: &'static NSString;
        static MPMediaItemPropertyArtwork: &'static NSString;
        static MPNowPlayingInfoPropertyElapsedPlaybackTime: &'static NSString;
        static MPNowPlayingInfoPropertyPlaybackRate: &'static NSString;
        static MPNowPlayingInfoPropertyDefaultPlaybackRate: &'static NSString;
        static MPNowPlayingInfoPropertyMediaType: &'static NSString;
        static MPNowPlayingInfoPropertyPlaybackQueueIndex: &'static NSString;
        static MPNowPlayingInfoPropertyPlaybackQueueCount: &'static NSString;
        static MPMediaItemPropertyAlbumTrackNumber: &'static NSString;
        static MPMediaItemPropertyAlbumTrackCount: &'static NSString;
    }

    #[link(name = "UIKit", kind = "framework")]
    unsafe extern "C" {}

    /// CoreGraphics `CGSize` ABI for `-[MPMediaItemArtwork initWithBoundsSize:requestHandler:]`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    // SAFETY: matches CoreGraphics' `{CGSize=dd}` encoding.
    unsafe impl Encode for CGSize {
        const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
    }

    struct ArtworkCache {
        hash: u64,
        len: usize,
        artwork: Retained<AnyObject>,
    }

    thread_local! {
        static ARTWORK: RefCell<Option<ArtworkCache>> = const { RefCell::new(None) };
    }

    fn handler_slot() -> &'static Mutex<Option<RemoteHandler>> {
        static HANDLER: OnceLock<Mutex<Option<RemoteHandler>>> = OnceLock::new();
        HANDLER.get_or_init(|| Mutex::new(None))
    }

    fn commands_registered() -> &'static OnceLock<()> {
        static REGISTERED: OnceLock<()> = OnceLock::new();
        &REGISTERED
    }

    fn dispatch(command: RemoteCommand) {
        let handler = handler_slot()
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(Arc::clone));
        if let Some(handler) = handler {
            handler(command);
        }
    }

    unsafe fn add_target(command: *mut AnyObject, block: RcBlock<dyn Fn(*mut AnyObject) -> isize>) {
        // SAFETY: `command` is a live `MPRemoteCommand` from `MPRemoteCommandCenter`; the method
        // copies the handler block, and `isize` matches `MPRemoteCommandHandlerStatus` (`NSInteger`).
        unsafe {
            let _: *mut AnyObject = msg_send![command, addTargetWithHandler: &*block];
        }
    }

    /// Registers the remote command handlers once per process.
    fn ensure_commands() {
        commands_registered().get_or_init(|| {
            // SAFETY: `MPRemoteCommandCenter` is linked from MediaPlayer and
            // `sharedCommandCenter` returns a process-lifetime singleton.
            unsafe {
                let Some(cls) = AnyClass::get(c"MPRemoteCommandCenter") else {
                    return;
                };
                let center: Retained<AnyObject> = msg_send![cls, sharedCommandCenter];

                let pause: *mut AnyObject = msg_send![&*center, pauseCommand];
                add_target(
                    pause,
                    RcBlock::new(move |_event: *mut AnyObject| -> isize {
                        dispatch(RemoteCommand::Pause);
                        0isize
                    }),
                );

                let play: *mut AnyObject = msg_send![&*center, playCommand];
                add_target(
                    play,
                    RcBlock::new(move |_event: *mut AnyObject| -> isize {
                        dispatch(RemoteCommand::Play);
                        0isize
                    }),
                );

                let toggle: *mut AnyObject = msg_send![&*center, togglePlayPauseCommand];
                add_target(
                    toggle,
                    RcBlock::new(move |_event: *mut AnyObject| -> isize {
                        dispatch(RemoteCommand::TogglePlayPause);
                        0isize
                    }),
                );

                let next: *mut AnyObject = msg_send![&*center, nextTrackCommand];
                add_target(
                    next,
                    RcBlock::new(move |_event: *mut AnyObject| -> isize {
                        dispatch(RemoteCommand::NextTrack);
                        0isize
                    }),
                );

                let prev: *mut AnyObject = msg_send![&*center, previousTrackCommand];
                add_target(
                    prev,
                    RcBlock::new(move |_event: *mut AnyObject| -> isize {
                        dispatch(RemoteCommand::PreviousTrack);
                        0isize
                    }),
                );

                // Many Bluetooth car kits and headsets send the track buttons as a skip or
                // seek-forward/backward command instead of next/previous track. A music
                // library has no fixed skip interval, so these all mean the same thing here.
                let skip_forward: *mut AnyObject = msg_send![&*center, skipForwardCommand];
                add_target(
                    skip_forward,
                    RcBlock::new(move |_event: *mut AnyObject| -> isize {
                        dispatch(RemoteCommand::NextTrack);
                        0isize
                    }),
                );
                let skip_backward: *mut AnyObject = msg_send![&*center, skipBackwardCommand];
                add_target(
                    skip_backward,
                    RcBlock::new(move |_event: *mut AnyObject| -> isize {
                        dispatch(RemoteCommand::PreviousTrack);
                        0isize
                    }),
                );
                let seek_forward: *mut AnyObject = msg_send![&*center, seekForwardCommand];
                add_target(
                    seek_forward,
                    RcBlock::new(move |_event: *mut AnyObject| -> isize {
                        dispatch(RemoteCommand::NextTrack);
                        0isize
                    }),
                );
                let seek_backward: *mut AnyObject = msg_send![&*center, seekBackwardCommand];
                add_target(
                    seek_backward,
                    RcBlock::new(move |_event: *mut AnyObject| -> isize {
                        dispatch(RemoteCommand::PreviousTrack);
                        0isize
                    }),
                );

                let seek: *mut AnyObject = msg_send![&*center, changePlaybackPositionCommand];
                add_target(
                    seek,
                    RcBlock::new(move |event: *mut AnyObject| -> isize {
                        if event.is_null() {
                            return 0isize;
                        }
                        // SAFETY: `MPChangePlaybackPositionCommandEvent.positionTime` is an
                        // `NSTimeInterval` (`f64`) in seconds.
                        let seconds: f64 = msg_send![event, positionTime];
                        let ms = if seconds.is_finite() && seconds > 0.0 {
                            (seconds * 1000.0).round() as u64
                        } else {
                            0
                        };
                        dispatch(RemoteCommand::SeekMs(ms));
                        0isize
                    }),
                );

                set_commands_enabled(false);
            }
        });
    }

    fn set_commands_enabled(enabled: bool) {
        // SAFETY: standard `MPRemoteCommandCenter` command properties and `setEnabled:`.
        unsafe {
            let Some(cls) = AnyClass::get(c"MPRemoteCommandCenter") else {
                return;
            };
            let center: Retained<AnyObject> = msg_send![cls, sharedCommandCenter];
            let flag = if enabled { Bool::YES } else { Bool::NO };
            let commands: [*mut AnyObject; 10] = [
                msg_send![&*center, pauseCommand],
                msg_send![&*center, playCommand],
                msg_send![&*center, togglePlayPauseCommand],
                msg_send![&*center, nextTrackCommand],
                msg_send![&*center, previousTrackCommand],
                msg_send![&*center, skipForwardCommand],
                msg_send![&*center, skipBackwardCommand],
                msg_send![&*center, seekForwardCommand],
                msg_send![&*center, seekBackwardCommand],
                msg_send![&*center, changePlaybackPositionCommand],
            ];
            for command in commands {
                if !command.is_null() {
                    let _: () = msg_send![command, setEnabled: flag];
                }
            }
        }
    }

    pub(super) fn set_remote_command_handler(handler: Option<RemoteHandler>) {
        ensure_commands();
        if let Ok(mut slot) = handler_slot().lock() {
            *slot = handler;
        }
    }

    pub(super) fn ensure_playback_session() {
        // SAFETY: `AVAudioSession` is an AVFAudio singleton; the selectors match its
        // Objective-C signatures and the error pointers are null or autoreleased NSError *.
        unsafe {
            let Some(cls) = AnyClass::get(c"AVAudioSession") else {
                return;
            };
            let raw: *mut AnyObject = msg_send![cls, sharedInstance];
            let Some(session) = Retained::retain(raw) else {
                return;
            };
            let category = NSString::from_str("AVAudioSessionCategoryPlayback");
            let mut category_err: *mut AnyObject = ptr::null_mut();
            let _: Bool = msg_send![
                &session,
                setCategory: &*category,
                error: &raw mut category_err
            ];
            let mut active_err: *mut AnyObject = ptr::null_mut();
            let _: Bool = msg_send![&session, setActive: Bool::YES, error: &raw mut active_err];
        }
    }

    fn fnv1a(bytes: &[u8]) -> u64 {
        let mut hash = 0xcbf29ce484222325u64;
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x00000100000001b3);
        }
        hash
    }

    /// Decodes `bytes` to a `UIImage`, wraps it in an `MPMediaItemArtwork`, and caches it for the
    /// current cover so pause/play updates do not decode it again.
    fn artwork_pointer(bytes: &[u8]) -> Option<*const AnyObject> {
        let hash = fnv1a(bytes);
        ARTWORK.with(|cell| {
            let mut cache = cell.borrow_mut();
            if let Some(current) = cache.as_ref() {
                if current.hash == hash && current.len == bytes.len() {
                    return Some(Retained::as_ptr(&current.artwork) as *const AnyObject);
                }
            }
            // SAFETY: UIKit and MediaPlayer are linked; `UIImage imageWithData:` and
            // `MPMediaItemArtwork initWithBoundsSize:requestHandler:` match their iOS headers.
            let art_cls = AnyClass::get(c"MPMediaItemArtwork")?;
            let image_cls = AnyClass::get(c"UIImage")?;
            let artwork = unsafe {
                let data = NSData::with_bytes(bytes);
                let image: Option<Retained<AnyObject>> =
                    msg_send![image_cls, imageWithData: Retained::as_ptr(&data).cast::<AnyObject>()];
                let image = image?;
                let size: CGSize = msg_send![&*image, size];
                let request = RcBlock::new(move |_size: CGSize| -> *mut AnyObject {
                    Retained::autorelease_return(Retained::clone(&image)).cast::<AnyObject>()
                });
                let alloc: *mut AnyObject = msg_send![art_cls, alloc];
                let raw: *mut AnyObject =
                    msg_send![alloc, initWithBoundsSize: size, requestHandler: &*request];
                Retained::from_raw(raw)?
            };
            let pointer = Retained::as_ptr(&artwork) as *const AnyObject;
            *cache = Some(ArtworkCache {
                hash,
                len: bytes.len(),
                artwork,
            });
            Some(pointer)
        })
    }

    pub(super) fn set_now_playing(info: Option<&NowPlayingInfo>) {
        ensure_commands();
        // SAFETY: `MPNowPlayingInfoCenter` and the property key constants are exported by the
        // linked MediaPlayer framework; the dictionary is built with Foundation objects.
        unsafe {
            let Some(center_cls) = AnyClass::get(c"MPNowPlayingInfoCenter") else {
                return;
            };
            let center: Retained<AnyObject> = msg_send![center_cls, defaultCenter];
            let Some(info) = info else {
                let _: () = msg_send![
                    &*center,
                    setNowPlayingInfo: ptr::null::<AnyObject>()
                ];
                let _: () = msg_send![&*center, setPlaybackState: 3isize];
                set_commands_enabled(false);
                ARTWORK.with(|cell| {
                    cell.borrow_mut().take();
                });
                return;
            };

            let dict: Retained<NSMutableDictionary<NSString, NSObject>> =
                NSMutableDictionary::new();
            let insert = |key: &NSString, value: *const AnyObject| {
                let key_ptr: *const AnyObject = std::ptr::from_ref(key).cast::<AnyObject>();
                let _: () = msg_send![
                    &*dict,
                    setObject: value,
                    forKey: key_ptr
                ];
            };

            let title = NSString::from_str(&info.title);
            insert(
                MPMediaItemPropertyTitle,
                Retained::as_ptr(&title).cast::<AnyObject>(),
            );
            if !info.artist.is_empty() {
                let artist = NSString::from_str(&info.artist);
                insert(
                    MPMediaItemPropertyArtist,
                    Retained::as_ptr(&artist).cast::<AnyObject>(),
                );
            }
            if !info.album.is_empty() {
                let album = NSString::from_str(&info.album);
                insert(
                    MPMediaItemPropertyAlbumTitle,
                    Retained::as_ptr(&album).cast::<AnyObject>(),
                );
            }
            let duration = NSNumber::new_f64(info.duration_ms as f64 / 1000.0);
            insert(
                MPMediaItemPropertyPlaybackDuration,
                Retained::as_ptr(&duration).cast::<AnyObject>(),
            );
            let elapsed = NSNumber::new_f64(info.elapsed_ms as f64 / 1000.0);
            insert(
                MPNowPlayingInfoPropertyElapsedPlaybackTime,
                Retained::as_ptr(&elapsed).cast::<AnyObject>(),
            );
            let rate = NSNumber::new_f64(if info.playing { 1.0 } else { 0.0 });
            insert(
                MPNowPlayingInfoPropertyPlaybackRate,
                Retained::as_ptr(&rate).cast::<AnyObject>(),
            );
            let default_rate = NSNumber::new_f64(1.0);
            insert(
                MPNowPlayingInfoPropertyDefaultPlaybackRate,
                Retained::as_ptr(&default_rate).cast::<AnyObject>(),
            );
            let media_type = NSNumber::new_usize(1); // MPNowPlayingInfoMediaTypeAudio
            insert(
                MPNowPlayingInfoPropertyMediaType,
                Retained::as_ptr(&media_type).cast::<AnyObject>(),
            );
            if let Some(index) = info.queue_index {
                let queue_index = NSNumber::new_usize(index as usize);
                insert(
                    MPNowPlayingInfoPropertyPlaybackQueueIndex,
                    Retained::as_ptr(&queue_index).cast::<AnyObject>(),
                );
                let track_number = NSNumber::new_usize(index as usize + 1);
                insert(
                    MPMediaItemPropertyAlbumTrackNumber,
                    Retained::as_ptr(&track_number).cast::<AnyObject>(),
                );
            }
            if let Some(count) = info.queue_count {
                let queue_count = NSNumber::new_usize(count as usize);
                insert(
                    MPNowPlayingInfoPropertyPlaybackQueueCount,
                    Retained::as_ptr(&queue_count).cast::<AnyObject>(),
                );
                let track_count = NSNumber::new_usize(count as usize);
                insert(
                    MPMediaItemPropertyAlbumTrackCount,
                    Retained::as_ptr(&track_count).cast::<AnyObject>(),
                );
            }
            let mut drew_artwork = false;
            if let Some(bytes) = info.artwork.as_deref() {
                if let Some(artwork) = artwork_pointer(bytes) {
                    insert(MPMediaItemPropertyArtwork, artwork);
                    drew_artwork = true;
                }
            }
            if !drew_artwork && info.artwork.is_none() {
                ARTWORK.with(|cell| {
                    cell.borrow_mut().take();
                });
            }

            let _: () = msg_send![
                &*center,
                setNowPlayingInfo: Retained::as_ptr(&dict).cast::<AnyObject>()
            ];
            let state: isize = if info.playing { 1 } else { 2 };
            let _: () = msg_send![&*center, setPlaybackState: state];
            set_commands_enabled(true);
        }
    }
}
