//! Real GFx front-end: the shipped menus, HUD and their fonts.
//!
//! This is **not** authored UI.  `art\hud\protomainmenu.gfx` and
//! `art\hud\protohud.gfx` are the movies the retail DLL loads; this module
//! walks their display lists, tessellates the real shapes, lays out the real
//! `DefineEditText` fields with `fonts_latin.gfx`, and emits plain NDC
//! triangles into the same [`HudVertex`] buffer as the touch overlay, so the
//! renderer needs no new pipeline.
//!
//! ## What is real, and what is a stand-in
//!
//! Geometries, placement matrices, colour transforms, sprite timelines,
//! button rectangles and all text are decoded from the movies.  Bitmap fills
//! (`protohud__I1.dds`, …) are painted with [`BITMAP_PLACEHOLDER`] because
//! those external `textures\*.dds` members are absent from this game-data
//! install (exhaustive search over all `.rcf` archives, block 96); the
//! texture pass is M2.  Solid fills use their decoded colours.
//!
//! The movies carry HTML placeholders (`88:88:88`, ammo counts) that the
//! original build overwrites from ActionScript.  [`GfxScreen::set_text`] is
//! the hook for live values; until gameplay supplies them the shipped
//! placeholders are what you see, which is why the HUD clock reads `00:00`.
//!
//! ## Timelines stop where the movie says so
//!
//! ActionScript is not executed, but `stop()` is a structural fact of the
//! timeline and is honoured: `protomainmenu.gfx` runs `DoAction 0700` after
//! 41 `ShowFrame`s, so the menu holds frame 41 (frames 42+ are the
//! transition overlay, which fades the six rows out and covers the stage).
//! Sprites stop the same way: `protoButton` has three state frames that each
//! stop, which is why the shipped buttons do not blink.

use std::collections::{HashMap, HashSet};

use std::sync::Arc;

use prototype_gfx::{
    text, tess, ColorTransform, FillKind, ImageAtlas, Matrix, Movie, PlacedObject, WHITE_UV,
};

use crate::hud::HudVertex;

/// The stage every shipped front-end movie declares.
pub const STAGE: (f32, f32) = (1280.0, 720.0);

/// Neutral stand-in for a bitmap fill whose external DDS is unavailable.
/// Same value the offline canvas uses, so a device frame and
/// `catalogs/ui-hud.png` agree.
pub const BITMAP_PLACEHOLDER: [u8; 4] = [88, 94, 102, 255];

/// One parsed front-end movie, with its imports and font library merged.
#[derive(Debug, Clone)]
pub struct GfxScreen {
    pub name: String,
    pub movie: Movie,
    /// Per-instance button labels, keyed by the depth-0 placement name
    /// (`mcBtnNew`).  The shipped movies carry one shared `DefineEditText`
    /// per button — all six place the same character, whose HTML is the
    /// literal placeholder `Default` — so a label has to be attached to the
    /// placement, not to the text field.
    pub button_labels: HashMap<String, String>,
    /// The shipped `*__I*.dds` bitmaps this movie's fills sample.  White
    /// until [`GfxScreen::set_atlas`] hands over the archive-decoded atlas.
    ///
    /// Shared, not copied: menu, HUD and the GPU overlay all sample the
    /// same 57 MB texture.
    atlas: Arc<ImageAtlas>,
    /// Placements this screen does not draw.  The HUD uses it for elements
    /// whose retail transform is set by ActionScript (the minimap's `map`
    /// sprite is 683x1364 px in the file and is scaled/clipped at runtime);
    /// drawing the design-time placement would flood the screen.
    hidden: HashSet<String>,
    /// Forced placement alpha, keyed by instance name.  A few shipped pages
    /// hide their rows at design time (`protoselectdifficulty` ships every
    /// `mcButton*` at alpha 0) because ActionScript fades them in.  This
    /// build has no AVM1 yet, so the reveal is recorded per placement
    /// instead of being guessed per page frame.
    alpha: HashMap<String, u8>,
    /// Forced frame for a named sprite timeline.  The shipped pages stop
    /// their row containers on frame 0 of a 32/38-frame reveal animation
    /// and let ActionScript play them; without AVM1 the end state is set
    /// here so the rows the file contains are the rows that draw.
    sprite_frames: HashMap<String, u16>,
    /// Forced frame for every instance of a character, at any depth.  The
    /// retail `protolist` highlight plays an 11-frame sweep inside the row
    /// component and stops on the last frame; the sweep has no instance
    /// name, so the end state is keyed by its character id.
    character_frames: HashMap<u16, u16>,
    /// Forced sprite frame addressed by dotted path
    /// (`sldMusic.mcMeterContainer.mcMeter4`).  The option pages reuse the
    /// same slider component for every row, so the meter names collide and
    /// a bare-name override would light every slider at once.
    path_sprite_frames: HashMap<String, u16>,
    /// Text override addressed by dotted path (`tglResolution.mcLabel`).
    /// Same collision problem as the frames.
    path_labels: HashMap<String, String>,
    /// Placements this screen does not draw, addressed by dotted path
    /// (`sldGamma.mcMeterContainer.mcMeter10`).  The video page's gamma row
    /// is a `UnitSlider` whose shipped component carries 11 meters; its own
    /// `Initialize` hides the last one, and a bare-name hide would take the
    /// 11th tick off the audio sliders too.
    hidden_paths: HashMap<String, ()>,
    /// Whole-placement translation addressed by dotted path, in stage
    /// pixels.  The option pages build their row list at runtime
    /// (`protolist.Initialize` lays the rows out at its own 32 px pitch in
    /// `mOptions` order), so the shipped movies' authored row stack is only
    /// a template; this is how the port puts a row where the list would.
    path_offsets: HashMap<String, (f32, f32)>,
    /// Forced alpha addressed by dotted path.  The option list shows a
    /// five-row window of its six options, so the row that scrolled out is
    /// faded out rather than removed.
    path_alpha: HashMap<String, u8>,
    /// Extra placements ActionScript would create at runtime (`attachMovie`
    /// rows, the expanded list's arrows).  They are drawn after the movie's
    /// own display list and resolve labels/frames exactly like real
    /// placements, because they *are* real characters from the same movie.
    overlay: Vec<PlacedObject>,
}

/// A placed object the pointer can hit, in surface pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct GfxButton {
    pub depth: u16,
    /// Bare row name (`New` for `mcBtnNew`), as the main menu uses it.
    pub name: String,
    /// The movie's full instance name (`mcOptionBtn0`, `mcButton2`).
    pub placement: String,
    /// `[x0, y0, x1, y1]`, top-left origin.
    pub rect: [f32; 4],
}

/// 8-bit alpha → the `mul` fixed-point scale (256 = opaque).
///
/// The intermediate must be i32: `255 * 256` does not fit in an `i16` and
/// used to wrap to `-1`, which made every `alpha = 255` override draw
/// nothing.
fn alpha_scale(alpha: u8) -> i16 {
    ((alpha as i32) * 256 / 255).clamp(0, 256) as i16
}

/// Look a placement up by dotted path, trying the most specific suffix
/// first: for `name` under `chain`, `a.b.c.name`, then `b.c.name`, then
/// `c.name`, then `name`.
///
/// The option pages place the *same* component several times, so the child
/// names collide (`mcLabel`, `mcOption`, `mcMeter0`).  The retail
/// `SetLabel`/`SetValue` calls address the instance, not the shared child
/// name; the suffix walk keeps that distinction without renaming the
/// movie's objects.  Bare names still resolve, so one map serves both.
fn dotted_lookup<'a, V>(
    map: &'a HashMap<String, V>,
    chain: &[&str],
    name: &str,
) -> Option<&'a V> {
    if map.is_empty() {
        return None;
    }
    let mut key = String::new();
    for skip in 0..=chain.len() {
        key.clear();
        for seg in &chain[skip..] {
            key.push_str(seg);
            key.push('.');
        }
        key.push_str(name);
        if let Some(v) = map.get(&key) {
            return Some(v);
        }
    }
    None
}

/// One movie frame converted for the GPU.
#[derive(Debug, Default, Clone)]
pub struct GfxFrame {
    pub verts: Vec<HudVertex>,
    pub buttons: Vec<GfxButton>,
    /// Surface rectangle of every named placement that draws geometry,
    /// keyed by instance name.  The page hint bars are hit targets here.
    pub rects: HashMap<String, [f32; 4]>,
    pub triangles: usize,
    pub texts: usize,
}

