//! Retail boot/startup sequence state machine (P1-33).
//!
//! Decoded from the shipped `protolegalscreen.gfx` / `protostart.gfx`
//! AVM1 and `prototypeenginef.dll` (`FrontEndState::Update`,
//! `AS_AutoForward`):
//!
//! 1. `protolegalscreen.gfx` plays its typewriter legal notice and calls
//!    `fe_BootUpIsDone` at root frame 271.
//! 2. The boot logos Bink movie (`movies\activisionRadicalLogos.bik`)
//!    plays over the front-end; any controller accept skips it.
//! 3. `AS_AutoForward("START")` enters `protostart.gfx` (root frame 16
//!    stop, `mcTextIntro` looping 20..129).  After 30 s idle the attract
//!    movie (`movies\attract.bik`) plays; its completion/skip returns to
//!    the start screen with the timer reset.
//! 4. Confirming the start screen plays the root `Darken` timeline
//!    (frames 17..32) while `mcAutosave` plays its `INTRO` (1..17); the
//!    `$NEXT` hint appears at `STAGE_AUTOSAVE_WARNING_COMPLETE`.
//! 5. Confirming the autosave warning hides the hint and plays
//!    `mcAutosave` `outro` (18..29); its completion calls `ExitScreen` ->
//!    root `Outro` (33..38) -> `GotoNextScreen` (`PushScreen(PROTO_MAINMENU)`).
//!
//! The module is pure state/timing: the app owns the Bink players, the GPU
//! upload and the GFx screen painting.
//!
//! [EVIDENCE: `art.rcf` `art\hud\protolegalscreen.gfx` raw timeline —
//! root f0 `Initialize01`, f1 `Initialize02`, f59 `Initialize03`,
//! f73 `Initialize04` (`$LEGALTEXTRADICAL_WIN32`, `mcText._y -= 18`,
//! `mcTypeWriter.Start(..., 1, 20, 0.0, OnTypingComplete)`), f153 stop,
//! f254 `mOutroStarted=true`, f270 `mcFrame.gotoAndPlay('DATA_OUTRO')`,
//! f271 `GotoNextScreen(); stop()`]
//! [EVIDENCE: `art.rcf` `art\hud\protostart.gfx` raw timeline — root f0
//! defines functions + `Initialize01`, f1 `Initialize02`, f3 label `Intro`
//! + `OnIntro()`, f16 `stop()`, f17 label `Darken`, f32
//! `DarkenComplete(); stop()`, f33 label `Outro` + `OnOutro()`, f38
//! `GotoNextScreen(); stop()`, f39 label `PS3_Darken`, f54
//! `PS3DarkenComplete(); stop()`]
//! [EVIDENCE: `art.rcf` `art\hud\protostart.gfx` sprite#50 `mcAutosave` —
//! f0 stop, f1 label `intro`, f17 `_parent.AutoSaveIntroCompleteCallback();
//! stop`, f18 label `outro`, f29 `_parent.AutoSaveOutroCompleteCallback();
//! stop`]
//! [EVIDENCE: `art.rcf` `art\hud\protostart.gfx` sprite#6 `mcTextIntro` —
//! f24 label `Unhighlight`, f129 `gotoAndPlay(20)`, f130
//! `stop`+label `Highlight`]
//! [EVIDENCE: `protostart.gfx` `OnUpdate(data)` — `mElapsedTime +=
//! Number(data)` while `mStage == STAGE_ATTRACT`? (stage is actually the
//! start stage, name decoded from pool), when `mElapsedTime > 30`
//! (`DELAY_FOR_ATTARCT`) calls `StartAttractMovie` -> `fe_PlayAttractMovie`]
//! [EVIDENCE: `protostart.gfx` `DisplayAutoSave` sets `mcAutosave._visible
//! = true`, `txtTitle.text = "$WARNING"`, `txtMessage.text =
//! "$AutoSaveWarningWin32"` (Win32), `mcAutosave.gotoAndPlay("INTRO")`;
//! `HideAutoSave` hides `mcNextHint` and calls
//! `mcAutosave.gotoAndPlay("outro")`; `LoadProfile` Win32 path plays
//! `PROTO_PUSHBUTTON_PROMPT`, calls `mcNextHint.Initialize(...,
//! "$BJU_SYMBOL", "$NEXT", 5, mcNextHint)` and sets
//! `STAGE_AUTOSAVE_WARNING_COMPLETE`]
//! [EVIDENCE: `re/arefaris/src/code/proto/frontendstate.cpp`
//! `PlayAmbientMovie`/`StopAmbientMovie`/`PlayAttractMovie`]

