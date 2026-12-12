# Rune Music — agent rules

A phone-shaped Rune app (Rust + sibling `../rune` checkout) for a personal music library on
Cloudflare R2. Read `README.md` first for the user-facing story; this file is the working contract.

## Commands

```sh
cargo run
cargo test
cargo fmt -p rune-music
cargo run -- --snap snapshots/music.png --scene music --settle --scale 2
cargo run -- --snap snapshots/detail.png --scene detail --settle --scale 2 --theme light
```

**A running window never blocks a build, a test or a snapshot.** While the app is open,
Windows locks `target\\debug\\rune-music.exe`, so `cargo run`, `cargo test` and `--snap` fail to
replace it. Close it first — `Stop-Process -Name rune-music -Force` — without asking, then rebuild;
never rename the exe or reach for a second `CARGO_TARGET_DIR` to work around the lock.

`--scene` names live in `src/scenes.rs`. `scripts\run.cmd` (double-click) and `scripts\run.ps1`
are the Windows launcher: incremental `cargo run`, `-Release` for a release build, and every other
argument is forwarded to the binary, so the cargo commands above remain the source of truth.
`scripts\install.cmd` builds the release binary and writes Desktop + Start-menu shortcuts whose
icon comes from `assets\app-icon.ico`; the window/taskbar icon is `assets\app-icon-512.png` via
`rune::set_app_icon`. Both are rendered from `assets\app-icon.svg` — edit the SVG, re-render, and
keep the three in step.
`scripts\android-emulator.cmd` (and `.ps1`) starts or reuses an emulator, builds the APK without
Gradle and installs it; `-NoBuild`, `-NoStart`, `-Release`, `--abi arm64-v8a` and `--build-only`
mirror the wallet/market launchers. `MUSIC_ANDROID_DRY_RUN=1` prints the resolved plan only.

## Shape

```
src/lib.rs        AppSpec, poll, keyboard, startup sync
src/view.rs       root phone column, titlebar, page switch, sheets, toast
src/model/        Screen/State, songs + Library, LRC parser, Settings
src/cloud/        R2 SigV4 client; upload/sync/delete/load jobs
src/cache.rs      app dirs, atomic writes, cache scan/stats
src/theme.rs      dark/light palette + metrics
src/i18n.rs       every UI string: one key, two columns (en source + zh-CN)
src/ui/           music list, detail/player, add, settings, shared widgets
src/scenes.rs     headless fixtures
src/tests/        Runtime interaction tests
android/          AndroidManifest.xml, res/ (adaptive launcher icon) and MusicActivity.kt
```

## Hard rules

- **Phone first.** The desktop window is 390 pt wide; the content column is identical on a phone.
  Height is resizable (min 480 pt) so small laptops fit, but width is pinned in `WindowOptions`
  and re-asserted from the root's `on_layout_tx`.
- **Two tabs only.** Bottom navigation has exactly `音乐` and `设置`. Add/search live in the music
  header; the detail page owns its playback bar and has no bottom nav.
- **Search takes the bar over.** Tapping the search button, or pulling right to left anywhere on
  the bar (`SWIPE_LEFT_PT`), mounts a `music/search-box` that travels in from the button
  (`Transition::offset` on X, right to left) while the add button leaves the row: while searching
  the bar holds only the box and its button, and everything the box needs goes in the box. It is
  the bar's own row at `BAR_BTN` height, never a block below it, and `clip_x` keeps the travelling
  box inside the bar. Closing it (the button, Escape on an empty box) brings the add button back.
- **One cloud task at a time.** With a saved credential the R2 form is not drawn: the status
  card owns the state and its trash button (confirm sheet, then `clear_credentials`) is the only
  way back to the form. A failed round reopens the form so a wrong key is fixed in place.
