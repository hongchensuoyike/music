# Music — agent rules

A phone-shaped Rune app (Rust + sibling `../rune` checkout) for a personal music library on
Cloudflare R2. Read `README.md` first for the user-facing story; this file is the working contract.

## Rune framework is read-only

`../rune` belongs to upstream (someone else's framework, updated continuously) and this app
must stay in sync with it. Never modify it for app work: no local commits, branches, patches,
forks, vendored copies or app code in the checkout, and never leave it dirty — the refresh job
only fast-forwards and skips a dirty tree. Never edit `~/.cargo/git/checkouts/` (a Cargo cache;
a rev bump deletes it).

When the framework looks wrong — a bug, a missing API, or a documented behaviour the code does
not have — first bring `../rune` to current upstream head (`git -C ../rune pull --ff-only`)
and rerun the failing case; the refresh may already carry the fix, so check
`git -C ../rune log --oneline -5` before digging in.

If the current upstream still reproduces it, solve it in this app's own code first: a workaround,
feature gate or app-side implementation beats a framework edit, because any edit drifts from
upstream and blocks the sync. Report the evidence (file, test, failing case) and the workaround
to the user, and discuss whether to give feedback upstream. Rune does not take pull requests:
at most, with the user's agreement, open an issue with the reproduction, the proposed API and
the trade-offs, and give the user the link.

## Commands

```sh
cargo run
cargo test
cargo fmt -p music
cargo run -- --snap snapshots/music.png --scene music --settle --scale 2
cargo run -- --snap snapshots/detail.png --scene detail --settle --scale 2 --theme light
```

**A running window never blocks a build, a test or a snapshot.** While the app is open,
Windows locks `target\\debug\\music.exe`, so `cargo run`, `cargo test` and `--snap` fail to
replace it. Close it first — `Stop-Process -Name music -Force` — without asking, then rebuild;
never rename the exe or reach for a second `CARGO_TARGET_DIR` to work around the lock.

`--scene` names live in `src/scenes.rs`. `scripts\run.cmd` (double-click) and `scripts\run.ps1`
are the Windows launcher: incremental `cargo run`, `-Release` for a release build, and every other
argument is forwarded to the binary, so the cargo commands above remain the source of truth.
`scripts\install.cmd` builds the release binary and writes Desktop + Start-menu shortcuts whose
icon comes from `assets\app-icon.ico`; the window/taskbar icon is `assets\app-icon-512.png` via
`rune::set_app_icon`. Both are rendered from `assets\app-icon.svg` — edit the SVG, re-render, and
keep the three in step.
`scripts\build-windows.cmd` (and `.ps1`) compiles the release app and stages a copy in
`dist\Music\music.exe`; `-Zip` adds `dist\Music-<version>-win-x64.zip`, `-Debug`,
`-Quick` (no build) and `-Help` mirror the other launchers. The exe is one self-contained
file — every font and the window icon go in with `include_bytes!`, and `build.rs` compiles
`assets\app-icon.ico` into its resource table so Explorer shows the app's mark — so the staged
file can be moved anywhere.
`scripts\android-emulator.cmd` (and `.ps1`) starts or reuses an emulator, builds the APK without
Gradle and installs it; `-NoBuild`, `-NoStart`, `-Release`, `--abi arm64-v8a` and `--build-only`
mirror the wallet/market launchers. `MUSIC_ANDROID_DRY_RUN=1` prints the resolved plan only.
`scripts/install-ios.command` builds `aarch64-apple-ios`, assembles `dist/ios/Music.app`, signs
it and installs + launches it on the paired iPhone (iOS bundle `com.xduncle.music`; Android
keeps `dev.music.app`; Team `359Z5X8WKY`); `--debug`, `--simulator`, `--build-only`,
`--no-launch` and `--device <UDID>` mirror the diary script. The free personal-team profile lasts 7 days: when `target/ios-sign/profile.mobileprovision`
is missing, expired or for another bundle id, the script asks Xcode (`ios/Provision.xcodeproj`,
`-allowProvisioningUpdates`) to mint a fresh one before signing. Running it weekly renews and
reinstalls in one step.

## Shape

```
build.rs          embeds assets\app-icon.ico as the exe's own icon resource (Windows only)
src/lib.rs        AppSpec, poll, keyboard, startup sync
src/view.rs       root phone column, titlebar, page switch, sheets, toast
src/model/        Screen/State, songs + Library, LRC parser, Settings
src/cloud/        R2 SigV4 client; upload/sync/delete/load jobs
src/vault/        the R2 credential in the platform store (Credential Manager / Keychain /
                  Keystore), one file per target plus an in-process store for tests
src/cache.rs      app dirs, atomic writes, cache scan/stats
src/theme.rs      dark/light palette + metrics
src/i18n.rs       every UI string: one key, two columns (en source + zh-CN)
src/ui/           music list, detail/player, add, settings, shared widgets
src/scenes.rs     headless fixtures
src/tests/        Runtime interaction tests
android/          AndroidManifest.xml, res/ (adaptive launcher icon) and MusicActivity.kt
ios/              Info.plist (scene lifecycle, portrait, ProMotion), AppIcon.appiconset, privacy
                  manifest, and the Provision.xcodeproj stub for automatic profile renewal
scripts/install-ios.command  build + sign + install on the iPhone (standalone Rune iOS host)
src/android_jni.rs  the one `unsafe` island on Android: `JNI_OnLoad` keeps the JavaVM and the
                  Application the Keystore needs, then hands both to Rune's host
```

## Hard rules

- **Phone first.** The desktop window is 390 pt wide; the content column is identical on a phone.
  Height is resizable (min 480 pt) so small laptops fit, but width is pinned in `WindowOptions`
  and re-asserted from the root's `on_layout_tx`.
- **The song page has one vertical rhythm.** `detail::page_plan` solves it from the height the
  root reports: the window minus the platform chrome, the user's top distance, the top bar and the
  transport is three equal gaps (`PAGE_GAP_MIN` at the least), the disc (up to `RECORD_MAX`) and
  the lyric run. The run is read off the height, never capped: as long as still fits with the disc
  at `RECORD_MAX` and the gaps at `PAGE_GAP_MIN` (at least `PREVIEW_MIN_ROWS`, and never more than
  the disc giving way to `RECORD_MIN_H` allows), so a tall desktop window shows more of the song
  and a short one gives rows back instead of squeezing the disc away. The status line sits inside
  the middle gap, so it never shifts the rhythm.
- **Pinned footers leave room for the bottom safe area.** The song page's transport (shared with
  the full lyrics page), the add-music footer, the edit-song footer and the edit-lyrics footer pad
  their content by `metrics::GAP + cx.safe_area()[2]` while their surfaces still reach the window's
  bottom edge.
  `detail::controls_h` includes the inset so the song page's rhythm plan and the level card use
  the taller bar; the bottom navigation and the other pages are unchanged.
