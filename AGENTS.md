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
Windows locks `target\debug\music.exe`, so `cargo run`, `cargo test` and `--snap` fail to
replace it. Close it first — `Stop-Process -Name music -Force` — without asking, then rebuild;
never rename the exe or reach for a second `CARGO_TARGET_DIR` to work around the lock.

Windows, Android and iOS launchers (`scripts\run.cmd`, `scripts\install.cmd`,
`scripts\build-windows.cmd`, `scripts\android-emulator.cmd`, `scripts\install-ios.command`)
are documented in `docs/framework-notes.md`; `--scene` names live in `src/scenes.rs`.

## Shape

```
build.rs          embeds assets\app-icon.ico as the exe's own icon resource (Windows only)
src/lib.rs        AppSpec, poll, keyboard, startup sync
src/view.rs       root phone column, titlebar, page switch, sheets, toast
src/model/        Screen/State, songs + Library, LRC parser, Settings
  state/          State split into sub-structs: parts.rs (ListState, CloudState, PlaybackState,
                  Drafts, Paths, UiState, LayoutState), playback.rs, cloud_ops.rs and poll.rs
src/cloud/        R2 SigV4 client; per-job modules (upload, sync, edit, load, delete, move_order,
                  prefetch) with cloud/tests.rs for job tests
src/vault/        the R2 credential in the platform store (Credential Manager / Keychain /
                  Keystore), one file per target plus an in-process store for tests
src/cache.rs      app dirs, atomic writes, cache scan/stats
src/theme.rs      dark/light palette + metrics
src/i18n.rs       every UI string: one key, two columns (en source + zh-CN)
src/ui/           music list, detail/player, add, settings, shared widgets
src/scenes.rs     headless fixtures
src/tests/        Runtime interaction tests, split by page: mod.rs (harness), list.rs,
                  detail.rs, gestures.rs, lyrics.rs, search.rs, settings.rs
android/          AndroidManifest.xml, res/ (adaptive launcher icon) and MusicActivity.kt
ios/              Info.plist (scene lifecycle, portrait, ProMotion), AppIcon.appiconset, privacy
                  manifest, and the Provision.xcodeproj stub for automatic profile renewal
scripts/install-ios.command  build + sign + install on the iPhone (standalone Rune iOS host)
src/android_jni.rs  the one `unsafe` island on Android: `JNI_OnLoad` keeps the JavaVM and the
                  Application the Keystore needs, then hands both to Rune's host
docs/architecture.md     detailed behavioural rules (source of truth for the summary below)
docs/framework-notes.md  R2 client, media limits, Rune constraints, build/packaging notes
```

## Hard rules

The full contract, with geometry and storage order, is in `docs/architecture.md`. The short
version every change must keep:

- **Phone first.** 390 pt fixed width, resizable height (min 480 pt), re-asserted in the root.
- **Song page rhythm** is solved by `detail::page_plan`; rows are read from the height, never capped.
- **Pinned footers** pad by `metrics::GAP + safe_area bottom` while their surface reaches the edge.
- **Two tabs only:** `音乐` and `设置`; add/search live in the music header.
- **Page switches** go through `State::enter`; the list lands on the playing row, only on page switches.
- **Sideways list pull** opens the playing song; the bar owns its search pull; trackpad runs via `on_wheel`.
- **Search takes over the bar** at bar height; the add button leaves while searching.
- **R2 credentials live only in the system vault** (`src/vault/`); `settings.json` never keeps them,
  no filesystem fallback, and tests use the in-process store.
- **One cloud task at a time.** A saved credential shows the status card; a failure reopens the form
  and reports the error on the settings card only — the music page shows no connect or error banner.
- **The list owns scrolling:** fixed bar, collapsible mini player (except search/reorder/landing),
  page switches arrive with it out; settings scrolls under a transparent top band.
- **Playback pages use a back arrow**; down/right swipes return; the song page's record/tonearm,
  title cut, lyric preview and bottom transport follow `docs/architecture.md`.
- **Lyrics show whole rows**, fitted by measured row heights; no cut lines.
- **Playback extras:** repeat (persisted), sleep timer 15–90 min (session only, 1 Hz while armed),
  and the volume card on both transports (saved when the finger lifts).
- **Icons are authored in `src/ui/icons.rs`** with accessible labels; no raw Unicode stand-ins.
- **No SQL database.** `settings.json` + `library.json` + `cache/<id>/` are the store; add SQLite
  only with a migration plan.
- **Download on play, cache forever.** Audio downloads in `load_song`; missing covers/lyrics ride
  the prefetch round, never audio. A refresh reads only `library.json`.
- **List covers** are decoded in poll batches into `cover_thumbs`, content-addressed by
  `assets_rev`; generated tiles cover the gap until decoded.
- **R2 is remote truth; bucket is constant `music`.** `library.json` keeps marker `rune-music`;
  create a missing bucket; never write a manifest entry before its objects exist.
- **Manifest ETag is its version.** One `HEAD library.json`; matching token skips download; mismatch
  replaces the local copy wholesale (no merge/timestamps).
- **Writes go R2 first, then cache** (objects, manifest, then local files); a failed write leaves
  the local copy untouched and reports the error on the originating page.
- **Edits re-read the manifest before writing** and touch only that song; audio object id is its
  SHA-256 (immutable); edits change title/artist/cover/lyrics only.
- **No network or decode work on the UI thread** (`Latest` + `poll`); `view` is pure.
- **Search is an in-memory index** rebuilt when the cache changes, never persisted; a lyric hit
  shows the matching line; matched text is highlighted by ranges, never reshaped.
- **Prefetch covers** up to 64 missing covers/lyrics after a successful refresh; remember missing
  objects; never spin on a library with missing objects; rescan cache after a round.
- **Reorder uses `rune_kit::SortableList`**; the bar keeps add/search and only lights sort; needs
  two songs; a row tap never opens a song; pin lifts to top; no hand-rolled drag payloads.
- **List order is `Song.position`**, renumbered by `POSITION_STEP`; moves touch only given ids;
  filtered lists never reorder; new uploads land at `lowest - POSITION_STEP`.
- **Fail safe on cache:** never wipe cache because a remote manifest is empty; deletion is explicit;
  app folder is `Music` with `adopt_previous_dir` for the old name.
- **Theme tokens only**; 12 pt rhythm via `metrics::GAP`/`PAD`/`CARD_PAD`, `metrics::n` only for
  tight component-internal spacing.
- **Strings are translation keys** (`crate::t!`/`tf!`), both languages in `src/i18n.rs`; Chinese
  follows Cloudflare's Simplified Chinese wording; language is a setting.
- **Test interactions by state → presented geometry**, not pixels, using the runtime harness in
  `src/tests/mod.rs` and its per-page submodules.
- **Android packaging lives in `android/`**; `rune::android_main!(start)` stays in `src/lib.rs`.
- **Editing lives behind the song page's pencil**: `Screen::Edit` and `Screen::EditLyrics`, back
  returns to the opener, clearing lyrics confirms, rightward pull goes back.
- **The library stays private forever**: no public bucket, share link, catalogue or shared listen.
- **Commit every finished change** with `git add -A && git commit`.

See `docs/framework-notes.md` for the R2 client contract, media limits, Rune framework notes and
packaging scripts.