impl GfxScreen {
    /// Parse a movie, resolve its `ImportAssets2` siblings and merge the
    /// global font library.
    ///
    /// `sibling` maps a bare name (`protocontrols`, `gfxfontlib`) to the
    /// bytes of that `.gfx` member; `library` is `art\hud\fonts_latin.gfx`.
    pub fn load<F>(
        name: &str,
        data: &[u8],
        mut sibling: F,
        library: &[u8],
    ) -> Result<Self, String>
    where
        F: FnMut(&str) -> Option<Vec<u8>>,
    {
        let mut movie = Movie::parse(data).map_err(|e| format!("{name}: {e:?}"))?;
        let linked = movie.link_imports(|url| {
            let base = url.strip_suffix(".swf").unwrap_or(url);
            let bytes = sibling(base)?;
            Movie::parse(&bytes).ok()
        });
        let lib = Movie::parse(library).map_err(|e| format!("fonts_latin.gfx: {e:?}"))?;
        let fonts = movie.merge_font_library(&lib);
        log::info!(
            "gfx {name}: {:.0}x{:.0}, {} frames, {} shapes, {} sprites, {} texts, {linked} imports, {fonts} library fonts",
            movie.stage.0,
            movie.stage.1,
            movie.frame_count,
            movie.shapes.len(),
            movie.sprites.len(),
            movie.texts.len()
        );
        Ok(Self {
            name: name.to_string(),
            movie,
            button_labels: HashMap::new(),
            atlas: Arc::new(ImageAtlas::white()),
            hidden: HashSet::new(),
            alpha: HashMap::new(),
            sprite_frames: HashMap::new(),
            character_frames: HashMap::new(),
            path_sprite_frames: HashMap::new(),
            path_labels: HashMap::new(),
            hidden_paths: HashMap::new(),
            path_offsets: HashMap::new(),
            path_alpha: HashMap::new(),
            overlay: Vec::new(),
        })
    }

    /// Set the label drawn inside one menu row.  `button` may be either the
    /// movie's instance name (`mcBtnNew`) or the bare row name (`New`).
    ///
    /// The retail movie does this from ActionScript: each row's `onPress`
    /// sets the button's text field from `_global.TextBible.GetString(...)`.
    /// The keys are in the movie's AVM1 constant pool (`$NEW`, `$CONTINUE`,
    /// `$OPTIONS`, `$EXTRAS`, `$QUIT`, `$MAIN_MENU`), which is why the
    /// bible — not the movie — is the source of the real label text.
    pub fn set_button_label(&mut self, button: &str, html: impl Into<String>) {
        let key = if button.starts_with("mcBtn") {
            button.to_string()
        } else {
            format!("mcBtn{button}")
        };
        self.button_labels.insert(key, html.into());
    }

    /// Replace the text drawn underneath ANY named placement, at any depth
    /// (`mcScreenName` sits inside `mcOverlay`, not at the root).
    ///
    /// The retail build assigns these strings from ActionScript
    /// (`_level0.mcOverlay.mcScreenName.txtBox.text = ...`), so the movie
    /// ships empty fields; nothing here is invented movie content.
    pub fn set_placement_label(&mut self, placement: &str, html: impl Into<String>) {
        self.button_labels.insert(placement.to_string(), html.into());
    }

    /// Do not draw a named placement (at any depth).  Returns true when the
    /// name exists in the movie, so a caller can log a miss instead of
    /// silently hiding nothing.
    pub fn hide_placement(&mut self, placement: &str) -> bool {
        let mut found = false;
        for frame in &self.movie.frames {
            found |= frame.iter().any(|o| o.name.as_deref() == Some(placement));
        }
        for sprite in self.movie.sprites.values() {
            for frame in &sprite.frames {
                found |= frame.iter().any(|o| o.name.as_deref() == Some(placement));
            }
        }
        if found {
            self.hidden.insert(placement.to_string());
        }
        found
    }

    /// Force one named placement's alpha, at any depth.  Returns false when
    /// the name is not in the movie.
    pub fn set_placement_alpha(&mut self, placement: &str, alpha: u8) -> bool {
        let exists = self
            .overlay
            .iter()
            .any(|o| o.name.as_deref() == Some(placement))
            || self.movie.frames.iter().any(|f| {
                f.iter().any(|o| o.name.as_deref() == Some(placement))
            }) || self.movie.sprites.values().any(|sp| {
            sp.frames
                .iter()
                .any(|f| f.iter().any(|o| o.name.as_deref() == Some(placement)))
        });
        if exists {
            self.alpha.insert(placement.to_string(), alpha);
        }
        exists
    }

    /// Force a named sprite to a frame, ignoring its own `stop()`.
    /// Returns false when the name is not a sprite in the movie.
    pub fn set_sprite_frame(&mut self, placement: &str, frame: u16) -> bool {
        let found = self.movie.frames.iter().any(|f| {
            f.iter().any(|o| o.name.as_deref() == Some(placement))
        }) || self.movie.sprites.values().any(|sp| {
            sp.frames
                .iter()
                .any(|f| f.iter().any(|o| o.name.as_deref() == Some(placement)))
        });
        if found {
            self.sprite_frames.insert(placement.to_string(), frame);
        }
        found
    }

    /// The forced sprite frame for a named placement, when one was set
    /// (tests read this to prove `protoButton` focus/disabled frames).
    pub fn forced_sprite_frame(&self, placement: &str) -> Option<u16> {
        self.sprite_frames.get(placement).copied()
    }

    /// True when a placement is in the hidden set (tests and the page log
    /// use it to prove a `#<depth>` band is drawn).
    pub fn is_hidden(&self, placement: &str) -> bool {
        self.hidden.contains(placement)
    }

    /// Draw a previously hidden placement again.
    pub fn clear_hidden(&mut self) {
        self.hidden.clear();
    }

    /// Draw one previously hidden placement again, leaving every other
    /// hide in place.  Returns true when the name WAS hidden (so a boot
    /// driver can log a miss instead of pretending it showed something).
    pub fn show_placement(&mut self, placement: &str) -> bool {
        self.hidden.remove(placement)
    }

    /// Draw one previously hidden dotted-path placement again.
    pub fn show_path(&mut self, path: &str) -> bool {
        self.hidden_paths.remove(path).is_some()
    }

    /// Discard every synthetic placement (see [`add_overlay_sprite`]).
    pub fn clear_overlay(&mut self) {
        self.overlay.clear();
    }

    /// Place a synthetic instance of a character that already exists in
    /// this movie, at stage pixel `(x, y)`.  This is the renderer's
    /// `attachMovie`: the retail dev menu builds its 14 visible rows from
    /// the imported `protoListButton` component in ActionScript, so the
    /// component is the shipped character, not a redraw.
    ///
    /// `frame` pins the outer sprite timeline (0 normal, 1 highlight).
    /// Returns false when `character` is not in the movie.
    pub fn add_overlay_sprite(
        &mut self,
        name: &str,
        character: u16,
        x: f32,
        y: f32,
        scale: f32,
        frame: u16,
    ) -> bool {
        self.add_overlay_sprite_scaled(name, character, x, y, scale, scale, frame)
    }

    /// [`add_overlay_sprite`] with independent axis scales.  The shipped
    /// list draws its down arrow with the up arrow character mirrored on
    /// Y (`scaleY = -1`), which is why the same component serves both.
    pub fn add_overlay_sprite_scaled(
        &mut self,
        name: &str,
        character: u16,
        x: f32,
        y: f32,
        scale_x: f32,
        scale_y: f32,
        frame: u16,
    ) -> bool {
        if !self.movie.sprites.contains_key(&character)
            && !self.movie.shapes.contains_key(&character)
            && !self.movie.texts.contains_key(&character)
        {
            return false;
        }
        let s = (scale_x * 65536.0).round() as i32;
        let t = (scale_y * 65536.0).round() as i32;
        self.overlay.push(PlacedObject {
            depth: 600 + self.overlay.len() as u16,
            character,
            matrix: Matrix {
                a: s,
                b: 0,
                c: 0,
                d: t,
                tx: (x * 20.0).round() as i32,
                ty: (y * 20.0).round() as i32,
            },
            color: ColorTransform::default(),
            ratio: 0,
            name: Some(name.to_string()),
            clip_depth: None,
            // has character + has matrix
            flags: 0x06,
        });
        self.sprite_frames.insert(name.to_string(), frame);
        true
    }

    /// Pin every instance of `character` to a timeline frame.  The
    /// `protolist` highlight sweep is an unnamed child, so its stopped end
    /// state cannot be selected by placement name.
    pub fn set_character_frame(&mut self, character: u16, frame: u16) {
        self.character_frames.insert(character, frame);
    }

    /// Force a sprite frame by dotted placement path
    /// (`sldMusic.mcMeterContainer.mcMeter4`).  Returns false when no such
    /// path exists in the movie, so a caller logs the miss instead of the
    /// override silently doing nothing.
    pub fn set_path_sprite_frame(&mut self, path: &str, frame: u16) -> bool {
        if !self.placement_path_exists(path) {
            return false;
        }
        self.path_sprite_frames.insert(path.to_string(), frame);
        true
    }

    /// Replace the text drawn under a dotted placement path
    /// (`tglResolution.mcLabel`).  The value is inherited by every text
    /// field inside that placement, exactly like `SetLabel` writing
    /// `mcLabel.txtLabel`.
    pub fn set_path_label(&mut self, path: &str, html: impl Into<String>) -> bool {
        if !self.placement_path_exists(path) {
            return false;
        }
        self.path_labels.insert(path.to_string(), html.into());
        true
    }