/// Root frame rate of `protolegalscreen.gfx` (60 fps).
pub const LEGAL_FPS: f32 = 60.0;
/// Root frame where `Initialize04` starts the typewriter (`mUpdateInterval`
/// 1 at 60 fps = one character per rendered frame).
pub const LEGAL_TYPE_START_FRAME: usize = 73;
/// Root frame that stops the legal timeline (`f153 stop`).
pub const LEGAL_STOP_FRAME: usize = 153;
/// Last root frame of the legal outro (`f271 GotoNextScreen(); stop()`).
pub const LEGAL_LAST_FRAME: usize = 271;
/// Frames between typing completion and `fe_BootUpIsDone` (f254
/// `mOutroStarted=true` .. f271 `GotoNextScreen`; 118 = 271 - 153).
pub const LEGAL_OUTRO_DELAY_FRAMES: usize = 118;
/// Frame rate of `protostart.gfx` (64 fps).
pub const START_FPS: f32 = 64.0;
/// Root frame `protostart.gfx` stops on (`f16 stop()`, held while
/// `mcTextIntro` loops).
pub const START_ROOT_STOP_FRAME: usize = 16;
/// Idle seconds before `StartAttractMovie` (`DELAY_FOR_ATTARCT = 30`).
pub const ATTRACT_DELAY_SECONDS: f32 = 30.0;

/// One stage of the retail boot/startup sequence, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootStage {
    /// `protolegalscreen.gfx` typewriter legal notice (60 fps).
    Legal,
    /// `movies\activisionRadicalLogos.bik` full-screen Bink sting.
    Logos,
    /// `protostart.gfx` root frames 0..16 then holding f16 with the
    /// `mcTextIntro` child looping 20..129; waits 30 s for attract mode.
    StartIntro,
    /// `movies\attract.bik` full-screen attract movie.
    Attract,
    /// Root `Darken` (17..32) and `mcAutosave` `INTRO` (1..17).
    AutosaveIntro,
    /// Autosave warning card holds on frame 17 with the `$NEXT` hint shown.
    AutosaveWait,
    /// `mcAutosave` `outro` (18..29) after the player accepts the warning.
    AutosaveOutro,
    /// Root `Outro` (33..38) invoking `OnOutro` then `GotoNextScreen`.
    Outro,
    /// `GotoNextScreen` has pushed `PROTO_MAINMENU`; the app swaps to the
    /// shipped main menu on this frame's post-render tail.
    Done,
}

/// Full-screen Bink movie a boot stage requests from the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootMovieKind {
    /// `movies\activisionRadicalLogos.bik`.
    Logos,
    /// `movies\attract.bik`.
    Attract,
}

impl BootMovieKind {
    /// Archive member base name for [`crate::movie::find_movie_by_name`].
    ///
    /// [EVIDENCE: `prototypeenginef.dll` strings `activisionRadicalLogos.bik`
    /// @ `0xe18b93` and `attract.bik` @ `0xe18b7b`; `FrontEndState::Update`
    /// @ `0x104dd530`]
    pub fn movie_name(self) -> &'static str {
        match self {
            BootMovieKind::Logos => "activisionRadicalLogos",
            BootMovieKind::Attract => "attract",
        }
    }
}

