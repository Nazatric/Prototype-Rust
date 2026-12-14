fn main() {
    let mut args = std::env::args().skip(1);
    let art = args.next().unwrap();
    let mut file = std::fs::File::open(&art).unwrap();
    let (_h, entries) = prototype_rcf::parse_directory(&mut file).unwrap();
    for want in args {
        let h = prototype_rcf::hash_name(&want);
        match entries.iter().find(|e| e.name_hash == h) {
            Some(e) => println!("{want}: FOUND @ {}", e.file_offset),
            None => println!("{want}: absent"),
        }
    }
}
