//! Pure application model: screens, library metadata, settings and playback state.

pub mod lyrics;
pub mod search;
pub mod settings;
pub mod song;
pub mod timer;

mod state;

pub use state::{
    ConnState, EditDraft, LoadedSong, LyricsDraft, Screen, SettingsForm, State, SyncReport,
    SyncState,
};

use std::time::{SystemTime, UNIX_EPOCH};

pub const PHONE_W: f32 = 390.0;
pub const PHONE_H: f32 = 844.0;
pub const TITLEBAR_H: f32 = 40.0;
/// The desktop window keeps the phone width but its height may be dragged down to fit a
/// small laptop screen. The content is a flexible column, so only the list gets shorter.
pub const WINDOW_H_MIN: f32 = 480.0;
pub const WINDOW_H_MAX: f32 = 10_000.0;
/// A mobile screen whose shorter side is at least this long is a tablet, not a phone: it
/// keeps the desktop-style zero top distance instead of the phone's default. Using the
/// shorter side keeps a landscape phone a phone.
pub const TABLET_MIN_W: f32 = 600.0;
/// How long the lyrics stop following playback after the user scrolls them.
pub const LYRIC_HOLD_SECS: f64 = 3.0;
/// How long the heard position may stay frozen while the player claims to be playing before
/// the app treats the audio as gone (iOS takes the session away without pausing the player).
pub const PLAYBACK_STALL_SECS: f64 = 2.0;
/// How long the music page keeps a failed round's banner. Long enough to read a wrapped URL,
/// short enough that the notice never owns the list; the settings card keeps the failure.
pub const NOTICE_SECS: f64 = 9.0;
/// The height a lyric row takes when its text fits one line; lines the view has not measured
/// yet are counted at this height.
pub const LYRIC_ROW_H: f32 = 36.0;
/// The gap between lyric rows the follower starts from. It stretches or tightens it a little
/// so a whole run of rows exactly fills the viewport: no row is ever cut in half at an edge.
pub const LYRIC_GAP: f32 = 2.0;
/// One full turn of the record. Slower than a real 33⅓ rpm platter so the label can be read,
/// but steady enough to read as a spinning record rather than an animation.
pub const RECORD_TURN_SECS: f64 = 24.0;
/// The tonearm's rest pose, in radians: turned this far from the pose that sets the stylus on
/// the groove. A cue lever moves the arm a few degrees, never half a right angle.
pub const CUE_REST: f32 = -0.325;
/// How long one cue swing takes. A lever is carried by a damper: the arm eases off its rest,
/// travels at nearly one pace and settles onto the groove, over most of a second and a half.
pub const CUE_SECS: f64 = 1.5;

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// "3:42" from milliseconds.
pub fn time_text(ms: u64) -> String {
    let total = ms / 1000;
    let minutes = total / 60;
    let seconds = total % 60;
    format!("{minutes}:{seconds:02}")
}

/// A short, stable colour seed for a song (used by the generated cover tile).
pub fn hue_of(id: &str) -> f32 {
    let mut hash: u32 = 2_166_136_261;
    for b in id.as_bytes() {
        hash ^= u32::from(*b);
        hash = hash.wrapping_mul(16_777_619);
    }
    (hash % 360) as f32
}
