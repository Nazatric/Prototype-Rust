//! audio_track — P1-15: the ANDROID audio DEVICE edge.
//!
//! # The gap this closes
//!
//! Every audible path in the engine already existed: the front-end
//! attract bed (`fe_music` → `e02m02_ambient`, block 66/68), the UI SFX
//! (`ui_fe_*`, this block), the gameplay one-shots — all of them spawn
//! mixer voices and the per-frame [`prototype_engine::audio_out::AudioOut`]
//! tick mixes them into the ring at the 48 kHz session rate.  But the
//! ring had no consumer on Android: `GameplayAudioEdge` (the CPAL edge)
//! lives behind the `audio-cpal` feature, whose Oboe backend needs a
//! CMake build of the vendored Oboe sources — not available in this
//! on-device toolchain — so the APK shipped without it and the phone
//! stayed silent (`audio stage: tick … 0 voice(s)` was the only trace).
//!
//! This module is the Android half of the same dataflow shape
//! ([`prototype_audio::cpal_out`] docs): the game thread mixes into an
//! `Arc<Mutex<RingSink>>`, a dedicated drain thread pulls interleaved
//! i16 out of that ring and pushes them into a framework `AudioTrack`
//! opened on `STREAM_MUSIC` at [`SESSION_RATE_HZ`].  `AudioTrack.write`
//! blocks while its internal buffer is full, which paces the drain
//! thread exactly like a device callback would — no busy loop, no
//! resampling, one buffer, one writer, one reader.
//!
//! # Android integration
//!
//! * **Audio focus** — `AudioManager.requestAudioFocus(null,
//!   STREAM_MUSIC, AUDIOFOCUS_GAIN)` is requested at open and
//!   abandoned at teardown.  The change-callback listener is `null`
//!   (a Java object would need a class in the APK); focus LOSS is
//!   therefore swallowed rather than pausing the mix — an honest,
//!   documented gap until the listener class exists.
//! * **Lifecycle** — [`AudioTrackEdge::pause`] / [`resume`] map to
//!   `AudioTrack.pause()` / `play()`; the winit `suspended` /
//!   `resumed` arms drive them so a backgrounded game stops holding
//!   the audio device.
//! * **Failure policy** — a device-less host, a refused focus request
//!   or a missing class logs once and the game keeps ticking silent.
//!   The menu never depends on audio.
//!
//! # Evidence
//!
//! * PROVEN: the ring/callback dataflow shape (the block-55 CPAL edge
//!   and the four RTTI-named originals); the 48 kHz stereo session
//!   format ([`SESSION_RATE_HZ`], the mixer's fixed output).
//! * DESIGN: the framework `AudioTrack` route (the engine's real PC
//!   backends are XAudio2/DirectSound; Android is a port target, so
//!   `STREAM_MUSIC` + `MODE_STREAM` is our stand-in), the 1024-frame
//!   chunk, and the buffer size policy (framework minimum × 2, at
//!   least four chunks).

#![cfg(all(target_os = "android", feature = "android-activity"))]
// FFI with the Android framework cannot be expressed in safe Rust;
// this module is the audio counterpart of `activity.rs`'s documented
// exception to the crate's `deny(unsafe_code)`.
#![allow(unsafe_code)]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use android_activity::AndroidApp;
use jni::objects::{Global, JObject};
use jni::{jni_sig, jni_str, JValue, JavaVM};
use prototype_audio::sink::RingSink;
use prototype_engine::gameplay_sounds::SESSION_RATE_HZ;

/// `android.media.AudioManager.STREAM_MUSIC`.
const STREAM_MUSIC: i32 = 3;
/// `AudioFormat.CHANNEL_OUT_STEREO`.
const CHANNEL_OUT_STEREO: i32 = 0x0c;
/// `AudioFormat.ENCODING_PCM_16BIT`.
const ENCODING_PCM_16BIT: i32 = 2;
/// `AudioTrack.MODE_STREAM`.
const MODE_STREAM: i32 = 1;
/// `AudioManager.AUDIOFOCUS_GAIN`.
const AUDIOFOCUS_GAIN: i32 = 1;
/// Frames per `AudioTrack.write` — ~21 ms at 48 kHz, small enough that
/// a pause/resume or a mid-frame shutdown is never audible late.
const CHUNK_FRAMES: usize = 1024;
/// Output channels the session mix produces (stereo).
const OUT_CHANNELS: usize = 2;

/// The live Android audio device: one framework `AudioTrack`, one
/// drain thread, one shared ring.  Dropping it stops and releases the
/// track (the phone goes quiet).
pub struct AudioTrackEdge {
    /// The JVM handle the drain thread attaches to (unowned: the
    /// runtime owns it for the process lifetime).
    vm: JavaVM,
    /// The `AudioTrack` instance (global ref — the drain thread uses it).
    track: Arc<Global<JObject<'static>>>,
    /// The `AudioManager` used for audio focus (global ref).
    focus: Arc<Global<JObject<'static>>>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    writes: Arc<AtomicU64>,
    underruns: Arc<AtomicU64>,
    errors: Arc<AtomicU64>,
    thread: Option<std::thread::JoinHandle<()>>,
    rate: u32,
    channels: u32,
}

