//! Debug helper: print the emitted WGSL of the DLL `default` world pair.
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
    println!("wvp_register={:?} world_matrix_register={:?}", plan.wvp_register(), plan.world_matrix_register());
    println!("---- VS ----\n{}", plan.vs_wgsl);
}
