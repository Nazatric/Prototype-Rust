//! NativeActivity entry point — the Android-specific shell around the
//! SHARED winit [`crate::app::App`] handler.
//!
//! Compiled ONLY when `feature = "android-activity"` is enabled AND the
//! target is Android: the native glue cannot link anywhere else.  On every
//! other host this module does not exist, which is why `cargo test
//! --workspace` stays green on Linux CI.
//!
//! Everything the app actually DOES — scan-or-setup, device-free shader
//! boot, wgpu surface + pipeline bring-up, the redraw loop, touch/mouse/
//! keyboard input — lives in [`crate::app`] and runs unchanged on the
//! desktop demo (`prototype-demo`'s `demo-render` bin).  This module only
//! supplies the three things that genuinely cannot leave Android:
//!
//! 1. the logcat sink ([`init_logging`]);
//! 2. the exported `android_main` symbol (unmangled, Rust-ABI —
//!    android-activity 0.6's contract; no proc-macro helper exists in
//!    0.6, the old `#[android_activity::main]` came from 0.5-era
//!    crates);
//! 3. winit's Android event-loop builder (`with_android_app`) — winit
//!    owns the event loop on Android (its `android-native-activity`
//!    backend wraps android-activity's poll loop — the two must never
//!    be driven separately).
//!
//! # Safety
//!
//! FFI with the Android native glue cannot be expressed in safe Rust;
//! this module is the ONE documented exception to the workspace-wide
//! deny(unsafe_code) rule (see PROGRESS.md "unsafe policy").  It is
//! compile-proven only in this sandbox (no NDK/GPU here); the first real
//! execution is the user's CI-built APK on a device.

#![cfg(feature = "android-activity")]
#![cfg(target_os = "android")]
// FFI with the Android native glue cannot be expressed in safe Rust; this
// module is the ONE documented exception to the workspace-wide
// deny(unsafe_code) rule (see PROGRESS.md "unsafe policy").
#![allow(unsafe_code)]

use android_activity::AndroidApp;
use android_logger::{AndroidLogger, Config};
use winit::event_loop::EventLoop;
use winit::platform::android::EventLoopBuilderExtAndroid;

use crate::app::{scan_or_setup, App, AppState};
use crate::game_files;

/// TEMPORARY device-evidence sink.  With wireless ADB gone there is no
/// logcat, so every log record is teed to a file the terminal can read.
const PROBE_LOG: &str = "/storage/emulated/0/Antigem/prototype-rs.log";
struct FileTeeLogger {
    android: AndroidLogger,
    file: std::sync::Mutex<std::fs::File>,
}

impl log::Log for FileTeeLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        self.android.enabled(metadata)
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        self.android.log(record);
        if let Ok(mut f) = self.file.lock() {
            use std::io::Write as _;
            let ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let _ = writeln!(
                f,
                "{}.{:03} [{}] {}",
                ms / 1000,
                ms % 1000,
                record.level(),
                record.args()
            );
            let _ = f.flush();
        }
    }

    fn flush(&self) {
        self.android.flush();
        if let Ok(mut f) = self.file.lock() {
            use std::io::Write as _;
            let _ = f.flush();
        }
    }
}