    /// True when a dotted placement path exists (`sldGamma.mcLabel`).
    pub fn has_placement_path(&self, path: &str) -> bool {
        self.placement_path_exists(path)
    }

    /// The text override stored for a dotted path, if any.  Tests and the
    /// page log use this to prove a row actually got its `SetLabel`.
    pub fn path_label(&self, path: &str) -> Option<&str> {
        self.path_labels.get(path).map(String::as_str)
    }

    /// The forced sprite frame stored for a dotted path, if any.  Tests use
    /// this to prove `SetImage` pinned the right `slotImage` thumbnail.
    pub fn path_sprite_frame(&self, path: &str) -> Option<u16> {
        self.path_sprite_frames.get(path).copied()
    }

    /// Every dotted-path text override whose path starts with `prefix`, in
    /// sorted path order.  Used by regression tests that prove a row draws
    /// its value from exactly one text field.
    pub fn path_labels_with_prefix(&self, prefix: &str) -> Vec<(&str, &str)> {
        let mut out: Vec<(&str, &str)> = self
            .path_labels
            .iter()
            .filter(|(path, _)| path.starts_with(prefix))
            .map(|(path, label)| (path.as_str(), label.as_str()))
            .collect();
        out.sort_by(|a, b| a.0.cmp(b.0));
        out
    }

    /// Do not draw one placement addressed by dotted path.  Returns false
    /// when the path is not in the movie, so a caller can log the miss.
    pub fn hide_path(&mut self, path: &str) -> bool {
        if !self.placement_path_exists(path) {
            return false;
        }
        self.hidden_paths.insert(path.to_string(), ());
        true
    }

    /// Move one placement (and everything it draws) by `dx`/`dy` stage
    /// pixels, addressed by dotted path.  The move composes with the
    /// placement's authored matrix, so a row keeps its own art while the
    /// option list decides where the row sits.
    ///
    /// Returns false when the path is not in the movie.
    pub fn set_path_offset(&mut self, path: &str, dx: f32, dy: f32) -> bool {
        if !self.placement_path_exists(path) {
            return false;
        }
        self.path_offsets.insert(path.to_string(), (dx, dy));
        true
    }

    /// Force the alpha of one placement addressed by dotted path (`0` hides
    /// it and its hit target, `255` restores the authored alpha).
    pub fn set_path_alpha(&mut self, path: &str, alpha: u8) -> bool {
        if !self.placement_path_exists(path) {
            return false;
        }
        self.path_alpha.insert(path.to_string(), alpha);
        true
    }

    /// The offset stored for a dotted path, if any.
    pub fn path_offset(&self, path: &str) -> Option<(f32, f32)> {
        self.path_offsets.get(path).copied()
    }

    /// The forced alpha stored for a dotted path, if any.
    pub fn path_alpha(&self, path: &str) -> Option<u8> {
        self.path_alpha.get(path).copied()
    }

    /// Number of `mcMeterN` children of a slider's meter container, or 0
    /// when `slider` is not a `protoslider` instance.
    pub fn slider_ticks(&self, slider: &str) -> usize {
        let Some(meter) = self
            .placement_character(slider)
            .and_then(|c| self.movie.sprite_frame_raw(c, 0))
            .and_then(|f| f.iter().find(|o| o.name.as_deref() == Some("mcMeterContainer")))
            .map(|o| o.character)
        else {
            return 0;
        };
        self.movie
            .sprite_frame_raw(meter, 0)
            .map(|f| {
                f.iter()
                    .filter(|o| {
                        o.name
                            .as_deref()
                            .is_some_and(|n| n.starts_with("mcMeter") && n != "mcMeterContainer")
                    })
                    .count()
            })
            .unwrap_or(0)
    }

    /// The retail `protoslider.SetValue`: `value - base_offset` (clamped to
    /// the meter's own tick count) selects one tick.  Every tick below it
    /// plays `on` (lit red), the selected tick `highlight` (bright cream
    /// tip), the rest `off` (dark red).
    ///
    /// [EVIDENCE: `protolist.gfx` `protoslider.SetValueInternal`:
    /// `mCurSelected = num - 1`; ticks `< mCurSelected` play `on`, the
    /// selected one `highlight`, the rest `off`.  Meter frames: 0 `off`
    /// (add 25), 1 `on` (add 175), 2 `highlight` (add 255,204,153).  P1-28b
    /// restored this shipped 3-state mapping after the device test rejected
    /// the cumulative all-white experiment.]
    pub fn set_slider_value(&mut self, slider: &str, value: i32, base_offset: i32) -> bool {
        let ticks = self.slider_ticks(slider);
        self.set_slider_value_ticks(slider, value, base_offset, ticks)
    }

    /// [`set_slider_value`](Self::set_slider_value) with an explicit tick
    /// count.  The video page's gamma row is the same `protoslider`
    /// component with `SetType("UnitSlider")`, whose `GetNumTicks` is 10
    /// (the 11th meter is hidden), so the count cannot come from the art.
    ///
    /// [EVIDENCE: `protolist.gfx` `protoslider.GetNumTicks` returns 10 for
    /// `UnitSlider` and 11 otherwise; `Initialize` hides `mcMeter10`;
    /// `protovideooption.gfx` `CustomInitialize02` calls
    /// `sldGamma.SetType("UnitSlider")`, `SetAllowOff(false)` and
    /// `SetBaseOffset(-1)`]
    pub fn set_slider_value_ticks(
        &mut self,
        slider: &str,
        value: i32,
        base_offset: i32,
        ticks: usize,
    ) -> bool {
        self.set_slider_value_in(None, slider, value, base_offset, ticks)
    }

    /// [`set_slider_value_ticks`](Self::set_slider_value_ticks) for a slider
    /// placed inside another sprite (`mcVideoOverlay.sldGamma`).  The tick
    /// paths are then rooted at that parent; the component is still found by
    /// its own instance name.
    pub fn set_slider_value_in(
        &mut self,
        parent: Option<&str>,
        slider: &str,
        value: i32,
        base_offset: i32,
        ticks: usize,
    ) -> bool {
        if ticks == 0 {
            return false;
        }
        let prefix = match parent {
            Some(p) => format!("{p}."),
            None => String::new(),
        };
        // `SetValueInternal` clamps to `1..=maxValue` when `mAllowOff` is
        // false (every shipped option slider calls `SetAllowOff(false)`).
        let num = (value - base_offset).clamp(1, ticks as i32);
        let selected = (num - 1) as usize;
        let mut ok = true;
        for i in 0..ticks {
            // Shipped AVM1 3-state mapping: lit red `on` below the selected
            // tick, bright cream `highlight` at the selected tick, dark-red
            // `off` above it.
            let frame = match i.cmp(&selected) {
                std::cmp::Ordering::Less => 1u16,
                std::cmp::Ordering::Equal => 2u16,
                std::cmp::Ordering::Greater => 0u16,
            };
            let path = format!("{prefix}{slider}.mcMeterContainer.mcMeter{i}");
            ok &= self.set_path_sprite_frame(&path, frame);
        }
        ok
    }

    /// Character id of a named placement, at the root or inside any sprite.
    fn placement_character(&self, name: &str) -> Option<u16> {
        self.movie
            .frames
            .iter()
            .flat_map(|f| f.iter())
            .find(|o| o.name.as_deref() == Some(name))
            .map(|o| o.character)
            .or_else(|| {
                self.movie
                    .sprites
                    .values()
                    .flat_map(|s| s.frames.iter().flat_map(|f| f.iter()))
                    .find(|o| o.name.as_deref() == Some(name))
                    .map(|o| o.character)
            })
    }

    /// Walk a dotted path through the movie's display lists.
    fn placement_path_exists(&self, path: &str) -> bool {
        fn walk(movie: &prototype_gfx::Movie, objects: &[PlacedObject], parts: &[&str]) -> bool {
            let Some((head, rest)) = parts.split_first() else {
                return true;
            };
            for obj in objects {
                let key = obj
                    .name
                    .clone()
                    .unwrap_or_else(|| format!("#{}", obj.depth));
                if key != *head {
                    continue;
                }
                if rest.is_empty() {
                    return true;
                }
                let Some(sprite) = movie.sprites.get(&obj.character) else {
                    continue;
                };
                if sprite.frames.iter().any(|f| walk(movie, f, rest)) {
                    return true;
                }
            }
            false
        }
        let parts: Vec<&str> = path.split('.').collect();
        // Synthetic `attachMovie` placements are part of the same display
        // list at runtime, so a path may start on one of them (the credits
        // roll adds one `CreditLine` per live line and moves each by name).
        walk(&self.movie, &self.overlay, &parts)
            || self.movie.frames.iter().any(|f| walk(&self.movie, f, &parts))
    }

    /// Number of synthetic placements currently queued.
    pub fn overlay_len(&self) -> usize {
        self.overlay.len()
    }

    /// Replace one text field's HTML (live gameplay values).
    pub fn set_text(&mut self, field_id: u16, html: impl Into<String>) -> bool {
        match self.movie.texts.get_mut(&field_id) {
            Some(t) => {
                t.html = html.into();
                true
            }
            None => false,
        }
    }

