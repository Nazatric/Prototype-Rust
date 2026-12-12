//! Compare the raw (unlinked) and linked HUD frame statistics — the canvas
//! test renders the raw parse, the offline examples render the linked one.

fn main() {
    let path = format!(
        "{}/../prototype-p3d/tests/fixtures/protohud.gfx",
        env!("CARGO_MANIFEST_DIR")
    );
    let data = std::fs::read(&path).expect("protohud.gfx");
    let mut m = prototype_gfx::Movie::parse(&data).expect("parse");
    // Per-root-object triangle counts on the raw movie.
    let roots = m.frames[0].clone();
    let all = m.frames.clone();
    for o in &roots {
        m.frames = vec![vec![o.clone()]];
        let (_, st) = prototype_gfx::canvas::render_frame(&m, 0, 0.5);
        if st.triangles > 0 {
            println!(
                "  raw root d{} {:24} char#{:<5} -> {} tris",
                o.depth,
                o.name.as_deref().unwrap_or("-"),
                o.character,
                st.triangles
            );
        }
    }
    m.frames = all;
    let (_, raw) = prototype_gfx::canvas::render_frame(&m, 0, 0.5);
    println!("raw:    {raw:?}");
    for o in &m.frames[0] {
        let b = prototype_gfx::character_bounds(&m, o.character, &o.matrix, 0, 1);
        let kind = if m.shapes.contains_key(&o.character) {
            "shape"
        } else if m.sprites.contains_key(&o.character) {
            "sprite"
        } else if m.texts.contains_key(&o.character) {
            "text"
        } else if m.images.contains_key(&o.character) {
            "image"
        } else {
            "import"
        };
        println!(
            "  d{} {:20} char#{:<6} {kind:6} clip={:?} alpha={} bounds={:?}",
            o.depth,
            o.name.as_deref().unwrap_or("-"),
            o.character,
            o.clip_depth,
            o.color.mul[3],
            b
        );
    }

    let fix = format!("{}/../prototype-p3d/tests/fixtures", env!("CARGO_MANIFEST_DIR"));
    let linked = m.link_imports(|url| {
        let base = url.strip_suffix(".swf")?;
        let bytes = std::fs::read(format!("{fix}/{base}.gfx")).ok()?;
        prototype_gfx::Movie::parse(&bytes).ok()
    });
    let (_, l) = prototype_gfx::canvas::render_frame(&m, 0, 0.5);
    println!("linked: {l:?} ({linked} imports)");
    let roots = m.frames[0].clone();
    let all = m.frames.clone();
    for o in &roots {
        m.frames = vec![vec![o.clone()]];
        let (_, st) = prototype_gfx::canvas::render_frame(&m, 0, 0.5);
        if st.triangles > 0 {
            println!(
                "  linked root d{} {:24} char#{:<5} -> {} tris",
                o.depth,
                o.name.as_deref().unwrap_or("-"),
                o.character,
                st.triangles
            );
        }
    }
    m.frames = all;
}
