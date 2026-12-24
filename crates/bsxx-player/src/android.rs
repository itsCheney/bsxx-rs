//! Android: what the app asks of the Java side of the activity (storage
//! access, screen, clipboard), and the app's start.

use crate::mobile;
use crate::platform::{Insets, Platform};
use jni::objects::{JObject, JValue};
use jni::JavaVM;
use std::path::PathBuf;
use std::sync::OnceLock;
use winit::event_loop::EventLoop;
use winit::platform::android::activity::ndk::configuration::UiModeNight;
pub use winit::platform::android::activity::AndroidApp;
use winit::platform::android::EventLoopBuilderExtAndroid;
use winit::window::Window;

static APP: OnceLock<AndroidApp> = OnceLock::new();

/// Runs `f` with the Java environment and the activity.
fn with_activity<T>(
    f: impl FnOnce(&mut jni::JNIEnv, &JObject) -> jni::errors::Result<T>,
) -> Option<T> {
    let app = APP.get()?;
    // SAFETY: the pointers come from the running activity and stay valid
    // while the app runs.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    // The app's own thread stays attached for good, so local references
    // have to go with a frame.
    let r = env.with_local_frame(32, |env| f(env, &activity));
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    r.ok()
}

fn sdk_int(env: &mut jni::JNIEnv) -> jni::errors::Result<i32> {
    env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?
        .i()
}

const READ: &str = "android.permission.READ_EXTERNAL_STORAGE";
const WRITE: &str = "android.permission.WRITE_EXTERNAL_STORAGE";

/// Whether the app may read and write the shared storage: "all files
/// access" from Android 11, the storage permission before.
fn has_access() -> bool {
    with_activity(|env, activity| {
        if sdk_int(env)? >= 30 {
            env.call_static_method(
                "android/os/Environment",
                "isExternalStorageManager",
                "()Z",
                &[],
            )?
            .z()
        } else {
            let name = env.new_string(WRITE)?;
            let r = env
                .call_method(
                    activity,
                    "checkSelfPermission",
                    "(Ljava/lang/String;)I",
                    &[JValue::Object(&name)],
                )?
                .i()?;
            Ok(r == 0)
        }
    })
    .unwrap_or(false)
}

/// Opens the system page that grants the access (Android 11 and later), or
/// asks for the storage permission (before).
fn request_access() {
    with_activity(|env, activity| {
        if sdk_int(env)? >= 30 {
            let package = env
                .call_method(activity, "getPackageName", "()Ljava/lang/String;", &[])?
                .l()?;
            let package = env
                .get_string(&package.into())?
                .to_str()
                .unwrap_or("")
                .to_owned();
            let uri_text = env.new_string(format!("package:{package}"))?;
            let uri = env
                .call_static_method(
                    "android/net/Uri",
                    "parse",
                    "(Ljava/lang/String;)Landroid/net/Uri;",
                    &[JValue::Object(&uri_text)],
                )?
                .l()?;
            let action =
                env.new_string("android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION")?;
            let intent = env.new_object(
                "android/content/Intent",
                "(Ljava/lang/String;Landroid/net/Uri;)V",
                &[JValue::Object(&action), JValue::Object(&uri)],
            )?;
            env.call_method(
                activity,
                "startActivity",
                "(Landroid/content/Intent;)V",
                &[JValue::Object(&intent)],
            )?;
        } else {
            let list = env.new_object_array(2, "java/lang/String", JObject::null())?;
            let read = env.new_string(READ)?;
            let write = env.new_string(WRITE)?;
            env.set_object_array_element(&list, 0, read)?;
            env.set_object_array_element(&list, 1, write)?;
            env.call_method(
                activity,
                "requestPermissions",
                "([Ljava/lang/String;I)V",
                &[JValue::Object(&list), JValue::Int(1)],
            )?;
        }
        Ok(())
    });
}

/// The borders the display cutout takes from the window (Android 9 and
/// later).
fn insets(_: &Window) -> Insets {
    with_activity(|env, activity| {
        if sdk_int(env)? < 28 {
            return Ok(Insets::default());
        }
        let window = env
            .call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?
            .l()?;
        let decor = env
            .call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?
            .l()?;
        let root = env
            .call_method(
                &decor,
                "getRootWindowInsets",
                "()Landroid/view/WindowInsets;",
                &[],
            )?
            .l()?;
        if root.is_null() {
            return Ok(Insets::default());
        }
        let cutout = env
            .call_method(
                &root,
                "getDisplayCutout",
                "()Landroid/view/DisplayCutout;",
                &[],
            )?
            .l()?;
        if cutout.is_null() {
            return Ok(Insets::default());
        }
        let mut side = |name| {
            env.call_method(&cutout, name, "()I", &[])?
                .i()
                .map(f64::from)
        };
        Ok(Insets {
            left: side("getSafeInsetLeft")?,
            top: side("getSafeInsetTop")?,
            right: side("getSafeInsetRight")?,
            bottom: side("getSafeInsetBottom")?,
        })
    })
    .unwrap_or_default()
}

fn dark() -> bool {
    APP.get()
        .is_some_and(|app| app.config().ui_mode_night() == UiModeNight::Yes)
}

fn landscape(_: &Window, only: bool) {
    // ActivityInfo's SCREEN_ORIENTATION_SENSOR_LANDSCAPE and FULL_USER.
    let orientation = if only { 6 } else { 13 };
    with_activity(|env, activity| {
        env.call_method(
            activity,
            "setRequestedOrientation",
            "(I)V",
            &[JValue::Int(orientation)],
        )?;
        Ok(())
    });
}

fn copy_text(text: &str) -> bool {
    with_activity(|env, activity| {
        let service = env.new_string("clipboard")?;
        let manager = env
            .call_method(
                activity,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[JValue::Object(&service)],
            )?
            .l()?;
        if manager.is_null() {
            return Ok(false);
        }
        let label = env.new_string("bsxx-rs")?;
        let text = env.new_string(text)?;
        let clip = env
            .call_static_method(
                "android/content/ClipData",
                "newPlainText",
                "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;",
                &[JValue::Object(&label), JValue::Object(&text)],
            )?
            .l()?;
        env.call_method(
            &manager,
            "setPrimaryClip",
            "(Landroid/content/ClipData;)V",
            &[JValue::Object(&clip)],
        )?;
        Ok(true)
    })
    .unwrap_or(false)
}

/// The platform of the running activity.
pub fn android_platform(app: &AndroidApp) -> Platform {
    let _ = APP.set(app.clone());
    Platform {
        start: PathBuf::from("/storage/emulated/0"),
        games: None,
        state: app.internal_data_path().map(|d| d.join("bsxx-player.txt")),
        has_access: Some(has_access),
        request_access: Some(request_access),
        insets,
        dark,
        landscape,
        open_files: None,
        copy_text,
    }
}

/// The app's start, called from `android_main`.
pub fn run(app: AndroidApp) {
    let platform = android_platform(&app);
    let event_loop = match EventLoop::builder().with_android_app(app).build() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("bsxx-player: {e}");
            return;
        }
    };
    if let Err(e) = mobile::run(event_loop, platform) {
        eprintln!("bsxx-player: {e}");
    }
}