    /// Replace the first field whose shipped HTML contains `needle`.
    pub fn set_text_containing(&mut self, needle: &str, html: impl Into<String>) -> bool {
        let html = html.into();
        match self.movie.texts.values_mut().find(|t| t.html.contains(needle)) {
            Some(t) => {
                t.html = html;
                true
            }
            None => false,
        }
    }

    pub fn background(&self) -> [f32; 4] {
        let [r, g, b] = self.movie.background.unwrap_or([0, 0, 0]);
        [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
    }

    /// Hand the screen the archive-decoded UI artwork.  Bitmap fills whose
    /// name is in the atlas draw their real texture; the rest keep
    /// [`BITMAP_PLACEHOLDER`] (never a stretched neighbour).
    pub fn set_atlas(&mut self, atlas: Arc<ImageAtlas>) {
        let hits = self
            .movie
            .images
            .values()
            .filter(|i| atlas.entry(&i.file).is_some())
            .count();
        log::info!(
            "gfx {}: {} of {} external images resolved from the UI atlas",
            self.name,
            hits,
            self.movie.images.len()
        );
        self.atlas = atlas;
    }

    /// Convert one frame of the movie to vertices for a `w`×`h` surface.
    ///
    /// The 16:9 stage is **fitted uniformly and centred**, exactly like a
    /// console HUD over a wider screen: a 2712×1220 phone shows the whole
    /// UI uncropped with the world behind the side margins.  Stretching
    /// (the block-100 behaviour) turned every circular HUD element into an
    /// ellipse, so this is the composition the retail movie defines.
    pub fn frame(&self, frame: usize, w: f32, h: f32) -> GfxFrame {
        self.frame_with_overlay(frame, 0, w, h)
    }

    /// Same as [`frame`](Self::frame) but advances the `mcOverlay` child
    /// timeline to `overlay` frames.  The shipped `protomainmenu.gfx`
    /// stops `mcOverlay` on frame 0 and retail ActionScript plays it; the
    /// overlay holds the menu frame/border art and the `MAIN MENU` header,
    /// which is why the static frame alone looks bare.
    pub fn frame_with_overlay(&self, frame: usize, overlay: usize, w: f32, h: f32) -> GfxFrame {
        let mut out = GfxFrame::default();
        let fit = fit_stage(self.movie.stage, w, h);
        let (sx, sy) = (fit.scale, fit.scale);
        let (vw, vh) = (
            (self.movie.stage.0 * sx).max(1.0),
            (self.movie.stage.1 * sy).max(1.0),
        );
        let objects = self
            .movie
            .frames
            .get(frame)
            .or_else(|| self.movie.frames.last())
            .map(|v| v.as_slice())
            .unwrap_or(&[]);
        // Row labels live on the placement they name; `draw_list` resolves
        // them by object name at whatever depth the label sits.
        let labels: HashMap<&str, &str> = self
            .button_labels
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        draw_list(
            &self.movie,
            objects,
            &Matrix::IDENTITY,
            sx,
            sy,
            vw,
            vh,
            0,
            frame,
            overlay,
            &labels,
            None,
            &mut out,
            &self.atlas,
            &ColorTransform::default(),
            &self.hidden,
            &self.alpha,
            &self.sprite_frames,
            &self.character_frames,
            &self.path_sprite_frames,
            &self.path_labels,
            &self.hidden_paths,
            &self.path_offsets,
            &self.path_alpha,
            &[],
            &mut Vec::new(),
        );
        // Synthetic placements (`attachMovie` rows) draw after the movie's
        // own display list, like ActionScript attaching them on top.
        if !self.overlay.is_empty() {
            draw_list(
                &self.movie,
                &self.overlay,
                &Matrix::IDENTITY,
                sx,
                sy,
                vw,
                vh,
                0,
                frame,
                overlay,
                &labels,
                None,
                &mut out,
                &self.atlas,
                &ColorTransform::default(),
                &self.hidden,
                &self.alpha,
                &self.sprite_frames,
                &self.character_frames,
                &self.path_sprite_frames,
                &self.path_labels,
                &self.hidden_paths,
                &self.path_offsets,
                &self.path_alpha,
                &[],
                &mut Vec::new(),
            );
        }
        // Virtual viewport (vw×vh at the stage origin) → real surface.
        let kx = vw / w.max(1.0);
        let ky = vh / h.max(1.0);
        let bx = kx - 1.0 + 2.0 * fit.ox / w.max(1.0);
        for v in &mut out.verts {
            v.pos = [v.pos[0] * kx + bx, v.pos[1] * ky];
        }
        for b in &mut out.buttons {
            for (k, x) in b.rect.iter_mut().enumerate() {
                *x = if k % 2 == 0 {
                    fit.ox + *x * sx
                } else {
                    fit.oy + *x * sy
                };
            }
        }
        for r in out.rects.values_mut() {
            for (k, x) in r.iter_mut().enumerate() {
                *x = if k % 2 == 0 {
                    fit.ox + *x * sx
                } else {
                    fit.oy + *x * sy
                };
            }
        }
        out
    }
}

/// Where a movie's 16:9 stage sits on a real surface: uniform scale plus
/// the letterbox/pillarbox origin, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StageFit {
    pub scale: f32,
    pub ox: f32,
    pub oy: f32,
}

