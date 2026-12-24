//! What the phone app asks of the system it runs on. Android's side is in
//! `android`, iOS's at the end of this file.

use std::path::{Path, PathBuf};
use winit::window::Window;

/// The unsafe borders of the window in physical pixels: notch, camera, home
/// bar.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Insets {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// What the platform tells the app, and does for it.
pub struct Platform {
    /// The folder the folder browser starts in.
    pub start: PathBuf,
    /// A fixed games folder (iOS Documents); None: the user picks one.
    pub games: Option<PathBuf>,
    /// Where the app keeps its place and the recent games.
    pub state: Option<PathBuf>,
    /// Whether the app may read the shared storage (None: always).
    pub has_access: Option<fn() -> bool>,
    /// Asks the system for that access.
    pub request_access: Option<fn()>,
    pub insets: fn(&Window) -> Insets,
    /// Whether the system is in dark mode.
    pub dark: fn() -> bool,
    /// true: only landscape (a game runs); false: any orientation.
    pub landscape: fn(&Window, bool),
    /// Opens the Files app at the app's Documents folder (iOS).
    pub open_files: Option<fn()>,
    /// Puts text on the clipboard; false when that failed.
    pub copy_text: fn(&str) -> bool,
}

impl Platform {
    /// A stand-in with no system behind it, for desktop previews and tests.
    pub fn desktop(start: PathBuf) -> Platform {
        Platform {
            start,
            games: None,
            state: None,
            has_access: None,
            request_access: None,
            insets: |_| Insets::default(),
            dark: || true,
            landscape: |_, _| {},
            open_files: None,
            copy_text: |_| false,
        }
    }
}

/// The full window in physical pixels, the size of the drawing surface and of
/// touch coordinates.
pub fn window_size(w: &Window) -> (u32, u32) {
    // On iOS `inner_size` is only the safe area; the view and its touches
    // cover the whole window.
    let s = if cfg!(target_os = "ios") {
        w.outer_size()
    } else {
        w.inner_size()
    };
    (s.width, s.height)
}

/// The font files in `dir`, sorted.
pub fn fonts_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().is_some_and(|e| {
                    matches!(
                        e.to_string_lossy().to_lowercase().as_str(),
                        "ttf" | "ttc" | "otf" | "otc"
                    )
                })
        })
        .collect();
    v.sort();
    v
}

/// The iOS app: games go in the app's Documents folder (shown in the Files
/// app as "On My iPhone › bsxx-rs"); a font file in `Documents/fonts` goes
/// before the system fonts.
#[cfg(target_os = "ios")]
pub fn ios_platform() -> Result<Platform, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("no home folder")?;
    let docs = home.join("Documents");
    // The Files app shows the folder only when it holds something.
    let _ = std::fs::create_dir_all(docs.join("fonts"));
    Ok(Platform {
        start: docs.clone(),
        games: Some(docs),
        state: Some(home.join("Library/bsxx-player.txt")),
        has_access: None,
        request_access: None,
        insets: ios::insets,
        dark: ios::dark,
        landscape: ios::landscape,
        open_files: Some(ios::open_files),
        copy_text: ios::copy_text,
    })
}

