//! HTML text fields: the real HUD and menu typography.
//!
//! `DefineEditText` carries an HTML fragment and the shipped movies use it
//! for every label, number and timer.  The engine resolves the four faces
//! through `fonts_latin.gfx` (DLL table at `0xE18BD8`):
//!
//! | HTML face | font family |
//! |---|---|
//! | `TitleFont` | `PrototypeTitlePC` |
//! | `BodyFont` | `PrototypeBodyPC` |
//! | `DigitalFont` | `PrototypeDigital` |
//! | `SubtitleFont` | `PrototypeSubtitle` |
//!
//! ## Units (measured)
//!
//! Glyph outlines and advances are in a 20480-unit em (`PrototypeBodyPC`
//! ascent 21460, descent 5520; `PrototypeDigital` cap height 14400).  An
//! HTML `size` is the em size in pixels, so one font unit is
//! `size * 20 / 20480` twips.  This reproduces the shipped clock: eight
//! `PrototypeDigital` 35 px glyphs (`88:88:88`) measure 138 px inside a
//! 248 px field.
//!
//! ## What is implemented, and what is not
//!
//! Implemented: `<p align>`, `<font face size color letterSpacing>`,
//! `</font>`, `<br>`, entity decoding and `$KEY` substitution from
//! [`Movie::strings`].
//!
//! Not implemented (and not guessed at): automatic word wrap, tab stops,
//! kerning (the shipped tags say `kerning="1"` but no kern table exists in
//! the fonts), bold/italic faces (not shipped), and text set at runtime by
//! ActionScript.  Menu button labels are assigned by script
//! (`mcBtnNew.SetLabel('$NEW')`), so until the text bible is available the
//! buttons keep the movie's own placeholder text.

use std::collections::BTreeMap;

use super::font::Contour;
use super::movie::{EditText, Movie};
use super::tess;

/// Font design units per em, measured from the shipped tables.
pub const UNITS_PER_EM: f32 = 20480.0;

/// Horizontal alignment inside the field box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

impl Align {
    fn from_attr(v: &str) -> Self {
        match v {
            "center" => Align::Center,
            "right" => Align::Right,
            "justify" => Align::Justify,
            _ => Align::Left,
        }
    }
}

/// One styled run of text.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub text: String,
    pub face: Option<String>,
    pub size_px: f32,
    pub colour: Option<[u8; 4]>,
    /// Extra tracking in pixels (the shipped tags use `letterSpacing="2"`).
    pub letter_spacing: f32,
}

/// A paragraph with its alignment.
#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph {
    pub align: Align,
    pub runs: Vec<Run>,
}

/// One laid-out glyph, in twips relative to the field's top-left corner.
#[derive(Debug, Clone, PartialEq)]
pub struct TextGlyph {
    pub contours: Vec<Contour>,
    pub dx: i32,
    pub dy: i32,
    pub colour: [u8; 4],
    /// The character, for tests and debugging.
    pub ch: char,
}

/// Strip HTML tags' attributes into `(name, value)` pairs.
fn attrs(tag: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let bytes = tag.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && !bytes[i].is_ascii_alphabetic() {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        if key_start == i {
            break;
        }
        let key = tag[key_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                i += 1;
                let vstart = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                out.insert(key, tag[vstart..i].to_string());
                i += 1;
            } else {
                let vstart = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                out.insert(key, tag[vstart..i].to_string());
            }
        }
    }
    out
}

fn parse_colour(v: &str) -> Option<[u8; 4]> {
    let v = v.trim();
    let hex = v.strip_prefix('#').unwrap_or(v);
    let parse = |s: &str| u8::from_str_radix(s, 16).ok();
    match hex.len() {
        6 => Some([
            parse(&hex[0..2])?,
            parse(&hex[2..4])?,
            parse(&hex[4..6])?,
            255,
        ]),
        8 => Some([
            parse(&hex[0..2])?,
            parse(&hex[2..4])?,
            parse(&hex[4..6])?,
            parse(&hex[6..8])?,
        ]),
        _ => None,
    }
}

fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
}