/// Fit `stage` inside `w`×`h` without distortion, centred.
pub fn fit_stage(stage: (f32, f32), w: f32, h: f32) -> StageFit {
    let scale = (w / stage.0.max(1.0))
        .min(h / stage.1.max(1.0))
        .max(f32::MIN_POSITIVE);
    StageFit {
        scale,
        ox: (w - stage.0 * scale) * 0.5,
        oy: (h - stage.1 * scale) * 0.5,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_list(
    movie: &Movie,
    objects: &[PlacedObject],
    parent: &Matrix,
    sx: f32,
    sy: f32,
    w: f32,
    h: f32,
    depth: usize,
    time: usize,
    overlay_time: usize,
    labels: &HashMap<&str, &str>,
    inherited: Option<&str>,
    out: &mut GfxFrame,
    atlas: &ImageAtlas,
    color: &ColorTransform,
    hidden: &HashSet<String>,
    alpha: &HashMap<String, u8>,
    sprite_frames: &HashMap<String, u16>,
    character_frames: &HashMap<u16, u16>,
    path_sprite_frames: &HashMap<String, u16>,
    path_labels: &HashMap<String, String>,
    hidden_paths: &HashMap<String, ()>,
    path_offsets: &HashMap<String, (f32, f32)>,
    path_alpha: &HashMap<String, u8>,
    chain: &[&str],
    flat_drawn: &mut Vec<([i16; 3], [f32; 4])>,
) {
    if depth > 8 {
        return;
    }
    // Active `ClipDepth` mask: (`rect` in stage*scale pixels, clip depth).
    // Following siblings below `clip_depth` are clipped to it; the mask
    // object itself is never drawn.
    let mut clip: Option<([f32; 4], u16)> = None;
    let debug = std::env::var_os("GFX_VISIT").is_some();
    // The flat-tint duplicate rule below is per display list, not per movie.
    if depth == 0 {
        flat_drawn.clear();
    }
    for obj in objects {
        if debug {
            eprintln!(
                "{:indent$}visit d{} {} char#{}",
                "",
                obj.depth,
                obj.name.as_deref().unwrap_or("-"),
                obj.character,
                indent = depth * 2
            );
        }
        if let Some((_, cd)) = clip {
            if obj.depth >= cd {
                clip = None;
            }
        }
        if obj
            .name
            .as_deref()
            .is_some_and(|n| hidden.contains(n))
        {
            continue;
        }
        // Unnamed placements have no instance name, but a page still has to
        // be able to address them; `#<depth>` is the only stable handle the
        // shipped files give (`protovideooption.gfx` root depth 30 is the
        // gradient band).  Named placements keep their name.
        let key = obj
            .name
            .clone()
            .unwrap_or_else(|| format!("#{}", obj.depth));
        // The same rule for a placement addressed by path, so hiding the
        // gamma slider's 11th meter leaves the audio sliders' own intact.
        if dotted_lookup(hidden_paths, chain, &key).is_some() {
            continue;
        }
        let mut world = obj.matrix.concat(parent);
        // The runtime list's own row placement: a whole-placement shift, so
        // the row's art, its label and its hit target move together.
        if let Some((dx, dy)) = dotted_lookup(path_offsets, chain, &key) {
            world.tx += (dx * 20.0).round() as i32;
            world.ty += (dy * 20.0).round() as i32;
        }
        // A parent sprite's CXFORM applies to everything it draws, so an
        // alpha-0 state sprite hides its children (HUD ability wheel,
        // bracket art).  See `ColorTransform::compose`.
        let mut world_color = obj.color.compose(color);
        if let Some(name) = obj.name.as_deref() {
            if let Some(a) = alpha.get(name) {
                world_color.mul[3] = alpha_scale(*a);
                world_color.add[3] = 0;
            }
        }
        // A path alpha wins: it is the list window's fade for the row that
        // scrolled out of the five-row window.
        if let Some(a) = dotted_lookup(path_alpha, chain, &key) {
            world_color.mul[3] = alpha_scale(*a);
            world_color.add[3] = 0;
        }
        if let Some(cd) = obj.clip_depth {
            // Mask shapes are green/white solid stencils in this movie;
            // ActionScript never draws them.  Clip to their bounding box.
            let r = character_bounds(movie, obj.character, &world, time, depth + 1)
                .map(|b| [b[0] * sx, b[1] * sy, b[2] * sx, b[3] * sy]);
            clip = match (r, clip) {
                (Some(r), Some((old, _))) => Some((prototype_gfx::clip::intersect(r, old), cd)),
                (Some(r), None) => Some((r, cd)),
                (None, _) => None,
            };
            continue;
        }
        let clip_rect = clip.map(|(r, _)| r);
        // A named placement carries its own label; a row's label is
        // inherited by everything the button sprite draws.  Path labels win
        // over bare names, because the option pages place the same component
        // (`mcLabel`) once per row.
        let label = obj
            .name
            .as_deref()
            .and_then(|n| {
                dotted_lookup(path_labels, chain, &key)
                    .map(String::as_str)
                    .or_else(|| labels.get(n).copied())
            })
            .or(inherited);
        // Named placement → rectangle in stage pixels (the `frame()` tail
        // scales every rect by the stage fit).  Only placements that are
        // actually visible are recorded, so a hit target can never outlive
        // its art.  Label overrides are measured too: a row is as wide as
        // the string the player actually sees.
        if let Some(name) = obj.name.as_deref() {
            let visible = world_color.apply([255, 255, 255, 255])[3] > 0;
            if visible {
                if let Some(b) = prototype_gfx::character_bounds_labeled(
                    movie,
                    obj.character,
                    &world,
                    time,
                    depth + 1,
                    labels,
                    label,
                ) {
                    if debug {
                        eprintln!(
                            "  rect d{depth} {name} {:?} clip={clip_rect:?} label={:?}",
                            [b[0].round(), b[1].round(), b[2].round(), b[3].round()],
                            label.map(|l| &l[..l.len().min(40)])
                        );
                    }
                    out.rects.entry(name.to_string()).or_insert(b);
                }
            }
        }
        if let Some(shape) = movie.shapes.get(&obj.character) {
            if debug {
                let b = prototype_gfx::character_bounds(movie, obj.character, &world, time, depth + 1);
                eprintln!(
                    "  shape d{} {} char#{} parts={} bounds={:?}",
                    obj.depth,
                    obj.name.as_deref().unwrap_or("-"),
                    obj.character,
                    tess::shape_mesh_with_strokes(shape).len(),
                    b.map(|b| [b[0].round(), b[1].round(), b[2].round(), b[3].round()])
                );
            }
            for part in tess::shape_mesh_with_strokes(shape) {
                // Bitmap fills sample the shipped artwork; the fill matrix
                // maps bitmap pixels -> shape twips and its inverse gives
                // each vertex's texel.  The fill is modulated by the
                // placement's colour transform (a fully transparent button
                // still disappears).
                if let FillKind::Bitmap { bitmap_id, matrix } = &part.style {
                    let file = movie.images.get(bitmap_id).map(|i| i.file.as_str());
                    let entry = file.and_then(|f| atlas.entry(f));
                    let inv = matrix.inverse_px();
                    if let (Some(_), Some(entry), Some(inv)) = (file, entry, inv) {
                        let tint = world_color.apply([255, 255, 255, 255]);
                        // A flat tint (`mul` 0, colour in `add`) does not
                        // depend on the texture at all: `texel * 0 + add`.
                        // The overlay pipeline can only modulate, so draw
                        // that fill as a solid quad off the atlas's white
                        // texel — exactly the colour retail shows.  Without
                        // this the focus bands read as black holes, because
                        // their art is a 4x4 black bitmap.
                        let flat_tint = world_color.is_flat_tint();
                        // The shipped slider focus frame paints its red band
                        // twice: a `4x4` black fill with
                        // `mul=[0,0,0] add=[200,0,0] alpha=102`, then the
                        // same kind of fill again at alpha 154 inside a
                        // nested sprite.  Retail shows exactly one pass:
                        // every band pixel measures `200 * 102/255 = 80` in
                        // `audio menu.jpg` and `video option menu.jpg`.  A
                        // repeat of one tint over the same rectangle in one
                        // root placement is an authoring duplicate, not
                        // coverage.
                        //
                        // [EVIDENCE: `protoslider` frame 1 in
                        // `protoaudiooption.gfx`: depth 1 shape
                        // `protolist__I11` at alpha 102 and depth 2 sprite
                        // holding `protolist__IB` at alpha 154, both
                        // `mul=[0,0,0] add=[200,0,0]`; retail band = 80]
                        if flat_tint {
                            let mut bb = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
                            for tri in &part.triangles {
                                for p in tri {
                                    let (tx, ty) = world.apply(p[0].round() as i32, p[1].round() as i32);
                                    bb[0] = bb[0].min(tx as f32 / 20.0);
                                    bb[1] = bb[1].min(ty as f32 / 20.0);
                                    bb[2] = bb[2].max(tx as f32 / 20.0);
                                    bb[3] = bb[3].max(ty as f32 / 20.0);
                                }
                            }
                            let add = [world_color.add[0], world_color.add[1], world_color.add[2]];
                            let duplicate = flat_drawn.iter().any(|(c, r)| {
                                *c == add
                                    && (r[0] - bb[0]).abs() < 1.0
                                    && (r[1] - bb[1]).abs() < 1.0
                                    && (r[2] - bb[2]).abs() < 1.0
                                    && (r[3] - bb[3]).abs() < 1.0
                            });
                            if duplicate {
                                continue;
                            }
                            flat_drawn.push((add, bb));
                        }
                        if debug {
                            let mut bb = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
                            for tri in &part.triangles {
                                for p in tri {
                                    let (tx, ty) = world.apply(p[0].round() as i32, p[1].round() as i32);
                                    bb[0] = bb[0].min(tx as f32 / 20.0);
                                    bb[1] = bb[1].min(ty as f32 / 20.0);
                                    bb[2] = bb[2].max(tx as f32 / 20.0);
                                    bb[3] = bb[3].max(ty as f32 / 20.0);
                                }
                            }
                            eprintln!("  bitmap d{} char#{} {} tint={:?} bounds={:?}", obj.depth, obj.character, file.unwrap_or("?"), tint, [bb[0].round(), bb[1].round(), bb[2].round(), bb[3].round()]);
                        }
                        if tint[3] == 0 {
                            continue;
                        }
                        // Full Flash colour transform, as two vertex terms:
                        // `texel * mul + add`.  Keeping the multiply separate
                        // from the bias is what preserves the artwork's alpha
                        // on a flat tint (the chevrons) while still letting a
                        // 4x4 black bitmap render as a red band.
                        let mul = [
                            world_color.mul[0] as f32 / 256.0,
                            world_color.mul[1] as f32 / 256.0,
                            world_color.mul[2] as f32 / 256.0,
                            world_color.mul[3] as f32 / 256.0,
                        ];
                        let add = [
                            world_color.add[0] as f32 / 256.0,
                            world_color.add[1] as f32 / 256.0,
                            world_color.add[2] as f32 / 256.0,
                            world_color.add[3] as f32 / 256.0,
                        ];
                        for tri in &part.triangles {
                            let mut pos = [[0.0f32; 2]; 3];
                            let mut uv = [[0.0f32; 2]; 3];
                            for (k, p) in tri.iter().enumerate() {
                                let (x, y) = (p[0].round() as i32, p[1].round() as i32);
                                let (tx, ty) = world.apply(x, y);
                                pos[k] = [
                                    tx as f32 / 20.0 * sx,
                                    ty as f32 / 20.0 * sy,
                                ];
                                let bx = inv[0] * x as f32 + inv[2] * y as f32 + inv[4];
                                let by = inv[1] * x as f32 + inv[3] * y as f32 + inv[5];
                                uv[k] = entry.uv_clamped(bx, by);
                            }
                            push_triangle_uv(&pos, &uv, mul, add, w, h, clip_rect, out);
                        }
                        continue;
                    }
                }
                let colour = world_color.apply(match part.style {
                    FillKind::Solid(c) => c,
                    _ => BITMAP_PLACEHOLDER,
                });
                if colour[3] == 0 {
                    if debug {
                        eprintln!("  skip alpha0 char#{} name={:?}", obj.character, obj.name);
                    }
                    continue;
                }
                for tri in &part.triangles {
                    push_triangle(tri, &world, sx, sy, w, h, colour, clip_rect, out);
                }
            }
        } else if movie.sprites.contains_key(&obj.character) {
            // `mcOverlay` is the menu's frame/border intro; give it its own
            // clock instead of the stopped one the file ships.
            let forced = obj
                .name
                .as_deref()
                .and_then(|n| {
                    dotted_lookup(path_sprite_frames, chain, &key)
                        .copied()
                        .or_else(|| sprite_frames.get(n).copied())
                })
                .or_else(|| character_frames.get(&obj.character).copied());
            let t = if obj.name.as_deref() == Some("mcOverlay") {
                overlay_time
            } else {
                time
            };
            let frame = match forced {
                Some(f) => movie.sprite_frame_raw(obj.character, f as usize),
                // `mcOverlay` ships stopped on frame 0; `frame_with_overlay`
                // gives it its own clock, so that clock must bypass the
                // stop() clamp the same way a forced frame does.
                None if obj.name.as_deref() == Some("mcOverlay") => {
                    movie.sprite_frame_raw(obj.character, t)
                }
                None => movie.sprite_frame_at(obj.character, t),
            };
            if debug {
                eprintln!(
                    "  sprite d{} {} char#{} forced={forced:?} t={t} -> {} objects",
                    obj.depth,
                    obj.name.as_deref().unwrap_or("-"),
                    obj.character,
                    frame.map(|f| f.len()).unwrap_or(0)
                );
            }
            if let Some(frame) = frame {
                let mut child_chain: Vec<&str> = chain.to_vec();
                child_chain.push(key.as_str());
                draw_list(
                    movie,
                    frame,
                    &world,
                    sx,
                    sy,
                    w,
                    h,
                    depth + 1,
                    time,
                    overlay_time,
                    labels,
                    label,
                    out,
                    atlas,
                    &world_color,
                    hidden,
                    alpha,
                    sprite_frames,
                    character_frames,
                    path_sprite_frames,
                    path_labels,
                    hidden_paths,
                    path_offsets,
                    path_alpha,
                    &child_chain,
                    flat_drawn,
                );
            }
        } else if let Some(field) = movie.texts.get(&obj.character) {
            if debug {
                eprintln!(
                    "  text d{} {} char#{} at=({:.1},{:.1}) clip={:?} label={:?}",
                    obj.depth,
                    obj.name.as_deref().unwrap_or("-"),
                    obj.character,
                    world.tx as f32 / 20.0,
                    world.ty as f32 / 20.0,
                    clip_rect,
                    label
                );
            }
            out.texts += 1;
            let override_field;
            let field = match label {
                Some(html) => {
                    override_field = prototype_gfx::EditText {
                        html: html.to_string(),
                        ..field.clone()
                    };
                    &override_field
                }
                None => field,
            };
            for (tris, colour) in text::tessellate(field, movie) {
                if debug {
                    let mut bb = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
                    for tri in &tris {
                        for p in tri {
                            let (tx, ty) = world.apply(p[0].round() as i32, p[1].round() as i32);
                            bb[0] = bb[0].min(tx as f32 / 20.0);
                            bb[1] = bb[1].min(ty as f32 / 20.0);
                            bb[2] = bb[2].max(tx as f32 / 20.0);
                            bb[3] = bb[3].max(ty as f32 / 20.0);
                        }
                    }
                    eprintln!("    glyphs {:?}", [bb[0].round(), bb[1].round(), bb[2].round(), bb[3].round()]);
                }
                let colour = world_color.apply(colour);
                if colour[3] == 0 {
                    continue;
                }
                for tri in &tris {
                    push_triangle(tri, &world, sx, sy, w, h, colour, clip_rect, out);
                }
            }
        }

        // Menu rows are `mcBtn*` at the root; the option/difficulty pages
        // wrap theirs one level down (`mcOptionButtons.mcOptionBtn0`,
        // `mcButtons.mcButton2`).  All of them are hit targets.
        if depth <= 1 {
            if let Some(name) = obj.name.as_deref() {
                let is_row = name.starts_with("mcBtn")
                    || name.starts_with("mcOptionBtn")
                    || name.starts_with("mcButton");
                if is_row && movie.sprites.contains_key(&obj.character) {
                    if let Some(rect) = prototype_gfx::character_bounds_labeled(
                        movie,
                        obj.character,
                        &world,
                        time,
                        depth,
                        labels,
                        label,
                    ) {
                        out.buttons.push(GfxButton {
                            depth: obj.depth,
                            name: name.trim_start_matches("mcBtn").to_string(),
                            placement: name.to_string(),
                            rect,
                        });
                    }
                }
            }
        }
    }
}

fn push_triangle(
    tri: &[[f32; 2]; 3],
    world: &Matrix,
    sx: f32,
    sy: f32,
    w: f32,
    h: f32,
    colour: [u8; 4],
    clip: Option<[f32; 4]>,
    out: &mut GfxFrame,
) {
    let c = [
        colour[0] as f32 / 255.0,
        colour[1] as f32 / 255.0,
        colour[2] as f32 / 255.0,
        colour[3] as f32 / 255.0,
    ];
    let mut poly = [([0.0f32; 2], [0.0f32; 2]); 3];
    for (k, p) in tri.iter().enumerate() {
        let (tx, ty) = world.apply(p[0].round() as i32, p[1].round() as i32);
        poly[k] = ([tx as f32 / 20.0 * sx, ty as f32 / 20.0 * sy], [0.0, 0.0]);
    }
    emit_poly(&poly, c, [0.0; 4], false, clip, w, h, out);
}

/// A textured triangle: stage positions already in surface pixels plus the
/// atlas UV of each vertex.
fn push_triangle_uv(
    pos: &[[f32; 2]; 3],
    uv: &[[f32; 2]; 3],
    mul: [f32; 4],
    add: [f32; 4],
    w: f32,
    h: f32,
    clip: Option<[f32; 4]>,
    out: &mut GfxFrame,
) {
    let poly = [(pos[0], uv[0]), (pos[1], uv[1]), (pos[2], uv[2])];
    emit_poly(&poly, mul, add, true, clip, w, h, out);
}

/// Emit one polygon (3+ vertices) as a triangle fan, clipped to `clip` in
/// stage-pixel space.  Textured vertices keep their interpolated UV across
/// the mask edge.
fn emit_poly(
    poly: &[prototype_gfx::clip::ClipVertex],
    colour: [f32; 4],
    bias: [f32; 4],
    textured: bool,
    clip: Option<[f32; 4]>,
    w: f32,
    h: f32,
    out: &mut GfxFrame,
) {
    let clipped: Vec<prototype_gfx::clip::ClipVertex> = match clip {
        Some(r) => prototype_gfx::clip::rect(poly, r),
        None => poly.to_vec(),
    };
    if clipped.len() < 3 {
        return;
    }
    let mut push = |p: [f32; 2], uv: [f32; 2]| {
        out.verts.push(HudVertex {
            pos: [2.0 * p[0] / w - 1.0, 1.0 - 2.0 * p[1] / h],
            color: colour,
            bias,
            uv: if textured { uv } else { WHITE_UV },
        });
    };
    for k in 1..clipped.len() - 1 {
        push(clipped[0].0, clipped[0].1);
        push(clipped[k].0, clipped[k].1);
        push(clipped[k + 1].0, clipped[k + 1].1);
        out.triangles += 1;
    }
}


/// Bounding rectangle of one character (shape, sprite or text field) at
/// `time`, in surface pixels.
fn character_bounds(
    movie: &Movie,
    character: u16,
    world: &Matrix,
    time: usize,
    depth: usize,
) -> Option<[f32; 4]> {
    // One implementation, shared with the CPU canvas (`prototype_gfx`), so
    // a mask rectangle and the row hit boxes can never disagree.
    prototype_gfx::character_bounds(movie, character, world, time, depth)
}

/// Touch padding around a menu row, in stage pixels.  The shipped rows are
/// only the label's own bounds (≈80×16 px at 1280×720); a fingertip needs
/// more.  Rows are ≈29 px apart, so 6 px a side keeps neighbouring targets
/// disjoint.
pub const HIT_PAD: f32 = 6.0;

/// Button under a surface pixel, if any.  The hit rectangle is the drawn
/// row padded by [`HIT_PAD`], so what is tapped is what is seen (plus a
/// finger-sized margin).
pub fn hit_button<'a>(frame: &'a GfxFrame, x: f32, y: f32) -> Option<&'a GfxButton> {
    frame.buttons.iter().find(|b| {
        x >= b.rect[0] - HIT_PAD
            && x <= b.rect[2] + HIT_PAD
            && y >= b.rect[1] - HIT_PAD
            && y <= b.rect[3] + HIT_PAD
    })
}

