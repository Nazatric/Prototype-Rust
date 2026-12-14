use prototype_save::retail::parse_profile;

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/storage/emulated/0/Antigem/Saves/profile.bin".into());
    let bytes = std::fs::read(&path).expect("profile");
    let save = parse_profile(&bytes).expect("parse");
    for e in &save.inner().unwrap().entries {
        if let Some(name) = e.known_name() {
            let v = if e.flags != 2 && e.width == 4 {
                i32::from_le_bytes(e.value[..4].try_into().unwrap()).to_string()
            } else {
                format!("{:?}", e.as_c_str())
            };
            println!("{name:44} {v}");
        }
    }
}
