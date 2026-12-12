//! Debug helper: print the world pair's CTAB names by register (both stages).
use prototype_render::shader::world::WorldPairPlan;

fn main() {
    let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("prototype-bin")
        .join("tests")
        .join("fixtures");
    let vs = std::fs::read(base.join("dll_default_vp_e34e60.sm30")).unwrap();
    let fs = std::fs::read(base.join("dll_default_fp_e3b308.sm30")).unwrap();
    let plan = WorldPairPlan::from_blobs(&vs, &fs).unwrap();
    for (stage, names) in [("VS", &plan.vertex_names), ("FS", &plan.fragment_names)] {
        println!("---- {stage} floats ----");
        for (r, n) in &names.floats {
            println!("c{r:<3} x{:<2} {n}", names.spans.get(r).copied().unwrap_or(1));
        }
        println!("---- {stage} bools ----");
        for (r, n) in &names.bools {
            println!("b{r:<3} {n}");
        }
        println!("---- {stage} samplers ----");
        for (r, n) in &names.samplers {
            println!("s{r:<3} {n}");
        }
    }
}
