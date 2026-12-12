//! Print the shipped mission registry (name → district) in registration
//! order, exactly as `AddValidMission` registers it.
//!
//! ```sh
//! cargo run -p prototype-engine --example mission_list -- /storage/emulated/0/Prototype/scripts.rcf
//! ```

use prototype_engine::missions_load::find_mission_members;
use prototype_engine::runtime::run_mission_script;
use prototype_lua::Lua51File;
use prototype_rcf::RcfArchive;

fn main() {
    let path = std::env::args().nth(1).expect("scripts.rcf path");
    let data = std::fs::read(&path).expect("read archive");
    let arc = RcfArchive::parse(&data).expect("parse archive");
    let members = find_mission_members(&arc);
    println!("{path}: {} member(s) with AddValidMission", members.len());
    let idx = members.first().copied().expect("no mission chunk");
    let payload = arc.payload(&arc.entries[idx]).expect("payload");
    let file = Lua51File::parse(payload).expect("Lua51");
    let sys = run_mission_script(&file).expect("run mission script");
    println!("{} missions, zones {:?}", sys.len(), sys.zones());
    for (i, m) in sys.missions.iter().enumerate() {
        println!("  {i:2}  {:<28} {}", m.name, m.district);
    }
}
