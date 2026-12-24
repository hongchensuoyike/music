# Framework, R2, media and packaging notes

Implementation notes that would make `AGENTS.md` too long: the R2 client contract, media
limits, known Rune framework constraints, and the build/packaging tooling. The behavioural
rules live in `docs/architecture.md`.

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

- Playback uses `rune::Player::audio` (Rune's native OS streaming player: AVPlayer on iOS/macOS,
  Media Foundation on Windows, `<audio>` on web, GStreamer on Linux). `load_song` only ensures
  the file is cached and constructs the player; the track starts without decoding the whole file.
  Upload validation still decodes once with `AudioClip` to read the duration and reject corrupt
  files (Rune's 64M-sample cap is about 11 minutes per track).
- **MP3 with a trailing ID3v1 tag inside the last frame.** Some taggers write the 128-byte
  `TAG` block so it starts before the final MPEG frame ends (e.g. 七里香, 4,788,294 bytes). Rune's
  `rune-audio` stripper removes the last 128 bytes blindly, then reports the shortened final frame
  as `UnexpectedEof` ("unexpected end of audio data"); the file is fine on R2 and plays when the
  full frame bytes are kept. Upload validation uses the app-side workaround in
  `cloud::decode_audio_bytes` (retry after appending 128 zero bytes), while playback streams the
  file through the native player, which tolerates it.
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

## Build and packaging notes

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
`scripts\install-ios.command` builds `aarch64-apple-ios`, assembles `dist/ios/Music.app`, signs
it and installs + launches it on the paired iPhone (iOS bundle `com.xduncle.music`; Android
keeps `dev.music.app`; Team `359Z5X8WKY`); `--debug`, `--simulator`, `--build-only`,
`--no-launch` and `--device <UDID>` mirror the diary script. The free personal-team profile lasts 7 days: when `target/ios-sign/profile.mobileprovision`
is missing, expired or for another bundle id, the script asks Xcode (`ios/Provision.xcodeproj`,
`-allowProvisioningUpdates`) to mint a fresh one before signing. Running it weekly renews and
reinstalls in one step.