/// The Files app's address for a folder.
#[cfg(any(target_os = "ios", test))]
fn files_url(path: &str) -> String {
    let mut url = String::from("shareddocuments://");
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

#[cfg(target_os = "ios")]
mod ios {
    use super::{files_url, Insets};
    use block2::Block;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send, msg_send_id, sel};
    use objc2_foundation::{NSDictionary, NSString, NSURL};
    use winit::platform::ios::{ValidOrientations, WindowExtIOS};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use winit::window::Window;

    /// winit's inner rectangle is the safe area, its outer one the window.
    pub fn insets(w: &Window) -> Insets {
        let (Ok(inner), Ok(outer)) = (w.inner_position(), w.outer_position()) else {
            return Insets::default();
        };
        let (safe, full) = (w.inner_size(), w.outer_size());
        let left = f64::from(inner.x - outer.x).max(0.0);
        let top = f64::from(inner.y - outer.y).max(0.0);
        Insets {
            left,
            top,
            right: (f64::from(full.width) - f64::from(safe.width) - left).max(0.0),
            bottom: (f64::from(full.height) - f64::from(safe.height) - top).max(0.0),
        }
    }

    pub fn dark() -> bool {
        // SAFETY: plain UIKit getters, called on the main thread.
        unsafe {
            let screen: Option<Retained<AnyObject>> = msg_send_id![class!(UIScreen), mainScreen];
            let Some(screen) = screen else { return false };
            let traits: Option<Retained<AnyObject>> = msg_send_id![&screen, traitCollection];
            let Some(traits) = traits else { return false };
            let style: isize = msg_send![&traits, userInterfaceStyle];
            style == 2
        }
    }

    pub fn landscape(w: &Window, only: bool) {
        w.set_valid_orientations(if only {
            ValidOrientations::Landscape
        } else {
            ValidOrientations::LandscapeAndPortrait
        });
        // iOS 16 turns the screen only when the view controller says that
        // its orientations changed.
        let Ok(handle) = w.window_handle() else {
            return;
        };
        let RawWindowHandle::UiKit(h) = handle.as_raw() else {
            return;
        };
        let Some(vc) = h.ui_view_controller else {
            return;
        };
        // SAFETY: the pointer is the live view controller of `w`, and this
        // is the main thread.
        unsafe {
            let vc: &AnyObject = vc.cast::<AnyObject>().as_ref();
            let update = sel!(setNeedsUpdateOfSupportedInterfaceOrientations);
            let has: bool = msg_send![vc, respondsToSelector: update];
            if has {
                let _: () = msg_send![vc, setNeedsUpdateOfSupportedInterfaceOrientations];
            }
        }
    }

    pub fn open_files() {
        let Some(home) = std::env::var_os("HOME") else {
            return;
        };
        let docs = std::path::Path::new(&home).join("Documents");
        let url = NSString::from_str(&files_url(&docs.to_string_lossy()));
        // SAFETY: a well-formed string; an empty options dictionary and no
        // completion handler are allowed.
        unsafe {
            let Some(url) = NSURL::URLWithString(&url) else {
                return;
            };
            let app: Option<Retained<AnyObject>> =
                msg_send_id![class!(UIApplication), sharedApplication];
            let Some(app) = app else { return };
            let options = NSDictionary::<NSString, NSString>::new();
            let done: Option<&Block<dyn Fn(Bool)>> = None;
            let _: () =
                msg_send![&app, openURL: &*url, options: &*options, completionHandler: done];
        }
    }

    pub fn copy_text(text: &str) -> bool {
        // SAFETY: the general pasteboard, on the main thread.
        unsafe {
            let board: Option<Retained<AnyObject>> =
                msg_send_id![class!(UIPasteboard), generalPasteboard];
            let Some(board) = board else { return false };
            let text = NSString::from_str(text);
            let _: () = msg_send![&board, setString: &*text];
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_url_is_percent_encoded() {
        assert_eq!(
            files_url("/var/a b/Documents#é"),
            "shareddocuments:///var/a%20b/Documents%23%C3%A9"
        );
    }

    #[test]
    fn fonts_are_sorted_font_files_only() {
        let dir = std::env::temp_dir().join(format!("bsxx-fonts-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("c.ttf")).unwrap();
        for f in ["b.OTF", "a.ttc", "notes.txt"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        assert_eq!(fonts_in(&dir), [dir.join("a.ttc"), dir.join("b.OTF")]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn desktop_stands_in() {
        let p = Platform::desktop(PathBuf::from("/x"));
        assert!(p.games.is_none() && (p.dark)() && !(p.copy_text)("a"));
    }
}