/// Named placement under a surface pixel, if any.  The dev menu's rows,
/// buttons and arrows are all ordinary placements (synthetic rows included),
/// so one rectangle lookup covers its whole interaction model.  The
/// narrowest match wins, so a full-stage panel behind a row does not steal
/// the row's tap.
pub fn hit_rect<'a>(frame: &'a GfxFrame, x: f32, y: f32) -> Option<&'a str> {
    frame
        .rects
        .iter()
        .filter(|(_, r)| {
            x >= r[0] - HIT_PAD
                && x <= r[2] + HIT_PAD
                && y >= r[1] - HIT_PAD
                && y <= r[3] + HIT_PAD
        })
        .min_by(|a, b| {
            let area = |r: &[f32; 4]| (r[2] - r[0]).abs() * (r[3] - r[1]).abs();
            area(&a.1).total_cmp(&area(&b.1))
        })
        .map(|(name, _)| name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixtures() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype-p3d/tests/fixtures")
    }

    fn load(name: &str) -> GfxScreen {
        let dir = fixtures();
        let data = std::fs::read(dir.join(format!("{name}.gfx"))).unwrap();
        let library = std::fs::read(dir.join("fonts_latin.gfx")).unwrap();
        GfxScreen::load(name, &data, |base| std::fs::read(dir.join(format!("{base}.gfx"))).ok(), &library)
            .expect("load")
    }

    #[test]
    fn the_main_menu_draws_six_named_buttons() {
        let menu = load("protomainmenu");
        let frame = menu.frame(30, 1280.0, 720.0);
        assert!(frame.triangles > 1000, "{} triangles", frame.triangles);
        assert_eq!(frame.buttons.len(), 6);
        let mut names: Vec<&str> = frame.buttons.iter().map(|b| b.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            vec!["Continue", "Dev", "Extra", "New", "Options", "Quit"]
        );
        for b in &frame.buttons {
            assert!(b.rect[0] >= 0.0 && b.rect[2] <= 1280.0, "{:?}", b.rect);
            assert!(b.rect[1] >= 0.0 && b.rect[3] <= 720.0, "{:?}", b.rect);
            assert!(b.rect[2] > b.rect[0] && b.rect[3] > b.rect[1]);
        }
        // Hit-testing agrees with the drawn rectangles.
        let b = &frame.buttons[0];
        let cx = (b.rect[0] + b.rect[2]) * 0.5;
        let cy = (b.rect[1] + b.rect[3]) * 0.5;
        assert_eq!(hit_button(&frame, cx, cy).map(|h| &h.name), Some(&b.name));
        // A corner far from the label rows hits nothing.
        assert!(hit_button(&frame, 1279.0, 719.0).is_none());
        // The hit rectangle is padded by HIT_PAD on every side.
        let (x0, y0, x1, y1) = (b.rect[0], b.rect[1], b.rect[2], b.rect[3]);
        assert!(hit_button(&frame, x0 - HIT_PAD + 0.5, (y0 + y1) * 0.5).is_some());
        assert!(hit_button(&frame, x0 - HIT_PAD - 0.5, (y0 + y1) * 0.5).is_none());
        assert!(hit_button(&frame, (x0 + x1) * 0.5, y1 + HIT_PAD - 0.5).is_some());
        assert!(hit_button(&frame, (x0 + x1) * 0.5, y1 + HIT_PAD + 0.5).is_none());
    }

    /// On a 20:9 phone the stage is pillarboxed.  A row's hit rectangle must
    /// land where the row was drawn (stage fit applied ONCE), and a tap in
    /// the letterbox — e.g. the bottom-left corner the device report caught
    /// entering the game — must hit nothing.
    #[test]
    fn hit_rectangles_follow_the_pillarboxed_stage() {
        let menu = load("protomainmenu");
        let base = menu.frame(41, 1280.0, 720.0);
        let (w, h) = (2712.0f32, 1220.0f32);
        let phone = menu.frame(41, w, h);
        let fit = fit_stage((1280.0, 720.0), w, h);
        assert!(fit.ox > 270.0 && fit.oy.abs() < 0.01, "{fit:?}");
        let find = |f: &GfxFrame, name: &str| {
            f.buttons.iter().find(|b| b.name == name).unwrap().rect
        };
        for name in ["New", "Continue", "Options", "Extra", "Quit", "Dev"] {
            let a = find(&base, name);
            let b = find(&phone, name);
            let want = [
                fit.ox + a[0] * fit.scale,
                fit.oy + a[1] * fit.scale,
                fit.ox + a[2] * fit.scale,
                fit.oy + a[3] * fit.scale,
            ];
            for k in 0..4 {
                assert!(
                    (b[k] - want[k]).abs() < 0.75,
                    "{name} edge {k}: {} vs {want:?} ({b:?})",
                    b[k]
                );
            }
            // The row is inside the stage, never in the letterbox.
            assert!(b[0] >= fit.ox && b[2] <= fit.ox + 1280.0 * fit.scale, "{name}: {b:?}");
        }
        // Bottom-left of the surface (the reported misfire).
        assert!(hit_button(&phone, 40.0, h - 40.0).is_none());
        assert!(hit_button(&phone, fit.ox + 30.0, h - 60.0).is_none());
        // The Dev row's own centre still hits Dev.
        let dev = find(&phone, "Dev");
        let (cx, cy) = ((dev[0] + dev[2]) * 0.5, (dev[1] + dev[3]) * 0.5);
        assert_eq!(hit_button(&phone, cx, cy).map(|b| b.name.as_str()), Some("Dev"));
    }

    /// The dev screen is ordinary named placements: a tap resolves to the
    /// smallest rectangle under it, so the full-stage frame/backdrop does
    /// not swallow a row, and the row's padded edge is still a row.
    #[test]
    fn hit_rect_prefers_the_smallest_placement() {
        let mut frame = GfxFrame {
            verts: Vec::new(),
            buttons: Vec::new(),
            rects: HashMap::new(),
            triangles: 0,
            texts: 0,
        };
        frame
            .rects
            .insert("mcFrame".into(), [-160.0, -240.1, 1439.9, 959.9]);
        frame
            .rects
            .insert("devRow0".into(), [473.0, 101.8, 1090.9, 131.8]);
        frame
            .rects
            .insert("devUpArrow".into(), [761.2, 61.2, 800.7, 95.7]);
        assert_eq!(hit_rect(&frame, 600.0, 116.0), Some("devRow0"));
        assert_eq!(hit_rect(&frame, 780.0, 78.0), Some("devUpArrow"));
        // The row is padded by HIT_PAD, exactly like `hit_button`.
        assert_eq!(
            hit_rect(&frame, 600.0, 101.8 - HIT_PAD + 0.5),
            Some("devRow0")
        );
        // Just outside the row but inside the backdrop: the backdrop.
        assert_eq!(
            hit_rect(&frame, 300.0, 101.8 - HIT_PAD - 0.5),
            Some("mcFrame")
        );
        // Outside every placement: nothing.
        assert_eq!(hit_rect(&frame, 2000.0, 900.0), None);
    }

    #[test]
    fn buttons_fade_in_from_frame_zero() {
        let menu = load("protomainmenu");
        // Frame 0: every button's colour transform is alpha 0.
        for b in menu.frame(0, 1280.0, 720.0).buttons {
            assert!(b.rect[3] > b.rect[1]);
        }
        let alpha_at = |f: usize| -> u8 {
            let obj = menu
                .movie
                .frames[f]
                .iter()
                .find(|o| o.name.as_deref() == Some("mcBtnNew"))
                .expect("button");
            let v = obj.color.mul[3].clamp(0, 256) as i32;
            (v * 255 / 256) as u8
        };
        // Measured timeline (not guessed): the movie holds the buttons
        // invisible for frames 0-1 and opaque from frame 2 on.  The longer
        // fade the retail build shows is ActionScript tweening, which this
        // decoder does not execute; the display list itself is what we
        // reproduce.
        assert_eq!(alpha_at(0), 0);
        assert_eq!(alpha_at(1), 0);
        assert_eq!(alpha_at(2), 255);
        assert_eq!(alpha_at(30), 255);
        // A matrix-only move record (0x04 without 0x08) must not clear the
        // colour transform inherited from the previous frame.  Measured:
        // alpha stays 255 on every later frame even though the buttons keep
        // receiving move records.
        for f in 0..=40 {
            let want = if f < 2 { 0 } else { 255 };
            assert_eq!(alpha_at(f), want, "frame {f}");
        }
    }

    #[test]
    fn the_menu_holds_its_stopped_frame() {
        let menu = load("protomainmenu");
        // The movie's own `stop()` is at frame 41; a clock past it must not
        // advance into the transition overlay (frames 42+ fade the rows out
        // and cover the stage).
        assert_eq!(menu.movie.playhead(1e6), 41);
        for f in [0usize, 30, 41, 120, 200] {
            let frame = menu.frame(f, 1280.0, 720.0);
            assert_eq!(frame.buttons.len(), 6, "frame {f}");
        }
        // The stopped frame is the full six-row menu, not the overlay.
        let f = menu.frame(menu.movie.playhead(1e6), 1280.0, 720.0);
        assert!(f.triangles > 5_000, "{} triangles", f.triangles);
        assert!(f.texts >= 10, "{} texts", f.texts);
    }

    #[test]
    fn the_hud_draws_its_real_text() {
        let hud = load("protohud");
        let frame = hud.frame(0, 1280.0, 720.0);
        assert!(frame.texts >= 10, "{} text fields", frame.texts);
        assert!(frame.triangles > 10_000, "{} triangles", frame.triangles);
        // The HUD's stage is the full 1280x720; something must be drawn in
        // the top-left eighth where the health meter lives.
        let top_left = frame
            .verts
            .iter()
            .any(|v| v.pos[0] < -0.4 && v.pos[1] > 0.2);
        assert!(top_left);
    }

    #[test]
    fn a_16_9_stage_fits_a_wide_screen_without_stretching() {
        // The phone panel: 2712x1220 (2.22:1).  Height must bind.
        let f = fit_stage((1280.0, 720.0), 2712.0, 1220.0);
        assert!((f.scale - 1220.0 / 720.0).abs() < 1e-4, "{f:?}");
        assert!(f.oy.abs() < 1e-4);
        assert!((f.ox - (2712.0 - 1280.0 * f.scale) * 0.5).abs() < 1e-3);

        // Height-bound on that panel: the menu must not fill the width.
        let menu = load("protomainmenu");
        let frame = menu.frame(30, 2712.0, 1220.0);
        let (mut min_x, mut max_x, mut min_y, mut max_y) =
            (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for v in &frame.verts {
            min_x = min_x.min(v.pos[0]);
            max_x = max_x.max(v.pos[0]);
            min_y = min_y.min(v.pos[1]);
            max_y = max_y.max(v.pos[1]);
        }
        let kx = 1280.0 * f.scale / 2712.0;
        assert!(min_x >= -kx - 1e-3 && max_x <= kx + 1e-3, "{min_x} {max_x} vs {kx}");
        assert!(min_y >= -1.0 - 1e-3 && max_y <= 1.0 + 1e-3);
        // Circle stays a circle: one stage pixel is the same size on both axes.
        assert!((kx * 2712.0 / (f.scale) - 1280.0).abs() < 1e-2);
    }

    #[test]
    fn fitted_menu_rows_are_hit_where_they_are_drawn() {
        // The panel is 2712x1220 (2.22:1), so the 16:9 stage is height-bound
        // and centred.  The rects handed to the touch handler must travel
        // through the same fit as the vertices.
        let menu = load("protomainmenu");
        let (w, h) = (2712.0f32, 1220.0f32);
        let frame = menu.frame(30, w, h);
        let f = fit_stage((1280.0, 720.0), w, h);

        let (mut min_x, mut max_x, mut min_y, mut max_y) =
            (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for v in &frame.verts {
            min_x = min_x.min(v.pos[0]);
            max_x = max_x.max(v.pos[0]);
            min_y = min_y.min(v.pos[1]);
            max_y = max_y.max(v.pos[1]);
        }
        assert!(min_x >= -1.0 && max_x <= 1.0 && min_y >= -1.0 && max_y <= 1.0);

        for b in &frame.buttons {
            let cx = (b.rect[0] + b.rect[2]) * 0.5;
            let cy = (b.rect[1] + b.rect[3]) * 0.5;
            // The centre is inside the film area, and the hit test returns
            // this very button (padding never makes neighbours overlap).
            let inside_x = cx >= 0.0 && cx <= w;
            let inside_y = cy >= 0.0 && cy <= h;
            assert!(inside_x && inside_y, "{} rect {:?}", b.name, b.rect);
            assert_eq!(
                hit_button(&frame, cx, cy).map(|h| h.name.as_str()),
                Some(b.name.as_str()),
                "{} at ({cx}, {cy})",
                b.name
            );
            // One pixel beyond the padded rect is no longer this row.
            let just_below = b.rect[3] + HIT_PAD + 1.0;
            if just_below < h {
                assert_ne!(
                    hit_button(&frame, cx, just_below).map(|h| h.name.as_str()),
                    Some(b.name.as_str()),
                    "{} hit past its padded rect",
                    b.name
                );
            }
        }
        // The film's horizontal centre is the surface centre (no stretch):
        // the bracket's own span keeps its stage width in surface pixels.
        let bracket = frame
            .buttons
            .iter()
            .map(|b| b.rect[2] - b.rect[0])
            .fold(0.0f32, f32::max);
        assert!(bracket > 0.0 && bracket < w * 0.5, "{bracket}");
        assert!((f.ox + 1280.0 * f.scale * 0.5 - w * 0.5).abs() < 1e-2, "{f:?}");
    }

    #[test]
    fn text_can_be_replaced_with_live_values() {
        let mut hud = load("protohud");
        assert!(hud.set_text_containing("88:88:88", "<p align=\"center\"><font face=\"PrototypeDigital\" size=\"35\" color=\"#ff9614\">12:34:56</font></p>"));
        let frame = hud.frame(0, 1280.0, 720.0);
        assert!(frame.triangles > 10_000);
    }

    /// The Options page is a real movie plus two `ImportAssets2` siblings
    /// (`protooptionsoverlay.swf`, `stdoverlay.swf`).  With the siblings
    /// resolved, the settled page draws its three live `mcOptionBtn*` rows
    /// from the imported `OptionButtons` component — no synthetic content.
    ///
    /// `mcOptionBtn3` is invisible in the shipped ActionScript
    /// (`mcOptionBtn3._visible = false` in `Initialize01`), and the imported
    /// `StdOverlay` frame `STATIC_INTRO_END` (frame 87 of 157) carries the
    /// settled frame border.  Both are part of the retail state, not port
    /// additions.
    #[test]
    fn the_options_page_draws_its_imported_rows() {
        let mut page = load("protooptions");
        assert_eq!(page.movie.frame_count, 3);
        assert!(page.hide_placement("mcOptionBtn3"));
        // The row container plays `INTRO` and stops on its last frame (31).
        assert!(page.set_sprite_frame("mcOptionButtons", 31));
        assert!(page.set_sprite_frame("mcOptionBtn0", 1));
        // The hint bars ship empty; `NavigationHintInit` fills them from the
        // text bible in the retail build.
        page.set_placement_label("mcHint1", "<p align=\"right\">BACK</p>");
        page.set_placement_label("mcHint2", "<p align=\"right\">CONFIRM</p>");

        let plain = page.frame_with_overlay(2, 0, 1280.0, 720.0);
        let frame = page.frame_with_overlay(2, 87, 1280.0, 720.0);
        assert!(frame.triangles > 1000, "{} triangles", frame.triangles);
        assert!(
            frame.triangles > plain.triangles + 10,
            "settled overlay adds the frame border ({} vs {})",
            plain.triangles,
            frame.triangles
        );
        let mut rows: Vec<&str> = frame
            .buttons
            .iter()
            .map(|b| b.placement.as_str())
            .filter(|p| p.starts_with("mcOptionBtn"))
            .collect();
        rows.sort_unstable();
        assert_eq!(rows, vec!["mcOptionBtn0", "mcOptionBtn1", "mcOptionBtn2"]);
        for b in &frame.buttons {
            assert!(
                b.rect[0] >= 0.0 && b.rect[2] <= 1280.0 && b.rect[1] >= 0.0 && b.rect[3] <= 720.0,
                "{} draws outside the stage: {:?}",
                b.placement,
                b.rect
            );
        }
        // The hint bars are the page's real touch targets for Back/Confirm.
        for name in ["mcHint1", "mcHint2"] {
            assert!(
                frame.rects.contains_key(name),
                "{name} missing from {:?}",
                frame.rects.keys().collect::<Vec<_>>()
            );
        }
    }

    /// Most of the film-strip art the shipped pages place has no instance
    /// name, so `hide_path` also accepts `#<depth>` — the depth in the
    /// parent's display list.  `protovideooption.gfx` root depth 13 is the
    /// preview box (a 6-part sprite); hiding it must drop triangles, and an
    /// unknown depth must report a miss instead of silently doing nothing.
    ///
    /// [EVIDENCE: `protovideooption.gfx` root frame 0 — `d13 - char#12
    /// sprite`, `d30 - char#27 shape`]
    #[test]
    fn an_unnamed_placement_is_addressable_by_its_depth() {
        let mut screen = load("protovideooption");
        let before = screen.frame(2, 1280.0, 720.0).triangles;
        assert!(screen.hide_path("#13"), "depth 13 must resolve");
        assert!(!screen.hide_path("#99"), "depth 99 is not in the page");
        let after = screen.frame(2, 1280.0, 720.0).triangles;
        assert!(
            after < before,
            "hiding the preview box changed nothing ({before} -> {after})"
        );
    }

    /// P1-22: `protovideooption.gfx`'s `CustomInitialize02` loads
    /// `protogammaimage.gfx` into the placed-but-undefined
    /// `mcGammaImageAnchor`.  The 214 B movie is one bitmap-filled 1280x720
    /// band; once the loader puts it in the anchor clip the page must draw it.
    #[test]
    fn the_gamma_anchor_draws_the_loaded_gradient() {
        let mut screen = load("protovideooption");
        let before = screen.frame(2, 1280.0, 720.0);
        let data = std::fs::read(fixtures().join("protogammaimage.gfx")).unwrap();
        let gamma = prototype_gfx::Movie::parse(&data).expect("gamma movie");
        assert_eq!(
            screen
                .movie
                .load_into_placement("mcGammaImageAnchor", &gamma),
            1,
            "the page places one named anchor"
        );
        let after = screen.frame(2, 1280.0, 720.0);
        assert!(
            after.triangles > before.triangles,
            "loading the gradient changed nothing ({} -> {})",
            before.triangles,
            after.triangles
        );
    }
}