impl AudioTrackEdge {
    /// Open the framework output and start draining `ring`.
    ///
    /// `Err(String)` (never a panic) when the JVM cannot be attached,
    /// the class is missing, the constructor/write setup fails or the
    /// stream cannot start.  The caller logs once and continues
    /// silent.
    pub fn open(app: &AndroidApp, ring: Arc<Mutex<RingSink>>) -> Result<Self, String> {
        // SAFETY: both pointers belong to `app` and outlive this call;
        // `activity_as_ptr` is an unowned global reference (never wrap
        // it in a deleting reference).
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
        let activity = app.activity_as_ptr() as jni::sys::jobject;

        let opened = vm
            .attach_current_thread(
                |env| -> jni::errors::Result<(Global<JObject<'static>>, Global<JObject<'static>>)> {
                    let class = env.find_class(jni_str!("android/media/AudioTrack"))?;
                    // The framework's own minimum keeps the track from
                    // underrunning before the first chunk lands.
                    let min_bytes = env
                        .call_static_method(
                            &class,
                            jni_str!("getMinBufferSize"),
                            jni_sig!("(III)I"),
                            &[
                                JValue::Int(SESSION_RATE_HZ as i32),
                                JValue::Int(CHANNEL_OUT_STEREO),
                                JValue::Int(ENCODING_PCM_16BIT),
                            ],
                        )?
                        .i()?;
                    let chunk_bytes = (CHUNK_FRAMES * OUT_CHANNELS * 2) as i32;
                    let buffer_bytes = if min_bytes > 0 {
                        (min_bytes * 2).max(chunk_bytes * 4)
                    } else {
                        chunk_bytes * 8
                    };
                    let track = env.new_object(
                        &class,
                        jni_sig!("(IIIIII)V"),
                        &[
                            JValue::Int(STREAM_MUSIC),
                            JValue::Int(SESSION_RATE_HZ as i32),
                            JValue::Int(CHANNEL_OUT_STEREO),
                            JValue::Int(ENCODING_PCM_16BIT),
                            JValue::Int(buffer_bytes),
                            JValue::Int(MODE_STREAM),
                        ],
                    )?;

                    // Audio focus (non-fatal: a refused request still
                    // leaves a working stream).
                    // SAFETY: the activity pointer is a global reference
                    // owned by `app`, valid for this call.
                    let activity = unsafe { JObject::from_raw(env, activity) };
                    let service = env.new_string("audio")?;
                    let manager = env
                        .call_method(
                            &activity,
                            jni_str!("getSystemService"),
                            jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                            &[JValue::Object(service.as_ref())],
                        )?
                        .l()?;
                    let null = JObject::null();
                    match env.call_method(
                        &manager,
                        jni_str!("requestAudioFocus"),
                        jni_sig!("(Landroid/media/AudioManager$OnAudioFocusChangeListener;II)I"),
                        &[
                            JValue::Object(&null),
                            JValue::Int(STREAM_MUSIC),
                            JValue::Int(AUDIOFOCUS_GAIN),
                        ],
                    ) {
                        Ok(result) => log::info!(
                            "ui audio: audio focus -> {} (1 = granted)",
                            result.i().unwrap_or(-1)
                        ),
                        Err(e) => log::warn!("ui audio: audio focus request refused ({e})"),
                    }

                    env.call_method(&track, jni_str!("play"), jni_sig!("()V"), &[])?;
                    let track_ref = env.new_global_ref(&track)?;
                    let manager_ref = env.new_global_ref(&manager)?;
                    Ok((track_ref, manager_ref))
                },
            )
            .map_err(|e| format!("AudioTrack open failed: {e}"))?;

        let (track, focus) = opened;
        let track = Arc::new(track);
        let focus = Arc::new(focus);
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let writes = Arc::new(AtomicU64::new(0));
        let underruns = Arc::new(AtomicU64::new(0));
        let errors = Arc::new(AtomicU64::new(0));

        // The drain thread attaches ITSELF: JNI environments are
        // thread-local, and the track global is valid on any thread.
        let vm2 = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
        let track2 = Arc::clone(&track);
        let (stop2, paused2) = (Arc::clone(&stop), Arc::clone(&paused));
        let (writes2, underruns2, errors2) = (
            Arc::clone(&writes),
            Arc::clone(&underruns),
            Arc::clone(&errors),
        );
        let thread = std::thread::Builder::new()
            .name("prototype-audio".into())
            .spawn(move || {
                let mut buf = vec![0i16; CHUNK_FRAMES * OUT_CHANNELS];
                let track_obj: &JObject<'static> = &track2;
                let result = vm2.attach_current_thread(|env| -> jni::errors::Result<()> {
                    let array = env.new_short_array(buf.len())?;
                    while !stop2.load(Ordering::Relaxed) {
                        if paused2.load(Ordering::Relaxed) {
                            std::thread::sleep(Duration::from_millis(10));
                            continue;
                        }
                        let silent = {
                            let mut ring = ring
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner());
                            let was_empty = ring.buffered() == 0;
                            ring.read_into(&mut buf);
                            was_empty
                        };
                        if silent {
                            underruns2.fetch_add(1, Ordering::Relaxed);
                        }
                        array.set_region(env, 0, &buf)?;
                        // Blocking write: paces this loop at the
                        // device's consumption rate.
                        let written = env
                            .call_method(
                                track_obj,
                                jni_str!("write"),
                                jni_sig!("([SII)I"),
                                &[
                                    JValue::Object(array.as_ref()),
                                    JValue::Int(0),
                                    JValue::Int(buf.len() as i32),
                                ],
                            )?
                            .i()?;
                        if written <= 0 {
                            errors2.fetch_add(1, Ordering::Relaxed);
                            std::thread::sleep(Duration::from_millis(5));
                        } else {
                            writes2.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    Ok(())
                });
                if let Err(e) = result {
                    log::warn!("ui audio: drain thread ended ({e})");
                }
            })
            .map_err(|e| format!("AudioTrack drain thread: {e}"))?;

        log::info!(
            "ui audio: AudioTrack open — {SESSION_RATE_HZ} Hz × {OUT_CHANNELS} ch, \
             STREAM_MUSIC stream mode, {CHUNK_FRAMES}-frame writes"
        );
        Ok(Self {
            vm,
            track,
            focus,
            stop,
            paused,
            writes,
            underruns,
            errors,
            thread: Some(thread),
            rate: SESSION_RATE_HZ,
            channels: OUT_CHANNELS as u32,
        })
    }

    /// The device format the track was opened with.
    pub fn config(&self) -> (u32, u32) {
        (self.rate, self.channels)
    }

    /// `AudioTrack.write` calls completed.
    pub fn device_writes(&self) -> u64 {
        self.writes.load(Ordering::Relaxed)
    }

    /// Writes that found the ring empty (the mix is behind).
    pub fn device_underruns(&self) -> u64 {
        self.underruns.load(Ordering::Relaxed)
    }

    /// Writes the framework refused.
    pub fn device_errors(&self) -> u64 {
        self.errors.load(Ordering::Relaxed)
    }

    /// Stop feeding the device (activity suspended / backgrounded).
    pub fn pause(&self) {
        self.paused.store(true, Ordering::Relaxed);
        let track: &JObject<'static> = &self.track;
        let _ = self
            .vm
            .attach_current_thread(|env| -> jni::errors::Result<()> {
                env.call_method(track, jni_str!("pause"), jni_sig!("()V"), &[])?;
                Ok(())
            });
        log::info!("ui audio: AudioTrack paused (activity suspended)");
    }

    /// Resume feeding the device (activity resumed / foreground).
    pub fn resume(&self) {
        self.paused.store(false, Ordering::Relaxed);
        let track: &JObject<'static> = &self.track;
        let _ = self
            .vm
            .attach_current_thread(|env| -> jni::errors::Result<()> {
                env.call_method(track, jni_str!("play"), jni_sig!("()V"), &[])?;
                Ok(())
            });
        log::info!("ui audio: AudioTrack resumed");
    }
}

impl Drop for AudioTrackEdge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Stop first so a write blocked on a full buffer returns, then
        // wait for the drain thread before releasing the track.
        let track: &JObject<'static> = &self.track;
        let _ = self
            .vm
            .attach_current_thread(|env| -> jni::errors::Result<()> {
                let _ = env.call_method(track, jni_str!("pause"), jni_sig!("()V"), &[]);
                let _ = env.call_method(track, jni_str!("flush"), jni_sig!("()V"), &[]);
                let _ = env.call_method(track, jni_str!("stop"), jni_sig!("()V"), &[]);
                Ok(())
            });
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let focus: &JObject<'static> = &self.focus;
        let _ = self
            .vm
            .attach_current_thread(|env| -> jni::errors::Result<()> {
                let null = JObject::null();
                let _ = env.call_method(
                    focus,
                    jni_str!("abandonAudioFocus"),
                    jni_sig!("(Landroid/media/AudioManager$OnAudioFocusChangeListener;)I"),
                    &[JValue::Object(&null)],
                );
                let _ = env.call_method(track, jni_str!("release"), jni_sig!("()V"), &[]);
                Ok(())
            });
        log::info!(
            "ui audio: AudioTrack released after {} write(s) ({} underrun(s), {} error(s))",
            self.device_writes(),
            self.device_underruns(),
            self.device_errors(),
        );
    }
}