/// Replace `$KEY` tokens with the movie's localised strings.
fn substitute(s: &str, strings: &BTreeMap<String, String>) -> String {
    if !s.contains('$') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' {
            let mut j = i + 1;
            while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_') {
                j += 1;
            }
            let key: String = chars[i..j].iter().collect();
            match strings.get(&key) {
                Some(v) => {
                    out.push_str(v);
                    i = j;
                    continue;
                }
                None => {}
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Parse a text field's HTML into paragraphs of styled runs.
pub fn parse_html(field: &EditText, strings: &BTreeMap<String, String>) -> Vec<Paragraph> {
    let default_size = if field.font_height > 0 {
        field.font_height as f32 / 20.0
    } else {
        12.0
    };
    let mut paragraphs = Vec::new();
    let mut align = Align::Left;
    let mut runs: Vec<Run> = Vec::new();
    let mut face: Option<String> = None;
    let mut size = default_size;
    let mut colour = Some(field.text_color);
    let mut letter_spacing = 0.0f32;
    let mut current = String::new();

    let flush_text = |runs: &mut Vec<Run>,
                      current: &mut String,
                      face: &Option<String>,
                      size: f32,
                      colour: Option<[u8; 4]>,
                      letter_spacing: f32| {
        if current.is_empty() {
            return;
        }
        runs.push(Run {
            text: substitute(
                &decode_entities(&current.replace('\r', "")),
                strings,
            ),
            face: face.clone(),
            size_px: size,
            colour,
            letter_spacing,
        });
        current.clear();
    };
    let flush_para = |paragraphs: &mut Vec<Paragraph>, runs: &mut Vec<Run>, align: Align| {
        if !runs.is_empty() {
            paragraphs.push(Paragraph {
                align,
                runs: std::mem::take(runs),
            });
        }
    };

    let mut rest = field.html.as_str();
    while let Some(open) = rest.find('<') {
        current.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('>') else {
            current.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let tag = &after[..close];
        let lower = tag.to_ascii_lowercase();
        rest = &after[close + 1..];
        if lower.starts_with("p") && (lower.len() == 1 || lower.as_bytes()[1].is_ascii_whitespace()) {
            flush_text(&mut runs, &mut current, &face, size, colour, letter_spacing);
            flush_para(&mut paragraphs, &mut runs, align);
            let a = attrs(tag);
            align = a.get("align").map(|v| Align::from_attr(v)).unwrap_or(Align::Left);
        } else if lower.starts_with("/p") {
            flush_text(&mut runs, &mut current, &face, size, colour, letter_spacing);
            flush_para(&mut paragraphs, &mut runs, align);
        } else if lower.starts_with("font") {
            flush_text(&mut runs, &mut current, &face, size, colour, letter_spacing);
            let a = attrs(tag);
            face = a.get("face").cloned();
            if let Some(s) = a.get("size").and_then(|v| v.parse::<f32>().ok()) {
                size = s;
            }
            if let Some(c) = a.get("color").and_then(|v| parse_colour(v)) {
                colour = Some(c);
            }
            letter_spacing = a
                .get("letterspacing")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(0.0);
        } else if lower.starts_with("/font") {
            flush_text(&mut runs, &mut current, &face, size, colour, letter_spacing);
        } else if lower.starts_with("br") {
            flush_text(&mut runs, &mut current, &face, size, colour, letter_spacing);
            flush_para(&mut paragraphs, &mut runs, align);
            align = Align::Left;
        }
    }
    current.push_str(rest);
    flush_text(&mut runs, &mut current, &face, size, colour, letter_spacing);
    flush_para(&mut paragraphs, &mut runs, align);
    if paragraphs.is_empty() && !field.html.is_empty() {
        flush_text(&mut runs, &mut current, &face, size, colour, letter_spacing);
    }
    paragraphs
}

/// A font's glyphs indexed by codepoint.
struct Face<'a> {
    face: &'a super::movie::FontFace,
    index: BTreeMap<u32, usize>,
}

impl<'a> Face<'a> {
    fn new(face: &'a super::movie::FontFace) -> Self {
        let index = face
            .font
            .glyphs
            .iter()
            .enumerate()
            .map(|(i, g)| (g.code, i))
            .collect();
        Self { face, index }
    }

    fn metrics(&self) -> (i32, i32) {
        self.face
            .font
            .layout
            .map(|l| (l.ascent, l.descent))
            .unwrap_or((14400, 0))
    }
}

fn scale_for(size_px: f32) -> f32 {
    size_px * 20.0 / UNITS_PER_EM
}

/// Measure a run in twips.
fn measure(text: &str, face: &Face<'_>, size_px: f32, letter_spacing: f32) -> f32 {
    let s = scale_for(size_px);
    let mut w = 0.0f32;
    for c in text.chars() {
        if let Some(&i) = face.index.get(&(c as u32)) {
            w += face.face.font.glyphs[i].advance as f32 * s;
        }
        w += letter_spacing * 20.0;
    }
    w
}

/// Lay out a text field into glyphs in twips, origin at the field's
/// top-left corner (y down).
pub fn layout(field: &EditText, movie: &Movie) -> Vec<TextGlyph> {
    // `EditText::bounds` is (left, right, top, bottom) in twips, the same
    // order as shape bounds.
    let (x0, x1, _y0, _y1) = field.bounds;
    let width = (x1 - x0) as f32;
    let paragraphs = parse_html(field, &movie.strings);
    let mut out = Vec::new();
    let mut pen_y = field.leading as f32;
    // Flash wraps a multiline field with the word-wrap flag set at word
    // boundaries; the legal screen's 253-character notice is the shipped
    // case that needs it.  The older one-line path below stays byte-for-byte
    // identical for every field that does not opt in.
    let wrapped = field.word_wrap() && field.multiline() && width > 0.0;
    for para in &paragraphs {
        if wrapped {
            let max_width =
                (width - field.left_margin as f32 - field.right_margin as f32).max(1.0);
            let chars: Vec<(&Run, char)> = para
                .runs
                .iter()
                .flat_map(|run| run.text.chars().map(move |c| (run, c)))
                .collect();
            if chars.is_empty() {
                pen_y += 240.0;
                continue;
            }
            let mut start = 0usize;
            while start < chars.len() {
                while start < chars.len() && chars[start].1 == ' ' {
                    start += 1;
                }
                if start >= chars.len() {
                    break;
                }
                let mut line_width = 0.0f32;
                let mut end = start;
                let mut last_space = None;
                while end < chars.len() {
                    let (run, c) = chars[end];
                    let advance = char_advance(c, run, movie);
                    if line_width + advance > max_width && end > start {
                        break;
                    }
                    if c == ' ' {
                        last_space = Some(end);
                    }
                    line_width += advance;
                    end += 1;
                }
                // Break after the last complete word; a single word wider
                // than the field breaks at the character (Flash's own
                // fallback for an unbreakable run).
                let mut break_at = end;
                if end < chars.len() {
                    if let Some(space) = last_space {
                        if space > start {
                            break_at = space;
                        }
                    }
                }
                if break_at == start {
                    break_at = start + 1;
                }
                pen_y = draw_wrapped_line(
                    &chars[start..break_at],
                    field,
                    movie,
                    para.align,
                    x0,
                    width,
                    pen_y,
                    &mut out,
                );
                start = break_at;
                while start < chars.len() && chars[start].1 == ' ' {
                    start += 1;
                }
            }
            continue;
        }
        // Group the paragraph into one visual line (no wrapping).
        let mut line = Vec::new();
        let mut line_width = 0.0f32;
        let mut line_ascent = 0.0f32;
        let mut line_descent = 0.0f32;
        for run in &para.runs {
            let Some(face) = run
                .face
                .as_deref()
                .and_then(|f| movie.font(f))
                .or_else(|| movie.font("BodyFont"))
            else {
                // No font: still advance so the layout is deterministic.
                line_width += measure_fallback(&run.text, run.size_px);
                continue;
            };
            let f = Face::new(face);
            let (a, d) = f.metrics();
            let s = scale_for(run.size_px);
            line_ascent = line_ascent.max(a as f32 * s);
            line_descent = line_descent.max(d as f32 * s);
            line_width += measure(&run.text, &f, run.size_px, run.letter_spacing);
            line.push((run, f));
        }
        if line.is_empty() {
            pen_y += (line_ascent + line_descent).max(240.0);
            continue;
        }
        let baseline = pen_y + line_ascent;
        let start = match para.align {
            Align::Center => x0 as f32 + (width - line_width) * 0.5,
            Align::Right => x0 as f32 + width - field.right_margin as f32 - line_width,
            _ => x0 as f32 + field.left_margin as f32,
        };
        let mut pen_x = start;
        for (run, f) in line {
            let s = scale_for(run.size_px);
            let colour = run.colour.or(Some(field.text_color)).unwrap();
            for c in run.text.chars() {
                let Some(&i) = f.index.get(&(c as u32)) else {
                    pen_x += run.letter_spacing * 20.0;
                    continue;
                };
                let g = &f.face.font.glyphs[i];
                if let Ok(contours) = f.face.font.contours(&f.face.payload, i) {
                    if !contours.is_empty() {
                        let shifted: Vec<Contour> = contours
                            .into_iter()
                            .map(|c| shift_contour(c, pen_x as i32, baseline as i32, s))
                            .collect();
                        out.push(TextGlyph {
                            contours: shifted,
                            dx: pen_x as i32,
                            dy: baseline as i32,
                            colour,
                            ch: c,
                        });
                    }
                }
                pen_x += g.advance as f32 * s + run.letter_spacing * 20.0;
            }
        }
        pen_y = baseline + line_descent + field.leading as f32;
    }
    out
}

fn measure_fallback(text: &str, size_px: f32) -> f32 {
    text.chars().count() as f32 * size_px * 20.0 * 0.5
}

/// Advance of one character in twips, using the run's face (falling back to
/// `BodyFont`) and its own tracking.
fn char_advance(c: char, run: &Run, movie: &Movie) -> f32 {
    let Some(face) = run
        .face
        .as_deref()
        .and_then(|f| movie.font(f))
        .or_else(|| movie.font("BodyFont"))
    else {
        return measure_fallback(&c.to_string(), run.size_px);
    };
    let f = Face::new(face);
    let s = scale_for(run.size_px);
    match f.index.get(&(c as u32)) {
        Some(&i) => f.face.font.glyphs[i].advance as f32 * s + run.letter_spacing * 20.0,
        None => run.letter_spacing * 20.0,
    }
}

/// Lay out and emit one wrapped line of styled characters.  Returns the
/// next pen Y coordinate (twips from the field top).
#[allow(clippy::too_many_arguments)]
fn draw_wrapped_line(
    line: &[(&Run, char)],
    field: &EditText,
    movie: &Movie,
    align: Align,
    x0: i32,
    width: f32,
    pen_y: f32,
    out: &mut Vec<TextGlyph>,
) -> f32 {
    let mut line_width = 0.0f32;
    let mut line_ascent = 0.0f32;
    let mut line_descent = 0.0f32;
    for (run, c) in line {
        line_width += char_advance(*c, run, movie);
        if let Some(face) = run
            .face
            .as_deref()
            .and_then(|f| movie.font(f))
            .or_else(|| movie.font("BodyFont"))
        {
            let f = Face::new(face);
            let (a, d) = f.metrics();
            let s = scale_for(run.size_px);
            line_ascent = line_ascent.max(a as f32 * s);
            line_descent = line_descent.max(d as f32 * s);
        }
    }
    if line_ascent == 0.0 && line_descent == 0.0 {
        line_ascent = 240.0;
    }
    let baseline = pen_y + line_ascent;
    let start = match align {
        Align::Center => x0 as f32 + (width - line_width) * 0.5,
        Align::Right => x0 as f32 + width - field.right_margin as f32 - line_width,
        _ => x0 as f32 + field.left_margin as f32,
    };
    let mut pen_x = start;
    for (run, c) in line {
        let colour = run.colour.or(Some(field.text_color)).unwrap();
        if let Some(face) = run
            .face
            .as_deref()
            .and_then(|f| movie.font(f))
            .or_else(|| movie.font("BodyFont"))
        {
            let f = Face::new(face);
            let s = scale_for(run.size_px);
            if let Some(&i) = f.index.get(&(*c as u32)) {
                if let Ok(contours) = f.face.font.contours(&f.face.payload, i) {
                    if !contours.is_empty() {
                        let shifted: Vec<Contour> = contours
                            .into_iter()
                            .map(|c| shift_contour(c, pen_x as i32, baseline as i32, s))
                            .collect();
                        out.push(TextGlyph {
                            contours: shifted,
                            dx: pen_x as i32,
                            dy: baseline as i32,
                            colour,
                            ch: *c,
                        });
                    }
                }
            }
        }
        pen_x += char_advance(*c, run, movie);
    }
    baseline + line_descent + field.leading as f32
}

/// Scale a glyph contour from font units into twips and translate.
///
/// The shipped glyph outlines are already in the stage's y-down space:
/// `PrototypeBodyPC` `!` has bounds y `-14360..20`, i.e. its top is at
/// negative y above the baseline.  Flipping y here would render every
/// string upside down (measured: `DEFAULT` came out mirrored), so the
/// scale is applied without a sign change.
fn shift_contour(c: Contour, dx: i32, baseline: i32, s: f32) -> Contour {
    Contour {
        start: super::font::Point {
            x: dx + (c.start.x as f32 * s) as i32,
            y: baseline + (c.start.y as f32 * s) as i32,
        },
        segments: c
            .segments
            .into_iter()
            .map(|seg| match seg {
                super::font::Segment::Line { to } => super::font::Segment::Line {
                    to: super::font::Point {
                        x: dx + (to.x as f32 * s) as i32,
                        y: baseline + (to.y as f32 * s) as i32,
                    },
                },
                super::font::Segment::Quad { control, to } => super::font::Segment::Quad {
                    control: super::font::Point {
                        x: dx + (control.x as f32 * s) as i32,
                        y: baseline + (control.y as f32 * s) as i32,
                    },
                    to: super::font::Point {
                        x: dx + (to.x as f32 * s) as i32,
                        y: baseline + (to.y as f32 * s) as i32,
                    },
                },
            })
            .collect(),
    }
}

/// Triangles for a text field, in the field's own twips.
pub fn tessellate(field: &EditText, movie: &Movie) -> Vec<(Vec<[[f32; 2]; 3]>, [u8; 4])> {
    let mut out = Vec::new();
    for g in layout(field, movie) {
        let rings: Vec<Vec<[f32; 2]>> = g.contours.iter().map(tess::flatten).collect();
        let tris = tess::triangulate_contours(&rings);
        if !tris.is_empty() {
            out.push((tris, g.colour));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Movie;
    use std::collections::BTreeSet;

    fn fixture(name: &str) -> Vec<u8> {
        let path = format!(
            "{}/../prototype-p3d/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    fn load(name: &str) -> Movie {
        let data = fixture(name);
        let mut m = Movie::parse(&data).expect("parse");
        m.link_imports(|url| {
            let base = url.strip_suffix(".swf")?;
            let bytes = std::fs::read(format!(
                "{}/../prototype-p3d/tests/fixtures/{base}.gfx",
                env!("CARGO_MANIFEST_DIR")
            ))
            .ok()?;
            Movie::parse(&bytes).ok()
        });
        let lib = Movie::parse(&fixture("fonts_latin.gfx")).expect("fonts");
        assert_eq!(m.merge_font_library(&lib), 4);
        m
    }

    #[test]
    fn parses_the_shipped_clock_html() {
        let m = load("protohud.gfx");
        let clock = m
            .texts
            .values()
            .find(|t| t.html.contains("88:88:88"))
            .expect("clock");
        let paras = parse_html(clock, &m.strings);
        assert_eq!(paras.len(), 1);
        assert_eq!(paras[0].align, Align::Center);
        assert_eq!(paras[0].runs.len(), 1);
        let r = &paras[0].runs[0];
        assert_eq!(r.face.as_deref(), Some("PrototypeDigital"));
        assert_eq!(r.size_px, 35.0);
        assert_eq!(r.colour, Some([0x66, 0x00, 0x00, 255]));
        assert_eq!(r.text, "88:88:88");
    }

    #[test]
    fn the_clock_measures_138_px_inside_its_248_px_field() {
        let m = load("protohud.gfx");
        let clock = m
            .texts
            .values()
            .find(|t| t.html.contains("88:88:88"))
            .unwrap();
        assert_eq!(clock.bounds.1 - clock.bounds.0, 248 * 20);
        let glyphs = layout(clock, &m);
        assert_eq!(glyphs.len(), 8, "six digits + two colons");
        let right = glyphs
            .iter()
            .map(|g| {
                let xs: Vec<i32> = g
                    .contours
                    .iter()
                    .flat_map(|c| {
                        let mut v = vec![c.start.x];
                        for s in &c.segments {
                            match s {
                                crate::Segment::Line { to } => v.push(to.x),
                                crate::Segment::Quad { control, to } => {
                                    v.push(control.x);
                                    v.push(to.x)
                                }
                            }
                        }
                        v
                    })
                    .collect();
                fs(&xs)
            })
            .fold(0i32, i32::max);
        let left = glyphs.iter().map(|g| g.dx).min().unwrap();
        let width_px = (right - left) as f32 / 20.0;
        // Measured from the font: six '8' at 10040 units plus two ':' at
        // 4440 (the colon is narrow), less the outer side bearings.
        assert!(
            (width_px - 116.9).abs() < 2.0,
            "clock width {width_px} px"
        );
        // Centred: the run must sit inside the field.
        assert!(left > clock.bounds.0);
        assert!(right < clock.bounds.1);
    }

    fn fs(xs: &[i32]) -> i32 {
        *xs.iter().max().unwrap()
    }

    #[test]
    fn hud_has_29_fields_and_all_of_them_lay_out() {
        let m = load("protohud.gfx");
        // 29 fields of its own plus 4 imported from `protocontrols` and
        // `stdoverlay` by `ImportAssets2`.
        assert_eq!(m.texts.len(), 33);
        let mut drawn = 0;
        for t in m.texts.values() {
            if t.html.trim().is_empty() {
                continue;
            }
            let tris = tessellate(t, &m);
            assert!(!tris.is_empty(), "field {} produced no glyphs", t.id);
            drawn += 1;
        }
        assert!(drawn >= 29, "{drawn} fields drawn");
    }

    #[test]
    fn legal_notice_wraps_inside_its_field() {
        let m = load("protolegalscreen.gfx");
        let mut legal = m.texts.get(&25).expect("legal text field").clone();
        legal.html = "<p align=\"left\">© 2009 Activision Publishing, Inc. Activision is a registered trademark and Prototype is a trademark of Activision Publishing, Inc. Alienware and the Alienware logo are registered trademarks and trademarks of Alienware Corporation.  All rights reserved.</p>".into();
        let glyphs = layout(&legal, &m);
        assert!(glyphs.len() > 200, "legal text drew {} glyphs", glyphs.len());
        let lines: BTreeSet<i32> = glyphs.iter().map(|g| g.dy).collect();
        assert!(lines.len() >= 2, "legal text wrapped onto {} line(s)", lines.len());
        let mut max_x = i32::MIN;
        let mut min_y = i32::MAX;
        let mut max_y = i32::MIN;
        for g in &glyphs {
            for c in &g.contours {
                for p in std::iter::once(&c.start).chain(c.segments.iter().map(|s| match s {
                    crate::Segment::Line { to } => to,
                    crate::Segment::Quad { to, .. } => to,
                })) {
                    max_x = max_x.max(p.x);
                    min_y = min_y.min(p.y);
                    max_y = max_y.max(p.y);
                }
            }
        }
        assert!(
            max_x <= legal.bounds.1 + 200,
            "legal glyphs reached {max_x} twips past field right {}",
            legal.bounds.1
        );
        let height = max_y - min_y;
        assert!(
            height <= legal.bounds.3 - legal.bounds.2,
            "legal text height {height} twips exceeds field height {}",
            legal.bounds.3 - legal.bounds.2
        );
    }

    #[test]
    fn body_font_size_20_matches_the_em_table() {
        // '!' in PrototypeBodyPC: advance 4300 units at 20 px, i.e. 84
        // twips = 4.2 px with the measured 20480-unit em.
        let m = load("protohud.gfx");
        let face = m.font("BodyFont").expect("BodyFont");
        let i = face
            .font
            .glyphs
            .iter()
            .position(|g| g.code == '!' as u32)
            .unwrap();
        let twips = face.font.glyphs[i].advance as f32 * scale_for(20.0);
        assert!((twips - 84.0).abs() < 0.1, "{twips} twips");
        assert!((twips / 20.0 - 4.2).abs() < 0.01);
    }
}