- **Playback pages collapse downwards and leave rightwards.** The song page's top-left control
  is a down chevron that returns to the list (a downward swipe anywhere on the page does the
  same, while the progress bar keeps its own drag). Either playback page also answers a
  left-to-right pull (`ui::swipe_back`, `SWIPE_RIGHT_PT` on the horizontal claim, `swiped_back`
  on the finished drag) exactly as its chevron does: back to the page it was opened from. The
  vertical claim and gestures stay with the page, so the downward collapse and the lyrics' pan
  still work, and a control that drags for itself keeps its press. The record player shows the
  cover inside a drawn vinyl
  disc — the label is the disc's innermost circle, the cover clipped round at that groove's
  diameter (a square's short side spans the circle; never a stamp floating in the middle), and
  the drawn cassette label takes the same circle. The tonearm is a cue arm: a chrome bearing
  with its counterweight, a slim tube and an offset head shell whose stylus lands just inside
  the cover's edge, never in the middle of it. Its travel is a lever's few degrees (`CUE_REST`),
  and it is carried between the rest pose and the groove on the app clock (`CUE_SECS`, smoothstep
  in `poll`, the same display-rate frames as the disc), so play and pause move the arm slowly
  instead of snapping it.
  The three-line lyric preview under the title opens the full lyrics page. The lyrics
  page's down chevron returns to the song page, and both pages carry the same bottom
  transport. The disc turns 24 s/rev while playing and holds its angle when paused; the model
  integrates the app clock in `poll` and asks for the display's next frame with
  `wake_after(Duration::ZERO)`. Never pace it with a 60 Hz timer wake: that lands beside the
  display link's own frame, draws the disc twice per frame (17 ms of turn, then 2 ms) and makes
  the label shake.
- **The lyrics page shows whole rows.** The follower solves the gap between rows from their
  measured heights (a wrapped line is two lines tall) so an exact run of rows fills the
  viewport: the first row starts at its top edge and the row after the run starts at its end,
  so no line is ever cut in half. A sheet too short for the page keeps the designed gap and is
  padded to sit in the middle. `LYRIC_GAP`/`LYRIC_ROW_H` are the only spacing constants.
- **Playback extras live on the detail page.** The repeat mode (list / one / off, saved in
  `settings.json`) cycles from the transport; the moon pill in the header shows the sleep
  timer's remaining time and opens a 15–90 minute sheet. The timer runs on the app clock, only
  wakes at 1 Hz while armed, and pauses playback when it fires. It is not persisted.
- **Icons are authored here.** Every control glyph lives in `src/ui/icons.rs` as an SVG body
  on a 24 pt grid (`rune::Icon`) or, where a shape needs more freedom, a canvas; controls never
  use a raw Unicode symbol in place of one. Add a new icon by drawing it there and giving it an
  accessible label at the call site.
- **No SQL database.** `settings.json` + `library.json` + files under `cache/<id>/` are the store.
  Media never goes in JSON. If scale ever demands it, add SQLite with a migration plan first.
- **Download on play, cache forever.** Audio, cover and lyrics must exist locally before
  playback; upload writes the cache after the remote manifest succeeds. A manifest refresh reads
  only `library.json` — never bulk-download assets. A song that is not cached downloads when it is
  opened for playback (`load_song`) and stays cached afterwards.
- **The list draws the song's own cover once this device has it.** `poll` decodes the cached
  covers in small batches into `cover_thumbs` (a few a frame, content-addressed), so `view` never
  reads or decodes a file; until a thumbnail lands, and for a song whose cover was never
  downloaded, the row keeps the generated tile. The thumbnail is keyed by `assets_rev`, so a new
  cover with the same file name is decoded from its new bytes, and a finished edit adopts the
  cover into the song page at once instead of showing the old label until a relaunch.
- **R2 is remote truth.** Bucket default `rune-music`; `library.json` carries `"app": "rune-music"`.
  Missing bucket → create; missing marker → the caller writes it (so a failed first adoption is
  retried, not silently accepted as an empty library). Do not write a manifest entry before its
  objects exist.
- **The manifest's ETag is its version.** A refresh is one `HEAD library.json`: if the token matches
  the one in `library.etag`, nothing is downloaded. Every write (upload, edit, delete, recover)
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
- **Recovery is a bucket listing.** `recover_library` lists `songs/` and re-adds entries the manifest
  lost (title falls back to the id, then the user renames it on the edit page). It is the answer to
  a lost update; never rebuild the library by deleting entries the manifest still has.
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
- **Lyrics prefetch covers the library, not the played songs.** After a successful refresh, a
  `prefetch_lyrics` round pulls up to 64 missing `.lrc` objects (text only, never audio or cover) and
  reports the ids whose object is gone from R2 so they are not asked for again. Other rounds only
  follow a round that brought something home: a library whose lyrics are really missing must not
  spin.
- **The list order is a number, not an index.** `Song.position` decides the order; a list where
  no song has one stays newest-first, and a half-numbered list is numbered once on sort. A drag
  removes and re-inserts the row, renumbers the whole list by `POSITION_STEP`, and writes the
  manifest once (`move_songs` touches only the ids it was given, so a song another device added
  meanwhile keeps its place). A filtered list never reorders: its hits are not the list. A new
  upload takes `lowest - POSITION_STEP`, so it lands on top of a numbered list.
- **Fail safe on cache.** Never delete cache directories because a remote manifest is empty; an
  offline user's library must survive a bad round. Clear-cache and delete-song are explicit.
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
  `android/AndroidManifest.xml` declares `dev.runemusic.app` with `lib_name = rune_music`, and
  `android/src/.../MusicActivity.kt` only recolours the system bars from `settings.json`. A new
  permission, resource or activity goes there, not in a Gradle project, and the APK is rebuilt
  only through `scripts\android-emulator.cmd`.
- **Editing lives behind the song page's pencil.** `Screen::Edit` owns title/artist/cover and links to
  `Screen::EditLyrics`; the lyrics page carries the same pencil. The editor remembers which page
  opened it (`lyrics_edit_back`): back returns to the lyrics page when the lyrics-page pencil
  opened it, and to the song's fields when the edit page's row did. A finished song edit lands on
  the song page; a finished lyrics edit lands on whichever page opened the editor. Lyrics are
  edited in a `rune_kit::TextArea`, and clearing them goes through a confirmation sheet. The pages
  are part of the two-tab model: add/search stay in the music header, nothing new goes in the
  bottom bar.
- **Commit every finished change** with `git add -A && git commit`.

## R2 client

- SigV4 with region `auto`, service `s3`, path-style URLs on
  `https://<account>.r2.cloudflarestorage.com/<bucket>/<key>`.
- `x-amz-content-sha256` is the SHA-256 of the body; `content-type` is signed when present.
- `src/cloud/r2.rs` has the AWS worked-example test (`f0e8bdb…`) and a local S3 shim test. Keep both
  green when touching signing or request flow.
- Optional HTTP proxy: reads `HTTPS_PROXY` / `HTTP_PROXY` / `ALL_PROXY` at agent creation.

## Media

- Playback is `rune::AudioClipPlayer` (decoded PCM) with `AudioTrim::Auto`; supported containers
  come from `rune/audio-decode`. Rune's 64M-sample cap is about 11 minutes per track.
- Progress and lyric highlighting poll at 10 Hz only while playing; idle is zero work.
- Lyrics are LRC: multiple `[mm:ss.xx]` stamps per line, `[offset:]` honoured; plain text remains
  untimed and is shown without a highlight.