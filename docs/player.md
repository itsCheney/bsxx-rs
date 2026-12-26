# Player

`bsxx-player` is a window around the runtime (see [runtime.md](runtime.md)). It draws the runtime's picture, passes mouse and keyboard to it, and plays its sound. It keeps no game logic of its own.

```sh
cargo run --release -p bsxx-player -- <game folder, .iso or .mdf>
```

With no path, the current folder is used when it holds `bsxx.dat`; otherwise the usage is printed. Options:

- `--font FILE`: the font for the message text (see below).
- `--no-audio`: do not open a sound device.

![The desktop player's picture: a scene of 館](screenshots/yakata-scene.webp)

## Window

The window opens at the game's size (`[main window]` of `bsxx.cfg`, else 800x600). It can be resized; the window keeps the game's aspect ratio while it is dragged (the side you drag is kept, the other follows), so there is no black bar. A maximized or full-screen window cannot match it, so there the picture keeps its aspect ratio and the rest is black. It is scaled bilinearly (a plain copy at scale 1), so a window of 125% or 150% on a high-DPI screen stays smooth. Mouse positions are mapped back to game pixels. Alt+Enter or F11 switches borderless full screen; so does the screen mode switch of the game's config screen, and the two stay in step. Closing the window asks the game's quit question first, as Esc does. So does the game's own quit (Esc asks first).

## Presentation and frame rate

The picture goes through the GPU (`wgpu`: Vulkan or OpenGL on Linux, Direct3D 12 on Windows, Metal on macOS). Each frame the game canvas is uploaded as a texture and drawn as one quad with linear filtering into the window, which is the same scaling as before, now done on the GPU. The surface uses the FIFO present mode, so frames are shown on the display's vertical blank (v-sync). The viewport keeps the game's aspect ratio, so a window of another ratio (maximized, full screen) still gets black bars.

The frame rate is capped at 60. On a display faster than 60 Hz a frame is shown only when 1/60 s has passed since the last one was due (deadlines advance by one period each, so the average is 60 and does not drift); on a 60 Hz display every vblank shows a frame, and a slower display runs at its own rate. Between frames the loop sleeps until the next one is due; it does not poll, and mouse and key events wake it at once.

The game still advances by the real time between frames; one step is at most 100 ms, so a stalled window does not make the game jump ahead. The script's frame step (16 ms) is unchanged.

If no GPU adapter can be opened (a VM without 3D, for example), the player says so at start and draws on the CPU through `softbuffer` as before (bilinear, same 60 fps cap, but no v-sync). The choice is made at run time; no build option is involved. A start that used the GPU prints `video: GPU (<adapter>)`.

## Keys and mouse

| Input | Does |
| --- | --- |
| Left button | click, or press a button of the game menu, a choice, a map icon |
| Right button | right click (hides the window, leaves a scene replay) |
| Wheel up | open the backlog while a message waits; scrolls screens |
| Enter, Space | advance the text |
| Ctrl (held) | skip |
| Tab | hide the window |
| F6, F7 | status screen, dress screen |
| PageUp | backlog |
| 0 to 9 | dress stage (when the game has one) |
| Esc | ask to quit; also ends a movie |
| Alt+Enter, F11 | full screen |

Movies (`movie/op.mpg`, `movie/staffroll.mpg`, MPEG-1 with MP2 audio) are decoded and played when the script calls them. The picture is fitted into the game screen and the sound is mixed with the rest. A click or a key (Esc included) ends the movie. The decoder is [pl_mpeg](https://github.com/phoboslab/pl_mpeg) (see `THIRD_PARTY.md`); a build without the `movie` feature of `bsxx-runtime` skips movies.

## Saves

Saves go to the `save` folder next to the game's `bsxx.dat`. When the folder given holds the game in a subfolder (for example `Files/` beside `INSTALL.DAT`), that subfolder is the game folder, so the saves go to `Files/save`. A `save` folder that exists is reused (any letter case); it is created only when missing. For a disc image (`.iso` or `.mdf`) the `save` folder is made next to the image; when that one already holds another game's saves (several images in one folder), a folder with the image's name gets the `save` folder instead. It holds the original save files (`common.dat`, `no001` and so on; see [saves.md](saves.md)), so saves of the original engine and the player can be swapped. `common.dat` is read at start (its volumes and all player settings are applied, including full screen) and written when the window closes, as the original does when it ends (a slot save writes it too), and the path is printed at start. The owner's choice, not the original's: when there is no `common.dat` to read, the master volume starts at 30% and every other volume at 50%. The master volume and the BGM selector are kept in `common.dat` like the other settings. If the folder can't be created (a read-only folder), saves are off and the player says so.

## Font

The games name a font of the system that is not in their files (`fontface` in `[default font]` of `bsxx.cfg`, such as `ＭＳ 明朝` or `WenQuanYi`). The player picks faces in this order and prints each one:

1. `--font FILE`, when given.
2. The system face whose family name is the `fontface`. Names are compared in any language of the font's name table, ignoring case, spaces and full-width forms (`ＭＳ 明朝` finds MS Mincho); a name that starts with the wanted one also counts (`WenQuanYi` finds `WenQuanYi Zen Hei`). Regular faces and shorter names win. Searched: the `Fonts` folder of Windows and `%LOCALAPPDATA%\Microsoft\Windows\Fonts`; `/System/Library/Fonts`, `/Library/Fonts`, `~/Library/Fonts`; on Linux `/usr/share/fonts`, `/usr/local/share/fonts`, `~/.fonts`, `~/.local/share/fonts`.
3. Japanese fonts (a file counts only if it has hiragana, katakana and a common kanji): on Windows `msgothic.ttc`, `msmincho.ttc`, `YuGothR.ttc`, `meiryo.ttc`; on macOS the Hiragino collections, then Arial Unicode; on Linux what `fc-match :lang=ja` names, then the IPA, Noto CJK, Takao and VL Gothic paths.
4. Chinese fonts: `msyh.ttc`, `simsun.ttc`, `simhei.ttf`, `mingliu.ttc`, `msjh.ttc`, `malgun.ttf`; `PingFang`, Hiragino Sans GB, STHeiti, Songti; on Linux `fc-match :lang=zh-cn`, Noto CJK, WenQuanYi.

A message (a name, a backlog line and so on) is drawn in one face: the first face that has all its characters. Only when no face has them all is each character taken from the first face that has it, as Windows fills in missing characters. Every face is scaled by its own em size, so the same nominal size gives the same em square. The fallback faces follow the style of the game's face: for a serif face (Mincho, Song, Ming, Serif in the name) the serif CJK fonts come first (Windows `msmincho.ttc`, `simsun.ttc`; macOS Hiragino Mincho, Songti; Linux IPAMincho, Noto Serif CJK, AR PL UMing), else the sans ones (`msgothic.ttc`, `msyh.ttc`, `simhei.ttf`; Hiragino Kaku Gothic, PingFang; IPAGothic, Noto Sans CJK, WenQuanYi). The order is printed at start. The game's own font file (`eudcfontface`) still draws the private-use characters. A `.ttc` collection is read at the face found (the first face for the fixed lists). Without any font the text is blank and a note is printed.

At start the player also reads up to 4000 messages of the script and decides the language of the text (printed as `text language`): kana mean Japanese, Han characters with almost no kana (fewer than one in twenty) mean Chinese, mostly Latin letters mean English. For a Chinese text WenQuanYi goes first, else SimHei (黑体), else another sans Chinese face, before the named face, so a translated game is drawn in one Chinese font throughout; the other fallbacks then come Chinese (sans, then serif) before Japanese. For Japanese and English text the Japanese fallbacks of both styles come before the Chinese ones.

The runtime takes the faces as a list (`Config::font`, first choice first).

## Sound

Sound comes out through the system's default output device (`cpal`). The runtime mixes at 44100 Hz on its own clock; the player passes what was mixed each frame to the device, converting the rate (linearly) and channels when the device differs. Output starts only when 80 ms is queued, goes silent when the queue runs dry and waits for 80 ms again, and what is queued past 250 ms is dropped, so frame jitter does not click. A 5 ms fade-in follows each start. Without a device, or with `--no-audio`, a note is printed and the game goes on silent.

The `audio` cargo feature (on by default) holds this. `cargo build -p bsxx-player --no-default-features` leaves it out and needs no system sound library. On Linux the build needs ALSA headers (`libasound2-dev` on Debian and Ubuntu).

## Android and iOS

The same player runs on phones and tablets, with a library in front of the games. The library turns with the device; a game is always shown in landscape. The app draws its own pages, so they look the same on both systems. The game files are not in the app: copy a game folder (or its `.iso`) to the device.

Library: the app searches the games folder, three folders deep, for games (a folder with `bsxx.dat`, an installer layout with `Files/`, or an `.iso` or `.mdf` image). The game played last is on top; "Continue" goes on from its newest save. The others follow as covers with their titles, last played first. A tap on a cover opens the game's page: play from the title, or start from one of its saves. Starting from a save runs the game's own start unseen, up to its first screen, and then loads the slot as the game's load screen does. "Hide from library" only takes the game off the list; its files stay.

Saves go to the game's `save` folder as on the desktop, so they move between the desktop and the phone with the game folder.

![The library](screenshots/app-library.webp)

### Playing by touch

| Gesture | Does |
| --- | --- |
| Tap | left click |
| Drag sideways | hold the left button (sliders) |
| Swipe down or up | wheel up or down (down opens the backlog) |
| Long press, or tap with two fingers | right click (hides the window, goes back) |
| Hold two fingers | skip, as Ctrl, until they lift |
| Back button (Android) | right click; closes the menu |

![A game with the buttons beside it](screenshots/app-game.webp)

The black bars beside the picture hold buttons: Menu, Hide and Quick save on the left, Backlog, Voice, Auto and Skip on the right. They never cover the picture. When the bars are too narrow the picture gets a little smaller; with a wide game on a tablet the buttons go below it. They press the buttons of the game's own menu, so one the game doesn't have is missing, and one it has switched off is dim. While a screen of the game is open, Hide is Back.

Menu holds the game: save, load, quick load, the game's settings, status, outfits, voice, backlog, and "Back to library" (a second tap leaves). The first game shows the gestures once.

The game waits while the app is in the background, and `common.dat` is written then, since the system may end a background app.

### Settings

| Setting | |
| --- | --- |
| Buttons beside the game | off gives the picture the whole screen |
| Swap sides | the two sides change places |
| Button names | the words under the buttons |
| Covers | the title alone, or the game's title screen, once you have played it |
| Look | light, dark, or as the system |
| Games folder | Android only; on iOS it is fixed |
| Text font | the system's, or a font file from the `fonts` folder in the games folder |
| Show hidden games | brings all of them back |

The first font file in `fonts` is used until another choice is made. It goes before the font the game names.

### Android

Android 8 or newer. The APK holds arm64, armv7 and x86_64 code. Put the games anywhere in the shared storage (`/storage/emulated/0`), for example in a `Games` folder. Reading them and writing the saves next to them needs access to all files on Android 11 and later: the app's first page opens the system page for it; allow it there and go back. Older versions ask for the storage permission. Then choose the games folder.

Text uses the system's Noto CJK fonts.

Build: `mobile/android/build-apk.sh OUT.apk VERSION` with the Android SDK, the NDK, `cargo-ndk` and the three Rust targets (see the script's head). The APK is signed with the key in `APK_KEYSTORE` when set, else with a new key for that build; a build signed with another key replaces an installed one only after that is removed (the saves stay in the game folders).

### iOS

iOS 14 or newer. The release has an unsigned IPA (`-ios-unsigned.ipa`); Apple only runs apps signed for the device, so install it with a sideloading tool that signs it with your Apple ID, such as AltStore, SideStore or Sideloadly. With a free Apple ID the signature lasts seven days and the tool has to refresh it.

The games go in the app's Documents folder: in the Files app it is "On My iPhone" (or iPad) › "bsxx-rs"; from a computer, Finder (or iTunes) file sharing shows the same folder. "Add games" (the plus) has these steps and opens the Files app. New games show up when the app comes back to the front. A font file put in its `fonts` folder goes before the system fonts; without one, the system's font folder is searched for Japanese and Chinese faces.

Build: `mobile/ios/build-ipa.sh OUT.ipa VERSION` on macOS with Xcode and the `aarch64-apple-ios` target.

## Releases

The GitHub workflow in `.github/workflows/release.yml` builds the player and the tool for four desktop targets (Linux x86_64, Windows x86_64, macOS arm64 and macOS x86_64), the Android APK and the iOS IPA. Pushing a tag named `v*` builds them all and creates a draft GitHub release with them; someone has to review and publish that draft by hand. Running the workflow by hand (workflow_dispatch) builds them as workflow artifacts only; given a `tag` (such as `v0.2.0`) it also makes that tag on the commit it built and a draft release, or a published one with `publish` on. The APK is signed with a stable key when the repository has the secrets `ANDROID_KEYSTORE_B64` (the keystore, base64), `ANDROID_KEYSTORE_PASS` and `ANDROID_KEY_ALIAS`, else with a key made for that build.

## Not done

- Movies are decoded on the main thread; a slow machine may stutter.
- No file dialog on the desktop; the game is given on the command line.
- On iOS only the app's own Documents folder is searched (no iCloud Drive or other providers yet).
- Opening a game scans the system fonts for the face the game names, which takes a moment on a phone.
- The sound latency is about 80 ms plus the device's own buffer.
