//! The Android app: the native activity's entry point. Everything else is in
//! `bsxx-player`. Built with `cargo ndk`; see `mobile/android`.

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: bsxx_player::android::AndroidApp) {
    bsxx_player::android::run(app);
}
