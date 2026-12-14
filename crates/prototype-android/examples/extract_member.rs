fn main() {
    let mut args = std::env::args().skip(1);
    let art = args.next().unwrap();
    let name = args.next().unwrap();
    let out = args.next().unwrap();
    let mut file = std::fs::File::open(&art).unwrap();
    let (_h, entries) = prototype_rcf::parse_directory(&mut file).unwrap();
    let h = prototype_rcf::hash_name(&name);
    let e = entries.iter().find(|e| e.name_hash == h).expect("member");
    let bytes = prototype_rcf::read_member_payload(&mut file, e).unwrap();
    std::fs::write(&out, &bytes).unwrap();
    println!("{name}: {} B -> {out}", bytes.len());
}