impl BootMovieKind {
    /// Whether the movie is the boot logo sting (`Some(LOGOS_MOVIE_HASH)`
    /// preference is applied by `find_boot_movie`, the name lookup here
    /// resolves `movies\activisionRadicalLogos.bik` directly).
    pub fn is_logos(self) -> bool {
        matches!(self, BootMovieKind::Logos)
    }
}

/// Per-frame paint recipe for `protolegalscreen.gfx`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegalPaint {
    /// Root timeline frame (`0..=271`).
    pub root_frame: usize,
    /// Characters of the legal notice typed so far (`0..=legal_chars`).
    pub typed_chars: usize,
}

/// Per-frame paint recipe for `protostart.gfx`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartPaint {
    /// Root timeline frame (`0..=38`).
    pub root_frame: usize,
    /// `mcTextIntro` child sprite frame (authored 0.., looping 20..129
    /// once past frame 129).
    pub intro_child_frame: u16,
    /// Whether `mcAutosave` is visible (`Initialize01` starts with it
    /// hidden; `DisplayAutoSave` shows it).
    pub show_autosave: bool,
    /// Forced `mcAutosave` sprite frame (`1..=17` intro, `18..=29`
    /// outro).
    pub autosave_frame: u16,
    /// Whether `mcNextHint` (`$NEXT`) is visible
    /// (`STAGE_AUTOSAVE_WARNING_COMPLETE`).
    pub show_hint: bool,
}

/// Pure boot sequence timing/state.
#[derive(Debug, Clone)]
pub struct BootSequence {
    stage: BootStage,
    elapsed: f32,
    legal_chars: usize,
}

impl BootSequence {
    /// Start at the legal screen.  `legal_chars` is the character count of
    /// the Win32 legal notice (`LEGALTEXTRADICAL_WIN32`: 253).
    pub fn new(legal_chars: usize) -> Self {
        Self {
            stage: BootStage::Legal,
            elapsed: 0.0,
            legal_chars,
        }
    }

    /// Current stage.
    pub fn stage(&self) -> BootStage {
        self.stage
    }

    /// Seconds spent in the current stage.
    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    /// Length of the typed legal notice in characters.
    pub fn legal_chars(&self) -> usize {
        self.legal_chars
    }

    fn enter(&mut self, stage: BootStage) {
        self.stage = stage;
        self.elapsed = 0.0;
    }

    /// Advance the active stage by `dt` seconds.  Returns the new stage.
    ///
    /// [EVIDENCE: for the legal timing formula see the module docs:
    /// `complete_frame = 73 + len`, root frame `e < 153 ? e :
    /// e < complete ? 153 : min(154 + (e - complete), 271)`; total Win32
    /// `73 + 253 + 118 = 444` frames @ 60 fps = 7.4 s, non-Win32
    /// `73 + 153 + 118 = 344` frames = 5.73 s]
    pub fn update(&mut self, dt: f32) -> BootStage {
        if dt.is_finite() && dt > 0.0 {
            self.elapsed += dt;
        }
        match self.stage {
            BootStage::Legal => {
                if self.legal_frame() >= self.legal_complete_frame() + LEGAL_OUTRO_DELAY_FRAMES {
                    self.enter(BootStage::Logos);
                }
            }
            BootStage::StartIntro => {
                if self.elapsed > ATTRACT_DELAY_SECONDS {
                    self.enter(BootStage::Attract);
                }
            }
            BootStage::AutosaveIntro => {
                // mcAutosave INTRO: f1 shows immediately, f17 completes.
                if self.stage_frames() >= 16 {
                    self.enter(BootStage::AutosaveWait);
                }
            }
            BootStage::AutosaveOutro => {
                // mcAutosave outro: f18..f29 -> frame 29 reached at +11.
                if self.stage_frames() >= 11 {
                    self.enter(BootStage::Outro);
                }
            }
            BootStage::Outro => {
                // Root f33..f38: GotoNextScreen fires on frame 38.
                if self.stage_frames() >= 5 {
                    self.enter(BootStage::Done);
                }
            }
            BootStage::Logos
            | BootStage::Attract
            | BootStage::AutosaveWait
            | BootStage::Done => {}
        }
        self.stage
    }

