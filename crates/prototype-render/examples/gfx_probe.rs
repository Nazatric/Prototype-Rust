//! Dump a shipped GFx movie's structure as text — the cheap way to answer
//! "what is in this page, and where does it stop?".
//!
//! ```sh
//! cargo run -p prototype-render --example gfx_probe -- protostart.gfx
//! cargo run -p prototype-render --example gfx_probe -- protomissionselect.gfx 0,10,20
//! ```
//!
//! Prints the stage, frame count/rate, the `stop()` frame and labels, every
//! text field (with its literal HTML), every external image name, and the
//! root display list of the frames given (default: 0, the stop frame, the
//! last frame).

use std::path::{Path, PathBuf};

use prototype_gfx::Movie;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype-p3d/tests/fixtures")
}

fn load_movie(fix: &Path, name: &str) -> Movie {
    let data = std::fs::read(fix.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut m = Movie::parse(&data).unwrap_or_else(|e| panic!("{name}: {e}"));
    m.link_imports(|url| {
        let base = url.strip_suffix(".swf")?;
        let bytes = std::fs::read(fix.join(format!("{base}.gfx"))).ok()?;
        Movie::parse(&bytes).ok()
    });
    let lib = std::fs::read(fix.join("fonts_latin.gfx")).expect("fonts_latin.gfx");
    let lib = Movie::parse(&lib).expect("fonts_latin");
    m.merge_font_library(&lib);
    m
}

fn find_named(m: &Movie, want: &str, where_: &str, depth: usize) -> usize {
    let mut hits = 0usize;
    let mut lists: Vec<(String, Vec<prototype_gfx::PlacedObject>)> = Vec::new();
    if depth == 0 {
        for (i, f) in m.frames.iter().enumerate() {
            lists.push((format!("{where_} frame {i}"), f.clone()));
        }
    } else {
        for f in &m.frames {
            for o in f {
                if let Some(sp) = m.sprites.get(&o.character) {
                    for (i, sf) in sp.frames.iter().enumerate() {
                        lists.push((format!("{where_} sprite {} frame {i}", o.character), sf.clone()));
                    }
                }
            }
        }
    }
    for (label, list) in &lists {
        for o in list {
            if o.name.as_deref() == Some(want) {
                hits += 1;
                println!("  {label}: char {} (sprite={})", o.character, m.sprites.contains_key(&o.character));
                if let Some(sp) = m.sprites.get(&o.character) {
                    for (i, f) in sp.frames.iter().enumerate() {
                        for c in f {
                            let t = m.texts.get(&c.character);
                            println!(
                                "    sprite frame {i}: char {} text={:?} name={:?}",
                                c.character,
                                t.map(|t| t.html.as_str()),
                                c.name
                            );
                        }
                    }
                }
            }
        }
    }
    if depth < 2 {
        hits += find_named(m, want, where_, depth + 1);
    }
    hits
}

fn main() {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "protostart.gfx".to_string());
    let fix = fixtures();
    let m = load_movie(&fix, &name);

    println!("{name}: stage {}x{}, {} frame(s) @ {:.0} fps", m.stage.0, m.stage.1, m.frame_count, m.frame_rate);
    println!(
        "  stop_frame: {:?}, labels: {:?}, skipped shapes: {}",
        m.stop_frame,
        m.labels,
        m.skipped_shapes.len()
    );
    println!(
        "  {} shape(s), {} sprite(s), {} text(s), {} image(s), {} export(s), {} import(s)",
        m.shapes.len(),
        m.sprites.len(),
        m.texts.len(),
        m.images.len(),
        m.exports.len(),
        m.imports.len()
    );
    for s in &m.skipped_shapes {
        println!("  skipped shape id {} tag {:#06x} len {}", s.id, s.tag_code, s.len);
    }
    for (id, img) in &m.images {
        println!("  image {id}: {}", img.file);
    }
    for (id, t) in &m.texts {
        println!(
            "  text {id}: var={:?} box=({}, {}, {}, {}) html={:?} color={:?}",
            t.variable, t.bounds.0, t.bounds.1, t.bounds.2, t.bounds.3, t.html, t.text_color
        );
    }
    for (id, s) in &m.sprites {
        let stop = s.stop.map(|v| v.to_string()).unwrap_or_else(|| "-".to_string());
        println!("  sprite {id}: {} frame(s), stop={stop}", s.frames.len());
    }

    // Which placements carry a given instance name, at any depth, and which
    // text fields live inside them — the path the retail ActionScript
    // addresses (`mcStart.txtLabel.text = mStartString`).
    let mut find = args.next().filter(|a| {
        // A frame list (`0,41,200`) is not a placement name; treating it as
        // one silently swallowed the argument once already.
        !a.contains(',') && !a.chars().all(|c| c.is_ascii_digit())
    });
    if find.as_deref() == Some("--") {
        find = args.next();
    }
    if let Some(want) = find {
        let hits = find_named(&m, &want, "root", 0);
        println!("  {hits} placement(s) named {want:?}");
        return;
    }

    let mut frames: Vec<usize> = match args.next() {
        Some(list) => list
            .split(',')
            .filter_map(|v| v.trim().parse::<usize>().ok())
            .collect(),
        None => {
            let mut v = vec![0usize];
            if let Some(stop) = m.stop_frame {
                v.push(stop);
            }
            v.push(m.frame_count.saturating_sub(1) as usize);
            v.dedup();
            v
        }
    };
    frames.sort_unstable();
    for f in frames {
        let Some(list) = m.frames.get(f) else {
            println!("  frame {f}: out of range");
            continue;
        };
        println!("  frame {f}: {} root object(s)", list.len());
        for o in list {
            println!(
                "    depth {:>3} char {:>5} name {:?} t=({:.1},{:.1}) px scale=({:.3},{:.3})",
                o.depth,
                o.character,
                o.name,
                o.matrix.tx as f32 / 20.0,
                o.matrix.ty as f32 / 20.0,
                o.matrix.a as f32 / 65536.0,
                o.matrix.d as f32 / 65536.0
            );
        }
    }
}