- **Two tabs only.** Bottom navigation has exactly `音乐` and `设置`. Add/search live in the music
  header; the detail page owns its playback bar and has no bottom nav.
- **Coming back to the list lands on the song playing now.** Every page switch goes through
  `State::enter`, which marks the list when another page hands the view back; the list consumes
  the mark as it mounts and centres the row of `playing_id` with `tx.scroll_center_in_instant`
  (clamped by the list's own ends), so the reader arrives where the music is instead of wherever
  the viewport was left. Only a page switch marks it: ending reorder mode, filtering the list or a
  refresh arriving leaves the viewport where it was, and a list with nothing playing — or a filter
  that hides the playing song — stays put.
- **A sideways pull across the list opens the song in hand.** With a song loaded
  (`player.is_some()`), a left-to-right or right-to-left pull across the music page opens that
  song's playback page — the same trip as the mini player's tap — through `open_song`, and a
  swipe that starts on a row suppresses the row's own tap. With nothing playing, or in reorder
  mode, the pull does nothing. The bar keeps its own right-to-left search pull (it claims the
  axis inside the page layer). The same page pulls ride trackpad two-finger swipes through
  `on_wheel`: `wheel_page_swipe` keeps its travel in `State::trackpad`, latches one axis per
  phased gesture, fires once, ignores momentum and touch pans, and returns `false` for vertical
  scrolling (or a downward pull the page does not own) so the viewport keeps it.
- **Search takes the bar over.** Tapping the search button, or pulling right to left anywhere on
  the bar (`SWIPE_LEFT_PT`), mounts a `music/search-box` that travels in from the button
  (`Transition::offset` on X, right to left) while the add button leaves the row: while searching
  the bar holds only the box and its button, and everything the box needs goes in the box. It is
  the bar's own row at `BAR_BTN` height, never a block below it, and `clip_x` keeps the travelling
  box inside the bar. Closing it (the button, Escape on an empty box) brings the add button back.
- **The R2 credential lives in the system vault, never in a file.** `settings.json` keeps the
  account and the UI settings; the access key and the secret go to the platform store
  through `src/vault/` — Credential Manager on Windows (a DPAPI-protected credential), Keychain on
  macOS/iOS, Secret Service on Linux, Android Keystore on Android (the AES key is the Keystore's
  and only the sealed record reaches shared preferences). `Settings::access_key`/`secret_key` are
  `skip_serializing` fields: they carry the pair to a job's worker and read a file an older build
  wrote, which the first launch moves into the vault and rewrites without it (a move that fails
  leaves the plaintext pair in the file, so the next launch retries and no device loses its
  connection). The read blocks, so it runs on a `Latest` worker: while `credential_pending` is set
  the settings page shows the state (`settings.vault_loading`) and no form, and the launch's first
  round starts when the answer lands. `save_and_connect` writes the vault before the file,
  `clear_credentials` removes the record before it clears anything (a record the store still holds
  would come back on the next launch), and a failed store call leaves the page exactly as typed. A
  test build swaps the store for an in-process one (`vault::lock()` serialises the tests that hold
  a record). Never add a filesystem fallback: a target without a store reports the error instead.
- **One cloud task at a time.** With a saved credential the R2 form is not drawn: the status
  card owns the state and its trash button (confirm sheet, then `clear_credentials`) is the only
  way back to the form. A failed round reopens the form so a wrong key is fixed in place, and
  announces itself in a banner over the song list. That banner is a notice, not a state: it
  clears itself after `NOTICE_SECS` and leaves on `Transition::opacity().hold_layout()`, so it
  fades while its slot closes and the rows travel up instead of jumping; a tap (or Space/Enter,
  it is a button) closes it at once with `dismiss_notice`. `conn` keeps the failure for the
  settings card either way.
- **The list owns the page while it scrolls.** The music bar is one block: the page's 12 pt
  rhythm, the 34 pt control row, and another 12 pt below it (`music::BAR_H`). The bar and the
  mini player are the list's collapsible chrome, driven from the body's `on_scroll_offset`
  through two `Live` heights and a shared opacity (springs, no view run): moving on down the
  list tucks both away, and pulling back up, or reaching the top, brings them home. The
  observer accumulates travel across frames before turning, so a trackpad streaming sub-point
  deltas (iPhone Mirroring) still crosses the two-point hysteresis. Search and reorder modes
  keep the bar, a programmatic landing (the playing row centred on arrival) never moves them,
  and every page switch arrives with them out. The mini player floats above the list
  (`.absolute(0, -MINI_H)` in the footer) and the body carries its height as bottom padding,
  so tucking it away reveals rows instead of resizing the viewport; a bar collapsing at the
  end of the list clamps the offset backwards under the reader's finger, and
  `MusicChrome::follow` ignores that clamp instead of flicking the bars back in. Settings has
  no fixed bar and scrolls through the phone's top band under a transparent fade
  (`screen_under_status` + `status_body`). Tapping the music tab with the list already up
  glides the list back to its first row (`State::go_music`).
- **Playback pages leave by a back arrow.** The song page's top-left control is a back arrow
  that returns to the list (a downward swipe or a rightward swipe anywhere on the page does the
  same, while a right-to-left swipe opens the full lyrics page and the progress bar keeps its
  own drag). The record player shows the cover inside a drawn vinyl
  disc — the label is the disc's innermost circle, the cover clipped round at that groove's
  diameter (a square's short side spans the circle; never a stamp floating in the middle), and
  the drawn cassette label takes the same circle. The tonearm is a cue arm: a chrome bearing
  with its counterweight, a slim tube and an offset head shell whose stylus lands just inside
  the cover's edge, never in the middle of it. Its travel is a lever's few degrees (`CUE_REST`),
  and it is carried between the rest pose and the groove on the app clock (`CUE_SECS`, smoothstep
  in `poll`, the same display-rate frames as the disc), so play and pause move the arm slowly
  instead of snapping it.
  The top bar carries the song's own title in place of a page name, cut with an ellipsis in the
  room the trailing controls leave it, so a long title never squeezes them. The title, artist and
  the LRC/duration/cached line are not drawn on the page; under the disc there is only the
  lyric preview (a run as long as the window holds), with one status line in the gap under it
  while the audio downloads or fails. The preview opens the full lyrics page, and the
  list's mini player word `词` opens it too. The lyrics page's back arrow returns to the page that opened
  it (`lyrics_back`: the song page from the preview, the list from the mini player), so leaving
  the lyrics never detours through a page the reader never stood on, and both playback pages
  carry the same bottom transport. The disc turns 24 s/rev while playing and holds its angle
  when paused; the model integrates the app clock in `poll` and asks for the display's next
  frame with `wake_after(Duration::ZERO)`. Never pace it with a 60 Hz timer wake: that lands
  beside the display link's own frame, draws the disc twice per frame (17 ms of turn, then 2 ms)
  and makes the label shake.
- **The lyrics page shows whole rows.** The follower solves the gap between rows from their
  measured heights (a wrapped line is two lines tall) so an exact run of rows fills the
  viewport: the first row starts at its top edge and the row after the run starts at its end,
  so no line is ever cut in half. A sheet too short for the page keeps the designed gap and is
  padded to sit in the middle. `LYRIC_GAP`/`LYRIC_ROW_H` are the only spacing constants.
- **Playback extras live on the playback bars.** The repeat mode (list / one / off, saved in
  `settings.json`) cycles from the transport; the moon pill in the header shows the sleep
  timer's remaining time and opens a 15–90 minute sheet. The timer runs on the app clock, only
  wakes at 1 Hz while armed, and pauses playback when it fires. It is not persisted. The
  speaker beside the transport opens a level card that floats over the page (never in the
  transport, so the lyrics keep their rows): a mute toggle, a level bar and its percentage. The
  level is `settings.volume`, applied to the player frame by frame and written to
  `settings.json` once when the finger lifts; raising it also lifts a mute. A press outside the
  card or Escape closes it. The list's mini player wears the same speaker in its trailing
  group (speaker, `词`, then the filled play button), and its card floats above the mini
  bar and the bottom navigation instead of over them: `music::MINI_H` is the bar height that
  places it.
- **Icons are authored here.** Every control glyph lives in `src/ui/icons.rs` as an SVG body
  on a 24 pt grid (`rune::Icon`) or, where a shape needs more freedom, a canvas; controls never
  use a raw Unicode symbol in place of one. Add a new icon by drawing it there and giving it an
  accessible label at the call site.
- **No SQL database.** `settings.json` + `library.json` + files under `cache/<id>/` are the store.
  Media never goes in JSON. If scale ever demands it, add SQLite with a migration plan first.
- **Download on play, cache forever.** Audio, cover and lyrics must exist locally before
  playback; upload writes the cache after the remote manifest succeeds. A manifest refresh reads
  only `library.json` — never bulk-download assets inside the refresh itself. A song's audio is
  what downloads when it is opened for playback (`load_song`) and stays cached afterwards;
  missing covers and lyrics ride the prefetch round beside it, never the audio.
- **The list draws the song's own cover once this device has it.** The prefetch round pulls
  missing covers from R2 so a synced list fills with real artwork without anyone playing each
  song first. `poll` decodes the cached covers in small batches into `cover_thumbs` (a few a
  frame, content-addressed), so `view` never reads or decodes a file; until a thumbnail lands,
  and for a song whose cover is not in the bucket, the row keeps the generated tile. The
  thumbnail is keyed by `assets_rev`, so a new cover with the same file name is decoded from its
  new bytes; a finished edit or a prefetch round that brings the current song's cover home
  adopts it into the song page at once instead of showing the old label until a relaunch.
- **R2 is remote truth, and the bucket is the app's, not a setting.** `settings::BUCKET` is
  `music` — a constant, never a field on the page: the settings form asks for the account and its
  API token only. `library.json` carries `"app": "rune-music"`, and that marker stays
  `rune-music` across the rename to Music: every existing library carries it, so a new tag would
  refuse to open one. Missing bucket → create (a token without Admin read & write reports
  `r2.create_denied`); missing marker → the caller writes it (so a failed first adoption is
  retried, not silently accepted as an empty library). Do not write a manifest entry before its
  objects exist.
- **The manifest's ETag is its version.** A refresh is one `HEAD library.json`: if the token matches
  the one in `library.etag`, nothing is downloaded. Every write (upload, edit, delete)
  records the ETag the PUT returned, so the document and its token are never written apart. No
  timestamps, no clock comparison, no merge — an unmatched token means the local copy is stale and
  the download replaces it wholesale.
- **Writes go to R2 first, then the cache.** Editing a song, editing lyrics and deleting all follow
  the upload order (objects first, manifest last, cache after the manifest succeeds). A failed write
  leaves the local copy exactly as it was and says why on the page it came from.
- **Edits read the manifest immediately before writing it.** `edit_song`/`edit_lyrics` apply to one
  entry of a freshly read `library.json`, so an edit never writes back a snapshot that is missing
  another device's songs. The audio object is immutable — `id` is the audio's SHA-256 — so a
  different recording is a new song, and the edit page only changes title, artist, cover and lyrics.
- **All network and decode work is off the UI thread** (`Latest` + `poll`). `view` is pure: no I/O,
  no locks, no sleeps.
- **Search is a memory index, never a store.** `model::search` folds the cached `.lrc` files into a
  `SearchIndex` that `poll` rebuilds whenever the cache changes (`refresh_cache_stats` marks it
  dirty); it is never persisted, so losing it costs one rebuild. Title/artist/album match straight
  off the song; only lyrics are indexed. A lyric hit shows that line in the list row
  (`music.row_label_lyric`), so the reason for the match is visible. Chinese has no spaces, so the
  match is a folded substring test — the same answer a trigram FTS would give.
- **A filtered row paints the words it matched.** `search::marks` returns the byte ranges of the
  folded query inside the title, the subtitle (artist · album) and the lyric line, and the row
  paints them in the theme's `mark` orange — ink only, no fill — so a filtered row reads as one
  line of text with the matched words lit. Folding is per character so a
  hit always lands on the text's own bytes (a capital `İ` folds to two code points). Highlights
  only paint: they never reshape the text, so a title still truncates where it did, and every mark
  is keyed `song/<id>/hit/<field>/<n>` for tests to read its geometry.
- **Cover and lyrics prefetch cover the library, not the played songs.** After a successful
  refresh, a `prefetch_assets` round pulls up to 64 missing cover images and `.lrc` objects (never
  audio) so the list shows each song's artwork without playing it, and reports missing covers and
  lyrics separately so an entry whose object is gone from R2 is not asked for again. Other rounds
  only follow a round that brought something home: a library whose objects are really missing
  must not spin. A finished round rescans the cache so the list's thumbnails and an open song
  page's label refresh at once.
- **Reorder mode leaves the bar alone, through the kit's sortable list.** The header's sort
  button (`music/reorder`) turns the music list into a `rune_kit::SortableList`; the bar keeps
  its add and search buttons exactly where they were and only the sort button lights up as
  pressed. Tapping the lit button again ends the mode and keeps the order (each move already
  wrote it); Escape and leaving the page end it too, and search closes the mode before it opens
  the box. The button needs two songs: a one-song list has no order to change. Do not hand-roll
  drag payloads for the rows: the kit already owns pointer drag (lift presentation with edge
  auto-scroll), keyboard lift (`Space`/`Enter`, arrows, `Alt+Arrow`), and the screen-reader
  announcements, which go through `sort_labels`. The list binds `State::sortable` to the page
  body as its external scroll viewport (`scroll_viewport_key("body") +
  watch_scroll_viewport`), and a committed `SortableMove` calls `State::move_song` with its
  post-removal `to_index`. In the mode a row tap never opens a song and the trailing end shows
  the grip and the pin (`song/<id>/pin`) instead of the duration; a pin lifts that song to the
  top through `pin_song`, the same whole-list renumber and manifest write a drag makes, and the
  toast names what moved. The pin keeps its own label in the accessibility tree while the painted
  row leaves it, so the slot still reads as one list item with one control. The connect and sync
  banners stay out of the way.
- **The list order is a number, not an index.** `Song.position` decides the order; a list where
  no song has one stays newest-first, and a half-numbered list is numbered once on sort. A move
  removes and re-inserts the row, renumbers the whole list by `POSITION_STEP`, and writes the
  manifest once (`move_songs` touches only the ids it was given, so a song another device added
  meanwhile keeps its place). A filtered list never reorders: its hits are not the list. A new
  upload takes `lowest - POSITION_STEP`, so it lands on top of a numbered list.
- **Fail safe on cache.** Never delete cache directories because a remote manifest is empty; an
  offline user's library must survive a bad round. Clear-cache and delete-song are explicit. The app
  folder is `Music` (it was `Rune Music`); `cache::adopt_previous_dir` moves the old one once,
  before anything creates the new one, so the rename never costs a device its settings, library or
  cache — and a move that fails is retried, never forced.
- **Theme tokens only.** No raw colours/durations in views; use `theme::theme`, `theme::kit`,
  `metrics::n`. Structural spacing is one 12 pt rhythm — `metrics::GAP` (also `PAD` and
  `CARD_PAD`) for page insets, block gaps, card padding and the rows inside a card. `metrics::n`
  is only for tight component-internal spacing that would break the control if it grew (song
  rows, title/subtitle pairs, lyric lines).
- **Strings are translation keys.** Every user-visible string is `crate::t!("area.key")` or
  `crate::tf!("area.key", &[("name", &value)])`; the key is English, the catalogue row carries both
  languages, so a typo fails the build. Chinese follows the Cloudflare dashboard's Simplified
  Chinese wording (`访问密钥 ID`, `秘密访问密钥`, `存储桶`) instead of inventing new terms; only
  names stay English (`Cloudflare R2`, `English`). The language is a setting
  (follow system / English / 简体中文) and tests pin it before rendering.
- **Test every interaction by state → presented geometry**, not by pixel colour. Use
  `Runtime::new(...)`, `rt.poll = Some(poll)`, `rt.on_key = Some(on_key)`; `tap` helper in
  `src/tests/mod.rs`.
- **Android packaging lives in `android/`.** `src/lib.rs` exports `rune::android_main!(start)`;
  `android/AndroidManifest.xml` declares `dev.music.app` with `lib_name = music`, and
  `android/src/.../MusicActivity.kt` only recolours the system bars from `settings.json`. A new
  permission, resource or activity goes there, not in a Gradle project, and the APK is rebuilt
  only through `scripts\android-emulator.cmd`.
- **Editing lives behind the song page's pencil.** `Screen::Edit` owns title/artist/cover and links to
  `Screen::EditLyrics`; the lyrics page carries the same pencil. The editor remembers which page
  opened it (`lyrics_edit_back`): back returns to the lyrics page when the lyrics-page pencil
  opened it, and to the song's fields when the edit page's row did. A finished song edit lands on
  the song page; a finished lyrics edit lands on whichever page opened the editor. Lyrics are
  edited in a `rune_kit::TextArea`, and clearing them goes through a confirmation sheet. The add,
  edit and edit-lyrics pages also leave on a rightward pull or trackpad two-finger right swipe
  (`back_swipes`), the same trip as their back arrow. The pages are part of the two-tab model:
  add/search stay in the music header, nothing new goes in the bottom bar.
- **The library stays private, forever.** Songs, covers and lyrics live only in the user's own
  R2 bucket behind signed requests; the app never grows a public bucket, a share link, a public
  catalogue or a shared listen, and it hosts no content of its own. Copyright law is the reason:
  this is a personal player, not a distribution service, and no feature may turn it into one.
- **Commit every finished change** with `git add -A && git commit`.

## R2 client

- SigV4 with region `auto`, service `s3`, path-style URLs on
  `https://<account>.r2.cloudflarestorage.com/<bucket>/<key>`.
- `x-amz-content-sha256` is the SHA-256 of the body; `content-type` is signed when present.
- `src/cloud/r2.rs` has the AWS worked-example test (`f0e8bdb…`) and a local S3 shim test. Keep both
  green when touching signing or request flow.
- **A long upload survives a reset.** Every request is idempotent, so `r2::send` retries a dropped
  connection or a 5xx (3 attempts, re-signed each time), and a body past 16 MiB goes up as an S3
  multipart upload in 8 MiB parts: a route that resets mid-body costs one part, not the whole
  recording. A failed part aborts the session, so a half-written object never appears in the bucket,
  and each part reports the bytes home (`UploadJob::progress`) so the add page counts up.
- Optional HTTP proxy: reads `HTTPS_PROXY` / `HTTP_PROXY` / `ALL_PROXY` at agent creation.

## Media

- Playback is `rune::AudioClipPlayer` (decoded PCM) with `AudioTrim::Auto`; supported containers
  come from `rune/audio-decode`. Rune's 64M-sample cap is about 11 minutes per track.
- Progress and lyric highlighting poll at 10 Hz only while playing; idle is zero work.
- Lyrics are LRC: multiple `[mm:ss.xx]` stamps per line, `[offset:]` honoured; plain text remains
  untimed and is shown without a highlight.

## Framework notes

- **`rune-kit` gates sortable behind a feature now.** `SortableState` and the
  `Sortable*` list types are `rune_kit_core::sortable` re-exports behind `sortable`, and
  `rune-kit`'s default features are only `syntax`/`studio` — the dependency carries
  `features = ["sortable"]`.
- **`El::key` takes `IntoMemoKey`, not `Into<String>`.** A helper with an
  `impl Into<String>` key parameter must bind `let key: String = key.into();` before
  `.key(key)`. Verified at upstream `65c9bae`.