    /// Apply a player accept / skip input.  Returns true when the input
    /// changed the stage.
    ///
    /// * Legal: port convenience skip to the logos (retail's
    ///   `protolegalscreen.OnInput` only forwards to
    ///   `managers.focus.HandleDefaultInputs` and cannot skip the legal
    ///   screen; marked as a documented port convenience).
    /// * Logos / Attract: skip the movie and move to the start screen.
    /// * StartIntro: confirm -> autosave warning timeline.
    /// * AutosaveWait: confirm (only once the hint is visible) ->
    ///   autosave outro.
    /// * AutosaveIntro / AutosaveOutro / Outro / Done: ignored.
    ///
    /// [EVIDENCE: `protostart.gfx` `OnInput` — STAGE_ATTRACT accept loop;
    /// `STAGE_AUTOSAVE_WARNING_COMPLETE` `if mcNextHint._visible &&
    /// sID=="A" -> HideAutoSave()`; `HideAutoSave` hides the hint and
    /// plays `mcAutosave` outro; `AutoSaveOutroCompleteCallback` ->
    /// `ExitScreen` -> root `Outro`]
    pub fn confirm(&mut self) -> bool {
        match self.stage {
            BootStage::Legal => {
                self.enter(BootStage::Logos);
                true
            }
            BootStage::Logos => {
                self.enter(BootStage::StartIntro);
                true
            }
            BootStage::StartIntro => {
                self.enter(BootStage::AutosaveIntro);
                true
            }
            BootStage::Attract => {
                self.enter(BootStage::StartIntro);
                true
            }
            BootStage::AutosaveWait => {
                self.enter(BootStage::AutosaveOutro);
                true
            }
            BootStage::AutosaveIntro
            | BootStage::AutosaveOutro
            | BootStage::Outro
            | BootStage::Done => false,
        }
    }

    /// Natural end of the stage's Bink movie (or a failed open, so the
    /// boot never traps on black).  Returns true when the stage moved.
    ///
    /// [EVIDENCE: `FrontEndState::Update` @ `0x104dd530` — when
    /// `!IsMoviePlaying()` after the logos: `started=1`,
    /// `AS_AutoForward("START")`; attract completion emits `PFE
    /// AttractMode Complete`, unducks and calls `fe_PlayAmbientMovie(1)`]
    pub fn movie_finished(&mut self) -> bool {
        match self.stage {
            BootStage::Logos | BootStage::Attract => {
                self.enter(BootStage::StartIntro);
                true
            }
            _ => false,
        }
    }

    /// Legal timeline root frame at the current elapsed time.
    fn legal_frame(&self) -> usize {
        (self.elapsed * LEGAL_FPS).floor().max(0.0) as usize
    }

    /// Root frame where typing the notice finishes (`73 + len`).
    pub fn legal_complete_frame(&self) -> usize {
        LEGAL_TYPE_START_FRAME + self.legal_chars
    }

    /// Root frame and typed-character count for the legal screen.
    ///
    /// [EVIDENCE: `protolegalscreen.gfx` root timeline — f73 adds `mcText`
    /// + starts `mcTypeWriter`, f153 stop, f254 `mOutroStarted=true`,
    /// f270 outro, f271 `GotoNextScreen`; `prototypewriter.Update` —
    /// one character per interval frame at 1/60 s, then `mCallback()`]
    pub fn legal_paint(&self) -> LegalPaint {
        let e = self.legal_frame();
        let complete = self.legal_complete_frame();
        let root_frame = if e < LEGAL_STOP_FRAME {
            e
        } else if e < complete {
            LEGAL_STOP_FRAME
        } else {
            (LEGAL_STOP_FRAME + 1 + (e - complete)).min(LEGAL_LAST_FRAME)
        };
        let typed_chars = if e >= LEGAL_TYPE_START_FRAME {
            (e - LEGAL_TYPE_START_FRAME).min(self.legal_chars)
        } else {
            0
        };
        LegalPaint {
            root_frame,
            typed_chars,
        }
    }

