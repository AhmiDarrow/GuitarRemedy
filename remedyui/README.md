# GuitarRemedy on RemedyUI

The native GuitarRemedy: `core/` (crate `guitar_core`) is the app's logic, ported from the
shipped TypeScript and checked against it; this crate is the interface. `PAGES.md` explains
how pages are written, `PARITY.md` how the port compares with the web app.

```text
cargo test --release --workspace        # everything, headless
cargo remedy run                        # the app
```

## Updates

Built in (`src/update.rs`, engine feature `update`), the same way as the other Remedy apps:

- A check 20 s after start and every 4 hours; after a failed check the next comes after 15
  minutes, doubling up to 4 hours. `GUITARREMEDY_NO_UPDATE=1` turns the checks off;
  `GUITARREMEDY_UPDATE_FEED=<url>` asks another feed (the release tests); `--install-update`
  checks at once and presses Install itself (the release tests).
- A release found is only offered: the strip over the page and About show "Install <version> &
  restart", and nothing is downloaded or installed until it is pressed. That one press
  downloads the release, verifies it with the minisign key GuitarRemedy 0.3.x already trusts
  (the `pubkey` in `src-tauri/tauri.conf.json`; a test checks they match), installs it
  silently (no wizard) and the new app reopens (`[windows] relaunch_after_update`). On Android
  the system installer asks (Android always does).
- Pressed over work in progress (a running practice timer, sound playing in the audio session,
  and whatever a page holds with `cx.hold(...)`: a microphone, a song conversion, an unsaved
  tab), it says so and installs as soon as that ends; Cancel drops it.
- A failed update says why and opens the download page; About offers Install again to retry.
  About also has "Check for updates" and the state; the strip shows progress.

One `latest.json` serves both apps (`pack/latest_json.py`):

| Reader | Reads |
|---|---|
| 0.3.x (Tauri 2 updater plugin 2.10) | `version` (semver, newer than its own), `pub_date` (RFC 3339), `platforms["windows-x86_64-nsis"]` then `platforms["windows-x86_64"]`: `url`, `signature` = base64 of the `.sig` text |
| 1.x and 2.x (this app) | `version`, its platform's `url`, `signature`, `sha256`, `size` (`windows-x86_64`, `linux-x86_64`, `android-aarch64`, `android-armv7`). 2.x also needs the signature to name the version: the signer's trusted comment carries the file name, which holds it |

0.3.x asks first too (its About page's update button), then runs the downloaded `.exe` as
`<setup> /P /R /UPDATE /ARGS` (passive mode) and exits. The new Setup is an Inno Setup
installer, which knows none of those switches; `tauri_updater = true` under
`[windows.replaces]` (cargo-remedy from RemedyUI's `tauri_updater` change) makes a launch like
that end at once and start Setup again with `/VERYSILENT` once it has exited, so there is no
wizard and the new app starts afterwards. `[windows.replaces]` also makes it take the Tauri
NSIS install over: it waits for 0.3.x to close, removes its program files, shortcuts
and `Software\Ahmi Darrow\GuitarRemedy` key (and a per-machine MSI install, if any), and
installs to `%LOCALAPPDATA%\Programs\GuitarRemedy`. See "From 0.3.x" below for what this does
not cover.

## Releasing

1. Set the version in `Cargo.toml` (and the CHANGELOG at the repo root).
2. `cargo test --release --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`.
3. `cargo remedy package` (Windows Setup and portable zip) and `cargo remedy package --target android`
   (`REMEDY_ANDROID_KEYSTORE_PASSWORD`: the APK is signed with the Android key here). No
   update key on this PC: leave `REMEDY_UPDATE_KEY` unset.
4. Before release: `python pack/e2e_update.py` with a throwaway key (a test copy updates
   itself from a local feed; a tampered download is refused; the real install is untouched)
   and, in WSL, `python3 pack/e2e_update_linux.py <old> <new>`.
5. Create a **draft** release `v<version>` and upload `GuitarRemedy_<version>_x64-setup.exe`,
   `GuitarRemedy_<version>_x64-portable.zip` and `GuitarRemedy_<version>_universal.apk`
   from `target/remedy/dist`, with the notes from `docs/RELEASE-<version>.md`, and the Linux
   program `GuitarRemedy_<version>_linux-x86_64` built in WSL (`cargo remedy package --target
   linux`): 1.0.2 shipped one, and a feed without `linux-x86_64` leaves those installs with
   no update. Merge the release commit to `main` and push first: the signing workflow reads
   the version from `main`.
6. Sign it: `gh workflow run release-sign.yml -f tag=v<version>`. On a hosted runner,
   `.github/workflows/release-sign.yml` signs each package with the update key (the repo
   secret `TAURI_SIGNING_PRIVATE_KEY`: the key GuitarRemedy 0.3.x was released with, which
   0.3.x accepts only), writes `latest.json` (`pack/latest_json.py`), checks every signature
   and `latest.json` entry as both updaters will (`pack/sigcheck`), adds `SHA256SUMS`, and
   uploads them to the draft, which stays a draft. `pack/release.sh` holds those steps.
7. Publish the draft (`releases/latest/download/latest.json` only serves published releases).

## From 0.3.x: what to know

- **Saved data carries over once** (`src/legacy.rs`). 0.3.x keeps the profile and progress,
  lesson notes, the practice journal, Your tabs and the tuner's settings in the WebView's
  localStorage (`%LOCALAPPDATA%\com.ahmidarrow.guitarremedy\EBWebView\Default\Local Storage\leveldb`).
  On a first launch with no files of its own, 1.x reads that LevelDB (read-only, no lock),
  takes the newest value of each key, runs each store through the same checks as its own
  files and writes them to its data folder (same JSON, same keys). A damaged database is
  skipped; startup never fails. Tested on a real profile written by headless Edge
  (`tests/fixtures/legacy`).
- **Silent from 0.3.x needs a cargo-remedy with `tauri_updater`.** Package the release with
  one built from RemedyUI's `tauri_updater` change (or a release that has it); an older
  cargo-remedy ignores the key, and the first update from 0.3.x shows Setup's wizard. The
  silent restart is checked with a throwaway Inno Setup installer built from the same
  `[Code]`, not with a real 0.3.x install.
- **Uninstall entry and folder change**: the new install lives in
  `%LOCALAPPDATA%\Programs\GuitarRemedy`; pinned taskbar shortcuts to the old exe stop working.
- The old program's file name: a real Tauri install names it after the Cargo package
  (`guitar-remedy.exe`, the uninstall entry's `MainBinaryName`), listed first so setup waits
  for it to close; `GuitarRemedy.exe` (`productName`) is listed too. Its shortcut is `GuitarRemedy\GuitarRemedy.lnk` in the
  Start menu and its key `Software\Ahmi Darrow\GuitarRemedy` (Tauri's publisher).
- **Android**: 0.3.x shipped debug-signed APKs and has no in-app updater there; the release
  APK cannot install over a debug-signed one. Uninstalling first deletes 0.3.x's
  `app_webview` folder, so the carry-over (which looks there too) finds nothing on a phone:
  players keep their tabs only by exporting `.grtab.json` files from 0.3.x before
  uninstalling and uploading them in 1.x (Song → tabs takes them). Progress, the journal
  and settings are lost on Android.
- The 0.3.x → 1.0 path itself (a real Tauri client installing the new Setup) is not covered
  by an automated test yet.
