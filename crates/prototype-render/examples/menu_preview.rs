//! Offline proof of the composed main menu: the shipped `protomainmenu.gfx`
//! frame 41, the shipped UI atlas, and the strings retail ActionScript
//! assigns (screen name, row labels, the selected row).
//!
//! ```sh
//! cargo run --release -p prototype-render --example menu_preview -- \
//!     /storage/emulated/0/Antigem /tmp/out 41 0 Continue
//! ```
//!
//! This is the same `Movie` + `ImageAtlas` + label overrides the device
//! path uses, drawn through `canvas::render_frame_with_atlas_labels`, so it
//! shows what the phone shows without building an APK.

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};

use prototype_gfx::canvas;
use prototype_gfx::Movie;
use prototype_render::ui_bitmaps;

const BANKS: [&str; 3] = [
    r"art\hud\fe_ingame.p3d.rz",
    r"art\hud\fe_permanent.p3d.rz",
    r"art\hud\fe_frontend.p3d.rz",
];
const IMAGE_TABLE: &str = r"art\hud\fe_resourcetable.p3d.rz";
const TEXT_BIBLE: &str = r"art\hud\fe_textbible.p3d.rz";

fn member(file: &mut File, entries: &[prototype_rcf::RcfDirEntry], name: &str) -> Option<Vec<u8>> {
    let want = prototype_rcf::hash_name(name);
    let entry = entries.iter().find(|e| e.name_hash == want)?;
    prototype_rcf::read_member_payload(file, entry).ok()
}

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype-p3d/tests/fixtures")
}

fn load_menu(fix: &Path) -> Movie {
    let data = std::fs::read(fix.join("protomainmenu.gfx")).expect("protomainmenu.gfx");
    let mut m = Movie::parse(&data).expect("parse");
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

fn main() {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(args.next().unwrap_or_else(|| "/storage/emulated/0/Antigem".into()));
    let out = PathBuf::from(args.next().unwrap_or_else(|| "/tmp".into()));
    let frame: usize = args.next().and_then(|v| v.parse().ok()).unwrap_or(41);
    let overlay: usize = args.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let selected = args.next().unwrap_or_else(|| "Continue".into());
    std::fs::create_dir_all(&out).expect("out dir");

    let fix = fixtures();
    let menu = load_menu(&fix);

    let mut file = File::open(root.join("art.rcf")).expect("art.rcf");
    let (_h, entries) = prototype_rcf::parse_directory(&mut file).expect("art.rcf directory");
    let mut banks = Vec::new();
    for name in BANKS {
        banks.push(member(&mut file, &entries, name).expect("bank"));
    }
    let aliases = member(&mut file, &entries, IMAGE_TABLE)
        .map(|b| ui_bitmaps::parse_shared_images(&b))
        .unwrap_or_default();
    let refs: Vec<&[u8]> = banks.iter().map(|b| b.as_slice()).collect();
    let (atlas, stats) = ui_bitmaps::build_atlas(&refs, &aliases, 4096);
    println!(
        "atlas {}x{}: {} decoded, {} aliased, {} skipped, {} failed",
        atlas.width,
        atlas.height,
        stats.decoded,
        stats.aliased,
        stats.skipped,
        stats.failed.len()
    );

    // The strings: the text bible for the labels, the reference layout for
    // the header.  Retail ActionScript assigns all of these at runtime.
    let mut labels: HashMap<String, String> = HashMap::new();
    let mut bible_ok = 0;
    if let Some(bytes) = member(&mut file, &entries, TEXT_BIBLE) {
        if let Ok(set) = prototype_p3d::textbible::TextBibleSet::parse(&bytes) {
            if let Some(bible) = set.default_language() {
                for (row, key) in [
                    ("mcBtnNew", "NEW"),
                    ("mcBtnContinue", "CONTINUE"),
                    ("mcBtnOptions", "OPTIONS"),
                    ("mcBtnExtra", "EXTRAS"),
                    ("mcBtnQuit", "QUIT"),
                ] {
                    if let Some(v) = bible.get(key) {
                        labels.insert(row.to_string(), format!("<p align=\"left\">{v}</p>"));
                        bible_ok += 1;
                    }
                }
                println!("bible {}: {bible_ok} row labels", bible.language);
            }
        }
    }
    labels.insert("mcBtnDev".into(), "<p align=\"left\">DEV MENU</p>".into());
    labels.insert(
        "mcScreenName".into(),
        "<p align=\"left\">MAIN MENU</p>".into(),
    );
    // The selected row is bracketed and brighter, exactly as the retail
    // screenshot shows it (`[CONTINUE]`); the movie's own field is #c80000.
    let key = format!("mcBtn{selected}");
    if let Some(v) = labels.get(&key).cloned() {
        let text = v
            .trim_start_matches("<p align=\"left\">")
            .trim_end_matches("</p>");
        labels.insert(
            key,
            format!(
                "<p align=\"left\"><font color=\"#ffae2e\">[{text}]</font></p>"
            ),
        );
    }

    let (canvas, st) = canvas::render_frame_with_atlas_labels(
        &menu, frame, overlay, 1.0, &atlas, &labels,
    );
    let path = out.join(format!("menu-preview-f{frame}-ov{overlay}.png"));
    std::fs::write(&path, canvas.to_png()).expect("write png");
    println!(
        "wrote {} ({}x{}): {} bitmap shapes, {} texts, {} triangles",
        path.display(),
        canvas.width,
        canvas.height,
        st.textured,
        st.texts,
        st.triangles
    );
}