    fn stage_frames(&self) -> usize {
        (self.elapsed * START_FPS).floor().max(0.0) as usize
    }

    /// `mcTextIntro` child sprite frame: plays 0.. naturally then loops
    /// 20..129 (`f129 gotoAndPlay(20)`).
    ///
    /// [EVIDENCE: `protostart.gfx` sprite#6 `mcTextIntro` raw timeline —
    /// f129 `gotoAndPlay(20)`, f130 `stop` + label `Highlight`]
    pub fn intro_child_frame(&self) -> u16 {
        let f = self.stage_frames();
        if f < 130 {
            f as u16
        } else {
            (20 + (f - 130) % 110) as u16
        }
    }

    /// Whether the stage uses the `protostart.gfx` screen.
    pub fn paints_start_screen(&self) -> bool {
        !matches!(
            self.stage,
            BootStage::Legal | BootStage::Logos | BootStage::Attract
        )
    }

    /// Paint recipe for `protostart.gfx`; `None` while the legal/logos/
    /// attract movies own the screen.
    pub fn start_paint(&self) -> Option<StartPaint> {
        let frames = self.stage_frames();
        let child = self.intro_child_frame();
        match self.stage {
            BootStage::StartIntro => Some(StartPaint {
                root_frame: frames.min(START_ROOT_STOP_FRAME),
                intro_child_frame: child,
                show_autosave: false,
                autosave_frame: 0,
                show_hint: false,
            }),
            BootStage::AutosaveIntro => Some(StartPaint {
                root_frame: (17 + frames).min(32),
                intro_child_frame: child,
                show_autosave: true,
                autosave_frame: (1 + frames).min(17) as u16,
                show_hint: false,
            }),
            BootStage::AutosaveWait => Some(StartPaint {
                root_frame: 32,
                intro_child_frame: child,
                show_autosave: true,
                autosave_frame: 17,
                show_hint: true,
            }),
            BootStage::AutosaveOutro => Some(StartPaint {
                root_frame: 32,
                intro_child_frame: child,
                show_autosave: true,
                autosave_frame: (18 + frames).min(29) as u16,
                show_hint: false,
            }),
            BootStage::Outro => Some(StartPaint {
                root_frame: (33 + frames).min(38),
                intro_child_frame: child,
                show_autosave: true,
                autosave_frame: 29,
                show_hint: false,
            }),
            BootStage::Done => Some(StartPaint {
                root_frame: 38,
                intro_child_frame: 0,
                show_autosave: true,
                autosave_frame: 29,
                show_hint: false,
            }),
            BootStage::Legal | BootStage::Logos | BootStage::Attract => None,
        }
    }

    /// Bink movie this stage needs the app to play, if any.
    pub fn wants_movie(&self) -> Option<BootMovieKind> {
        match self.stage {
            BootStage::Logos => Some(BootMovieKind::Logos),
            BootStage::Attract => Some(BootMovieKind::Attract),
            _ => None,
        }
    }