/// Install the logcat sink tagged `prototype-rs`, teed to a file.
pub fn init_logging(app: &AndroidApp) {
    let config = Config::default()
        .with_max_level(log::LevelFilter::Info)
        .with_tag("prototype-rs");
    if let Err(e) =
        crate::log_rotate::rotate_log_if_large(
            std::path::Path::new(PROBE_LOG),
            crate::log_rotate::PROBE_LOG_MAX_BYTES,
        )
    {
        let _ = e; // rotation is best-effort; append below still works
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(PROBE_LOG);
    match file {
        Ok(file) => {
            let logger = FileTeeLogger {
                android: AndroidLogger::new(config),
                file: std::sync::Mutex::new(file),
            };
            if log::set_boxed_logger(Box::new(logger)).is_ok() {
                log::set_max_level(log::LevelFilter::Info);
                log::info!("file log: {PROBE_LOG}");
            }
        }
        Err(e) => {
            android_logger::init_once(config);
            log::warn!("file log unavailable ({PROBE_LOG}): {e}");
        }
    }
    // With logcat unreachable, a native panic would otherwise vanish.
    // Install a hook AFTER the logger so the message reaches the file.
    std::panic::set_hook(Box::new(|info| {
        log::error!("PANIC: {info}");
        if let Some(location) = info.location() {
            log::error!("PANIC at {}:{}:{}", location.file(), location.line(), location.column());
        }
    }));
    let _ = app; // kept for future vm-visibility config
}

/// Hide the Android status and navigation bars (immersive sticky) so the
/// game surface owns the whole panel.
///
/// The manifest theme hides the title and status bars, but the gesture
/// handle / navigation bar is a window-level system UI flag; only the
/// activity's decor view can set it.  `LAYOUT_*` expands the surface
/// under the bars, `HIDE_NAVIGATION | FULLSCREEN` remove them, and
/// `IMMERSIVE_STICKY` restores the hidden state after a transient
/// edge swipe (which is why this runs on every resume).
pub fn apply_immersive(app: &AndroidApp) {
    use jni::objects::JObject;
    use jni::{jni_sig, jni_str, JValue, JavaVM};

    // android.view.View system-UI flags: HIDE_NAVIGATION 0x2,
    // FULLSCREEN 0x4, LAYOUT_STABLE 0x100, LAYOUT_HIDE_NAVIGATION
    // 0x200, LAYOUT_FULLSCREEN 0x400, IMMERSIVE_STICKY 0x1000.
    const FLAGS: i32 = 0x2 | 0x4 | 0x100 | 0x200 | 0x400 | 0x1000;

    // SAFETY: both pointers belong to `app` and are valid for its
    // lifetime; `activity_as_ptr` is documented as an unowned JNI
    // global reference (never wrap it in a deleting reference).
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let activity = app.activity_as_ptr() as jni::sys::jobject;

    let result = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        // SAFETY: global reference owned by `app`; it outlives this call.
        let activity = unsafe { JObject::from_raw(env, activity) };
        let window = env
            .call_method(
                &activity,
                jni_str!("getWindow"),
                jni_sig!("()Landroid/view/Window;"),
                &[],
            )?
            .l()?;
        let decor = env
            .call_method(
                &window,
                jni_str!("getDecorView"),
                jni_sig!("()Landroid/view/View;"),
                &[],
            )?
            .l()?;
        env.call_method(
            &decor,
            jni_str!("setSystemUiVisibility"),
            jni_sig!("(I)V"),
            &[JValue::Int(FLAGS)],
        )?;
        Ok(())
    });

    match result {
        Ok(()) => log::info!("immersive: system bars hidden (flags {FLAGS:#06x})"),
        Err(e) => log::warn!("immersive: unable to hide the system bars ({e})"),
    }
}

/// The NativeActivity entry point.
#[no_mangle]
pub fn android_main(app: AndroidApp) {
    init_logging(&app);
    apply_immersive(&app);
    log::info!("prototype-rs native activity starting (loader-style, no bundled assets)");

    let folder = crate::asset_folder::default_folder();
    // Pre-loop scan only for immediate logcat visibility; the App gets
    // the result handed over (no double scan) and re-scans on every
    // resume from here on.
    let state = scan_or_setup(&folder);
    log::info!("asset folder: {}", folder.display());
    match &state {
        AppState::Ready(set) => log::info!("ready: {}", game_files::missing_summary(set)),
        AppState::Setup { last_error, .. } => log::warn!(
            "setup: waiting for game files{}",
            last_error
                .as_deref()
                .map(|e| format!(" ({e})"))
                .unwrap_or_default()
        ),
    }

    let mut app_h = App::with_state(folder.clone(), state);
    let event_loop: EventLoop<()> = EventLoop::with_user_event()
        .with_android_app(app)
        .build()
        .expect("winit event loop");
    if let Err(e) = event_loop.run_app(&mut app_h) {
        log::error!("event loop terminated with error: {e}");
    }
    log::info!("prototype-rs native activity finished");
}

