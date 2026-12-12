//! Decode the shipped UI artwork and prove it end to end, offline.
//!
//! ```sh
//! cargo run -p prototype-render --example ui_atlas -- \
//!     /storage/emulated/0/Antigem catalogs
//! ```
//!
//! Reads the four `art.rcf` members the front-end needs, builds the atlas
//! (`fe_ingame` + `fe_permanent` + `fe_frontend` images, `SharedImageTable`
//! aliases), writes `ui-atlas.png`, then renders the real menu and HUD with
//! `render_frame_with_atlas` — the same decode the device GPU path uploads.
//! Prints measured counts, dimensions, timings and the number of fills that
//! got a real texture instead of the placeholder.

use std::fs::File;
use std::path::{Path, PathBuf};

use prototype_gfx::{canvas, Canvas, Movie};
use prototype_render::ui_bitmaps;
use prototype_rcf::{hash_name, parse_directory, read_member_payload, RcfDirEntry};

const MEMBERS: [&str; 4] = [
    r"art\hud\fe_ingame.p3d.rz",
    r"art\hud\fe_permanent.p3d.rz",
    r"art\hud\fe_frontend.p3d.rz",
    r"art\hud\fe_resourcetable.p3d.rz",
];

fn member(file: &mut File, entries: &[RcfDirEntry], name: &str) -> Result<Vec<u8>, String> {
    let want = hash_name(name);
    let entry = entries
        .iter()
        .find(|e| e.name_hash == want)
        .ok_or_else(|| format!("{name}: not in archive"))?;
    read_member_payload(file, entry).map_err(|e| format!("{name}: {e}"))
}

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

fn save(out: &Path, name: &str, c: &Canvas) {
    let path = out.join(name);
    std::fs::write(&path, c.to_png()).expect("write png");
    println!("  wrote {} ({}x{}), {} B", path.display(), c.width, c.height, c.rgba.len());
}