    /// Whether the ambient bed should be playing behind the start/autosave
    /// screens.
    ///
    /// [EVIDENCE: `protostart.gfx` `Initialize01` calls
    /// `fe_StopAmbientMovie`; `Initialize02` ends with
    /// `fe_PlayAmbientMovie(true)`; `StartAttractMovie` stops the ambient
    /// while `attract.bik` plays; `OnAttractModeEvent('Complete')` calls
    /// `fe_PlayAmbientMovie(true)` again; `OnExit` calls
    /// `fe_StopAmbientMovie`]
    pub fn ambient_playing(&self) -> bool {
        matches!(
            self.stage,
            BootStage::StartIntro
                | BootStage::AutosaveIntro
                | BootStage::AutosaveWait
                | BootStage::AutosaveOutro
                | BootStage::Outro
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn advance_seconds(seq: &mut BootSequence, seconds: f32, step: f32) {
        let mut left = seconds;
        while left > 0.0 {
            let dt = left.min(step);
            seq.update(dt);
            left -= dt;
        }
    }

    #[test]
    fn legal_timing_matches_the_decoded_formula() {
        // Win32 notice: 253 characters, 73 + 253 + 118 = 444 frames.
        let mut seq = BootSequence::new(253);
        assert_eq!(seq.stage(), BootStage::Legal);
        for frame in 0..444usize {
            // Sample mid-frame so floor(seconds*60) == frame.
            seq.elapsed = (frame as f32 + 0.5) / LEGAL_FPS;
            let p = seq.legal_paint();
            let complete = 73 + 253;
            let want_root = if frame < 153 {
                frame
            } else if frame < complete {
                153
            } else {
                (154 + (frame - complete)).min(271)
            };
            assert_eq!(p.root_frame, want_root, "root at frame {frame}");
            let want_typed = frame.saturating_sub(73).min(253);
            assert_eq!(p.typed_chars, want_typed, "typed at frame {frame}");
            assert_eq!(seq.stage(), BootStage::Legal, "before update at {frame}");
            seq.update(0.0);
        }
        // 444th frame elapses -> Logos.
        seq.elapsed = 444.4 / LEGAL_FPS;
        seq.update(0.0);
        assert_eq!(seq.stage(), BootStage::Logos);

        // Non-Win32 notice: 153 characters, 73 + 153 + 118 = 344 frames.
        let mut short = BootSequence::new(153);
        short.elapsed = 343.5 / LEGAL_FPS;
        short.update(0.0);
        assert_eq!(short.stage(), BootStage::Legal);
        short.elapsed = 344.2 / LEGAL_FPS;
        short.update(0.0);
        assert_eq!(short.stage(), BootStage::Logos);
    }

    #[test]
    fn skip_transitions_reach_main_menu() {
        let mut seq = BootSequence::new(253);
        // Legal -> Logos (port convenience skip).
        assert!(seq.confirm());
        assert_eq!(seq.stage(), BootStage::Logos);
        assert_eq!(seq.wants_movie(), Some(BootMovieKind::Logos));
        assert!(!seq.ambient_playing());
        // Logos skip -> start screen.
        assert!(seq.confirm());
        assert_eq!(seq.stage(), BootStage::StartIntro);
        assert_eq!(seq.wants_movie(), None);
        assert!(seq.ambient_playing());
        let p = seq.start_paint().expect("start paint");
        assert_eq!(p.root_frame, 0);
        assert!(!p.show_autosave && !p.show_hint);
        // Confirm -> autosave intro; input ignored while it plays.
        assert!(seq.confirm());
        assert_eq!(seq.stage(), BootStage::AutosaveIntro);
        assert!(!seq.confirm());
        let p = seq.start_paint().unwrap();
        assert_eq!((p.root_frame, p.autosave_frame), (17, 1));
        assert!(p.show_autosave && !p.show_hint);
        advance_seconds(&mut seq, 16.5 / START_FPS, 1.0 / START_FPS);
        assert_eq!(seq.stage(), BootStage::AutosaveWait);
        let p = seq.start_paint().unwrap();
        assert_eq!((p.root_frame, p.autosave_frame), (32, 17));
        assert!(p.show_hint, "$NEXT hint after AutoSaveIntroCompleteCallback");
        // Confirm hides the hint and starts mcAutosave outro.
        assert!(seq.confirm());
        assert_eq!(seq.stage(), BootStage::AutosaveOutro);
        let p = seq.start_paint().unwrap();
        assert_eq!((p.root_frame, p.autosave_frame), (32, 18));
        assert!(!p.show_hint);
        // Outro completes at f29 -> root Outro f33..38 -> Done.
        advance_seconds(&mut seq, 11.5 / START_FPS, 1.0 / START_FPS);
        assert_eq!(seq.stage(), BootStage::Outro);
        let p = seq.start_paint().unwrap();
        assert_eq!(p.root_frame, 33);
        advance_seconds(&mut seq, 5.5 / START_FPS, 1.0 / START_FPS);
        assert_eq!(seq.stage(), BootStage::Done);
        assert!(!seq.confirm(), "Done ignores input; the app switches screen");
    }

    #[test]
    fn natural_autosave_timeline_reaches_done() {
        let mut seq = BootSequence::new(253);
        seq.confirm(); // Legal -> Logos
        assert!(seq.movie_finished(), "logos natural end");
        assert_eq!(seq.stage(), BootStage::StartIntro);
        assert!(seq.confirm()); // Start -> AutosaveIntro
        advance_seconds(&mut seq, 0.3, 1.0 / START_FPS);
        assert_eq!(seq.stage(), BootStage::AutosaveWait);
        assert!(seq.confirm());
        advance_seconds(&mut seq, 0.2, 1.0 / START_FPS);
        assert_eq!(seq.stage(), BootStage::Outro);
        advance_seconds(&mut seq, 0.1, 1.0 / START_FPS);
        assert_eq!(seq.stage(), BootStage::Done);
    }

    #[test]
    fn start_attract_timer_and_return() {
        let mut seq = BootSequence::new(253);
        seq.confirm(); // Legal
        assert!(seq.movie_finished()); // Logos end -> StartIntro
        assert_eq!(seq.stage(), BootStage::StartIntro);
        seq.update(29.0);
        assert_eq!(seq.stage(), BootStage::StartIntro);
        // Child timeline loops 20..129: at f=130 -> 20, f=131 -> 21, f=239 -> 129.
        seq.elapsed = 130.5 / START_FPS;
        assert_eq!(seq.intro_child_frame(), 20);
        seq.elapsed = 131.5 / START_FPS;
        assert_eq!(seq.intro_child_frame(), 21);
        seq.elapsed = 239.5 / START_FPS;
        assert_eq!(seq.intro_child_frame(), 129);
        // Root holds at frame 16 while the child loops.
        assert_eq!(seq.start_paint().unwrap().root_frame, 16);
        seq.elapsed = 29.5;
        seq.update(1.1);
        assert_eq!(seq.stage(), BootStage::Attract);
        assert_eq!(seq.wants_movie(), Some(BootMovieKind::Attract));
        assert!(!seq.ambient_playing(), "attract stops the ambient bed");
        // Skip/complete returns to StartIntro with the timer reset.
        assert!(seq.movie_finished() || seq.confirm());
        assert_eq!(seq.stage(), BootStage::StartIntro);
        assert_eq!(seq.elapsed(), 0.0);
        assert!(seq.ambient_playing());
        // And confirm still works after attract.
        assert!(seq.confirm());
        assert_eq!(seq.stage(), BootStage::AutosaveIntro);
    }

    #[test]
    fn attract_skip_also_returns_to_start() {
        let mut seq = BootSequence::new(253);
        seq.confirm(); // Legal -> Logos
        assert_eq!(seq.stage(), BootStage::Logos);
        assert!(seq.movie_finished());
        seq.update(30.5);
        assert_eq!(seq.stage(), BootStage::Attract);
        assert!(seq.confirm());
        assert_eq!(seq.stage(), BootStage::StartIntro);
        assert_eq!(seq.elapsed(), 0.0);
    }

    #[test]
    fn movie_names_match_retail_archive_convention() {
        assert_eq!(BootMovieKind::Logos.movie_name(), "activisionRadicalLogos");
        assert_eq!(BootMovieKind::Attract.movie_name(), "attract");
        assert!(BootMovieKind::Logos.is_logos());
        assert!(!BootMovieKind::Attract.is_logos());
    }
}
