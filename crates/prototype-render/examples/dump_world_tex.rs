//! Dump the world pair's sampler roster and the texture assignment the
//! runtime would compute (device-free) — block 93 diagnostic.
use prototype_render::shader::world::{world_texture_assignment, WorldPairPlan};

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        "/storage/emulated/0/Antigem/prototypeenginef.dll".to_string()
    });
    let dll = std::fs::read(&path).expect("read dll");
    let plan = WorldPairPlan::from_dll(&dll).expect("plan");
    println!("fs bindings:");
    for b in &plan.fragment_resources.bindings {
        println!("  {b:?}");
    }
    println!("sampler names:");
    let mut keys: Vec<_> = plan.fragment_names.samplers.iter().collect();
    keys.sort();
    for (k, v) in keys {
        println!("  s{k} = {v}");
    }
    println!("assignment(uploads=3) = {:?}", world_texture_assignment(&plan, 3));
    println!("assignment(uploads=1) = {:?}", world_texture_assignment(&plan, 1));
}