fn main() {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(
        args.next().unwrap_or_else(|| "/storage/emulated/0/Antigem".to_string()),
    );
    let out = PathBuf::from(args.next().unwrap_or_else(|| "catalogs".to_string()));
    std::fs::create_dir_all(&out).expect("create output dir");

    let mut file = File::open(root.join("art.rcf")).expect("art.rcf");
    let (_head, entries) = parse_directory(&mut file).expect("art.rcf directory");
    println!("art.rcf: {} members", entries.len());

    let started = std::time::Instant::now();
    let mut banks = Vec::new();
    for name in &MEMBERS[..3] {
        let bytes = member(&mut file, &entries, name).expect("bank member");
        println!("  {name}: {} B decompressed", bytes.len());
        banks.push(bytes);
    }
    let table = member(&mut file, &entries, MEMBERS[3]).expect("resourcetable");
    let aliases = ui_bitmaps::parse_shared_images(&table);
    println!(
        "  {}: {} SharedImageTable aliases",
        MEMBERS[3],
        aliases.len()
    );

    let refs: Vec<&[u8]> = banks.iter().map(|b| b.as_slice()).collect();
    let (atlas, stats) = ui_bitmaps::build_atlas(&refs, &aliases, 4096);
    let elapsed = started.elapsed();
    println!(
        "atlas: {}x{} ({} B RGBA), {} decoded / {} found, {} aliased, {} skipped, {} failed, {} B intermediate, {:?}",
        atlas.width,
        atlas.height,
        atlas.rgba.len(),
        stats.decoded,
        stats.found,
        stats.aliased,
        stats.skipped,
        stats.failed.len(),
        stats.rgba_bytes,
        elapsed
    );
    for f in stats.failed.iter().take(5) {
        println!("  failed: {f}");
    }
    if !stats.unresolved_aliases.is_empty() {
        println!(
            "  unresolved aliases ({}): {:?}",
            stats.unresolved_aliases.len(),
            stats.unresolved_aliases
        );
    }

    // Every image name the 27 shipped movies fill with must resolve: a real
    // bank chunk or a `SharedImageTable` alias of one.  This is the count
    // that matters (the alias table always carries leftovers).
    let fix = fixtures();
    let (mut names, mut missing, mut movies) = (0usize, Vec::new(), 0usize);
    let mut dir: Vec<_> = std::fs::read_dir(&fix)
        .expect("fixtures")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "gfx"))
        .collect();
    dir.sort();
    for path in &dir {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let m = load_movie(&fix, &name);
        if m.images.is_empty() {
            continue;
        }
        movies += 1;
        for img in m.images.values() {
            names += 1;
            if atlas.entry(&img.file).is_none() {
                missing.push(format!("{name}: {}", img.file));
            }
        }
    }
    println!(
        "  movie image names: {names} across {movies} movies, {} unresolved",
        missing.len()
    );
    for m in missing.iter().take(10) {
        println!("    unresolved: {m}");
    }
    let atlas_canvas = Canvas {
        width: atlas.width as usize,
        height: atlas.height as usize,
        rgba: atlas.rgba.clone(),
    };
    save(&out, "ui-atlas.png", &atlas_canvas);

    // Individual images, for comparison against the retail reference PNGs
    // (`Saved/Import/HealthHUD/*.png`, `PowerWheel/PowerWheelIcons.png`).
    // The mapping is the retail `Tools/prepare_health_hud.mjs` one.
    for name in [
        "protohud__IF0.dds",
        "protohud__I10B.dds",
        "protohud__I109.dds",
        "protohud__I101.dds",
        "protohud__I46.dds",
        "protohud__I34.dds",
        "protohud__I38.dds",
        "protohud__I36.dds",
        "protohud__I3E.dds",
        "protohud__I3C.dds",
        "protomainmenu__I1.dds",
        "protomainmenu__I9.dds",
        "protomainmenu__I12.dds",
        "protomainmenu__I18.dds",
        "protomainmenu__I6.dds",
        "protomainmenu__I25.dds",
        "protomainmenu__I1F.dds",
        "protohud__I2C.dds",
        "protohud__I31.dds",
    ] {
        let Some(entry) = atlas.entry(name) else {
            println!("  {name}: not in atlas");
            continue;
        };
        let e = entry;
        let (x0, y0) = (
            (e.u0 * atlas.width as f32).round() as usize,
            (e.v0 * atlas.height as f32).round() as usize,
        );
        let (w, h) = (e.width as usize, e.height as usize);
        let mut rgba = vec![0u8; w * h * 4];
        for y in 0..h {
            let src = ((y0 + y) * atlas.width as usize + x0) * 4;
            rgba[y * w * 4..(y + 1) * w * 4]
                .copy_from_slice(&atlas.rgba[src..src + w * 4]);
        }
        let c = Canvas { width: w, height: h, rgba };
        let file = format!("ui-image-{name}");
        save(&out, &file, &c);
    }

    // The overlay intro: `mcOverlay` is stopped on frame 0 in the file;
    // retail ActionScript plays it.  Render a sweep so we can see which
    // frame holds the menu's frame/border art.
    {
        let fix = fixtures();
        let m = load_movie(&fix, "protomainmenu.gfx");
        for ov in [0usize, 10, 20, 30, 40, 60, 80, 120, 156] {
            let (c, _st) = canvas::render_frame_with_atlas_overlay(&m, 41, ov, 1.0, &atlas);
            save(&out, &format!("ui-mainmenu-ov{ov}.png"), &c);
        }
        for f in [42usize, 45, 60, 90, 120] {
            let (c, _st) = canvas::render_frame_with_atlas_overlay(&m, f, 0, 1.0, &atlas);
            save(&out, &format!("ui-mainmenu-f{f}.png"), &c);
        }
    }

    // The offline proofs: the same atlas the GPU path samples.
    let fix = fixtures();
    for (movie, frame, png) in [
        ("protomainmenu.gfx", 41usize, "ui-mainmenu-textured.png"),
        // Retail ActionScript scales/positions the minimap's `map` sprite
        // and clips it with a mask; the design-time placement is 683x1364
        // px and floods the left half of the screen.  Hidden until the mask
        // + minimap feed exist (see `FrontEnd::load`).
        ("protohud.gfx", 0, "ui-hud-textured.png"),
        ("protostart.gfx", 0, "ui-start-frame0.png"),
        ("protostart.gfx", 54, "ui-start-frame54.png"),
        ("protostart.gfx", 30, "ui-start-frame30.png"),
        ("stdframe.gfx", 0, "ui-stdframe-frame0.png"),
        ("stdframe.gfx", 58, "ui-stdframe-frame58.png"),
        ("stdoverlay.gfx", 0, "ui-stdoverlay-frame0.png"),
    ] {
        let mut m = load_movie(&fix, movie);
        if movie == "protohud.gfx" {
            // Retail ActionScript scales/positions the minimap's `map`
            // sprite (683x1364 px design-time) and clips it with the mask at
            // depth 4.  No minimap feed exists yet, so the design-time
            // placement is removed exactly as `FrontEnd::load` does.
            m.remove_placement("map");
        }
        let resolved = m
            .images
            .values()
            .filter(|i| atlas.entry(&i.file).is_some())
            .count();
        let (c, st) = canvas::render_frame_with_atlas(&m, frame, 1.0, &atlas);
        println!(
            "{movie} frame {frame}: {} of {} external images in the atlas, {} textures, {} triangles, {} texts",
            resolved,
            m.images.len(),
            st.textured,
            st.triangles,
            st.texts
        );
        save(&out, png, &c);
        if png.starts_with("ui-hud") {
            let (plain, _) = canvas::render_frame(&m, frame, 1.0);
            save(&out, "ui-hud-untextured.png", &plain);
        }
    }
}
