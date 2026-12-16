//! Retail save-directory mapping: 20 numbered slots plus the profile.
//!
//! The PC build keeps its saves in a flat directory:
//!
//! ```text
//! <save dir>\slot-A.bin .. slot-T.bin   indices 0..19
//! <save dir>\profile.bin                profile sentinel index 20
//! ```
//!
//! Evidence in `prototypeenginef.dll` (image base `0x1000_0000`):
//!
//! * `fcn.108745a0` builds `<dir>\slot-%c.bin` with the character
//!   `'A' + index` (`0x41 + index`), unless `index == [0x113169cc]`, in
//!   which case it builds `<dir>\profile.bin`.
//! * The platform storage-config initializer (`0x104e3000`, reached via
//!   the platform singleton vtable at `[0x110a0f44]` → `0x1126eed0` →
//!   vtable +0x20 `0x100061c7`) sets `settings+0x74c..`:
//!   `+0x00 = 0`, `+0x04 = 0x14` (20 slots, copied to globals
//!   `[0x1131671c]` and `[0x113169cc]`), `+0x08 = 0x4000` (slot body
//!   capacity), `+0x0c = 0x1400` (profile body capacity), the UTF-16
//!   product title `[PROTOTYPE]™` at `+0x10`, and the save directory
//!   (256-byte narrow string) at `+0x50`.  The directory is
//!   `<CSIDL_PERSONAL>\Prototype` (`SHGetFolderPathA` CSIDL 5 =
//!   `My Documents`, then the literal `\Prototype`), falling back to
//!   `Player Data` when the shell call fails.
//! * `FUN_108750e0` walks `0..[0x1131671c]` slot indices calling
//!   `fcn.108748a0` (header reader) and appends a `NewDataSlot` display
//!   entry for the first unused index.
//!
//! This module adds the directory mapping on top of [`crate::retail`]:
//! scan the save directory, classify every slot as empty, valid or
//! corrupt, expose the decoded summary (name, difficulty, counter and
//! the `Proto_Save_NextStoryMission` value when the inner table parses),
//! pick the newest valid slot for Continue, and find the first free slot
//! for `NewDataSlot`.
//!
//! The retail engine's own default-selection calculation
//! (`GetDefaultSelection`) has not been decoded yet, so "newest = highest
//! save counter" is the port's documented policy
//! `[UNVERIFIED_HYPOTHESIS]`.

use std::path::{Path, PathBuf};

use crate::retail::{
    self, RetailKind, RetailSave, HEADER_LEN, NAME_LEN, DIFFICULTY_LEN, COUNTER_OFF,
};

/// Number of save slots (`settings+0x750`, copied to `[0x1131671c]`).
pub const SAVE_SLOT_COUNT: u8 = 20;
/// Profile sentinel index (`settings+0x750`, copied to `[0x113169cc]`).
pub const PROFILE_SLOT_INDEX: u8 = 20;
/// First slot's filename letter (`'A' + index`, `0x41 + index`).
pub const FIRST_SLOT_LETTER: u8 = b'A';
/// Inner-table key for the next story mission (`Proto_Save_NextStoryMission`).
pub const MISSION_KEY: u64 = 0x01df_e015_9013_4b99;

/// File name for slot index `0..=20`:
/// `slot-A.bin` … `slot-T.bin` for `0..19`, `profile.bin` for `20`.
/// Returns `None` outside that range.
pub fn slot_filename(index: u8) -> Option<String> {
    match index {
        0..=19 => Some(format!(
            "slot-{}.bin",
            (FIRST_SLOT_LETTER + index) as char
        )),
        PROFILE_SLOT_INDEX => Some("profile.bin".to_string()),
        _ => None,
    }
}

/// Full path of slot `index` inside `dir`; the OS path separator is used
/// (the engine's Win32 code joins with `\`).
pub fn slot_path(dir: &Path, index: u8) -> Option<PathBuf> {
    slot_filename(index).map(|name| dir.join(name))
}

/// One valid retail save file found while scanning the directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotInfo {
    /// Slot index `0..=19`, or [`PROFILE_SLOT_INDEX`] for `profile.bin`.
    pub index: u8,
    /// Path the file was read from.
    pub path: PathBuf,
    /// The validated retail container (header + fixed-size body).
    pub save: RetailSave,
    /// `Proto_Save_NextStoryMission` when the inner table parses; the
    /// profile has the same key schema but is not a story slot, so this
    /// is `None` for the profile.
    pub mission: Option<String>,
    /// Why the inner key/value table could not be decoded, when the
    /// outer container itself is still valid.
    pub inner_error: Option<String>,
}

impl SlotInfo {
    /// Slot display name from the 0x80-byte UTF-16LE header field.
    pub fn name(&self) -> &str {
        &self.save.name
    }

    /// Difficulty string from the 0x40-byte UTF-16LE header field.
    pub fn difficulty(&self) -> &str {
        &self.save.difficulty
    }

    /// Monotonic save counter (`header[0xC0..0xC8]`).
    pub fn counter(&self) -> u64 {
        self.save.counter
    }

    /// True for `profile.bin` (index 20), false for numbered slots.
    pub fn is_profile(&self) -> bool {
        self.index == PROFILE_SLOT_INDEX
    }
}

/// A slot file that exists but failed container validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotCorrupt {
    /// Slot index `0..=20`.
    pub index: u8,
    /// Path that was read.
    pub path: PathBuf,
    /// Human-readable decode/IO error.
    pub error: String,
}

/// State of one save-directory entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotState {
    /// No file at the slot's path.
    Empty,
    /// File present and container-valid.
    Valid(SlotInfo),
    /// File present but unreadable or container-invalid.
    Corrupt(SlotCorrupt),
}

impl SlotState {
    pub fn valid(&self) -> Option<&SlotInfo> {
        match self {
            SlotState::Valid(info) => Some(info),
            _ => None,
        }
    }

    pub fn corrupt(&self) -> Option<&SlotCorrupt> {
        match self {
            SlotState::Corrupt(err) => Some(err),
            _ => None,
        }
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, SlotState::Empty)
    }
}

/// Result of scanning one retail save directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveDirectory {
    /// Directory that was scanned.
    pub dir: PathBuf,
    /// The 20 numbered slots `slot-A.bin` … `slot-T.bin` in index order.
    pub slots: [SlotState; SAVE_SLOT_COUNT as usize],
    /// The profile at index [`PROFILE_SLOT_INDEX`] (`profile.bin`).
    pub profile: SlotState,
}

impl SaveDirectory {
    /// Scan `dir`.  A missing directory is not an error: every slot is
    /// empty.  Only the 21 fixed filenames are touched, so unrelated
    /// files in the directory are ignored.
    pub fn scan(dir: &Path) -> Self {
        let slots = std::array::from_fn(|i| {
            scan_one(dir, i as u8, RetailKind::Slot, retail::parse_slot)
        });
        let profile = scan_one(
            dir,
            PROFILE_SLOT_INDEX,
            RetailKind::Profile,
            retail::parse_profile,
        );
        Self {
            dir: dir.to_path_buf(),
            slots,
            profile,
        }
    }

    /// State of any slot index `0..=20`.
    pub fn slot(&self, index: u8) -> Option<&SlotState> {
        if index < SAVE_SLOT_COUNT {
            Some(&self.slots[index as usize])
        } else if index == PROFILE_SLOT_INDEX {
            Some(&self.profile)
        } else {
            None
        }
    }

    /// Every valid numbered slot, in index order.
    pub fn valid_slots(&self) -> Vec<&SlotInfo> {
        self.slots
            .iter()
            .filter_map(SlotState::valid)
            .collect()
    }

    /// Every corrupt numbered slot, in index order.
    pub fn corrupt_slots(&self) -> Vec<&SlotCorrupt> {
        self.slots
            .iter()
            .filter_map(SlotState::corrupt)
            .collect()
    }

    /// Newest valid numbered slot for Continue: highest save counter,
    /// ties broken by lower index.  The profile is never a story slot.
    pub fn newest(&self) -> Option<&SlotInfo> {
        let mut best: Option<&SlotInfo> = None;
        for info in self.valid_slots() {
            match best {
                None => best = Some(info),
                Some(cur) => {
                    if info.counter() > cur.counter()
                        || (info.counter() == cur.counter() && info.index < cur.index)
                    {
                        best = Some(info);
                    }
                }
            }
        }
        best
    }

    /// First unused numbered slot (`0..19`) for `NewDataSlot`.  Corrupt
    /// files are not considered free so a scan never silently overwrites
    /// one; they must be removed explicitly.
    pub fn first_free_slot(&self) -> Option<u8> {
        self.slots
            .iter()
            .position(SlotState::is_empty)
            .map(|i| i as u8)
    }
}

fn scan_one(
    dir: &Path,
    index: u8,
    kind: RetailKind,
    parse: fn(&[u8]) -> Result<RetailSave, retail::RetailError>,
) -> SlotState {
    let Some(path) = slot_path(dir, index) else {
        return SlotState::Empty;
    };
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return SlotState::Empty,
        Err(e) => {
            return SlotState::Corrupt(SlotCorrupt {
                index,
                path,
                error: format!("read failed: {e}"),
            })
        }
    };
    match parse(&bytes) {
        Ok(save) => {
            let (mission, inner_error) = match save.inner() {
                Ok(inner) => {
                    if kind == RetailKind::Slot {
                        (mission_from_inner(&inner), None)
                    } else {
                        (None, None)
                    }
                }
                Err(e) => (None, Some(e.to_string())),
            };
            SlotState::Valid(SlotInfo {
                index,
                path,
                save,
                mission,
                inner_error,
            })
        }
        Err(e) => SlotState::Corrupt(SlotCorrupt {
            index,
            path,
            error: e.to_string(),
        }),
    }
}

fn mission_from_inner(inner: &retail::RetailInner) -> Option<String> {
    inner
        .get(MISSION_KEY)
        .and_then(|entry| entry.as_c_str())
        .map(str::to_string)
}

/// Build a synthetic slot or profile file for tests and tooling: a valid
/// `0xD8` header with the given UTF-16 name / difficulty / counter and
/// the right kind's body magic, CRC-32/MPEG-2 sealed exactly as
/// `container_checksum` computes.  The inner payload is left empty, so
/// `parse` succeeds but `inner()` reports `TooShort` unless
/// `body_payload` is supplied.
#[doc(hidden)]
pub fn synth_file(
    kind: RetailKind,
    name: &str,
    difficulty: &str,
    counter: u64,
    body_payload: Option<&[u8]>,
) -> Vec<u8> {
    let mut header = vec![0u8; HEADER_LEN];
    write_utf16(&mut header[0..NAME_LEN], name);
    write_utf16(&mut header[NAME_LEN..NAME_LEN + DIFFICULTY_LEN], difficulty);
    header[COUNTER_OFF..COUNTER_OFF + 8].copy_from_slice(&counter.to_le_bytes());

    let cap = kind.body_capacity();
    let mut body = vec![0u8; cap];
    let payload = body_payload.unwrap_or(&[]);
    let used = 8 + payload.len();
    body[0..4].copy_from_slice(&(used as u32).to_le_bytes());
    body[4..8].copy_from_slice(&kind.expected_magic().to_le_bytes());
    body[8..used].copy_from_slice(payload);
    let crc = retail::container_checksum(&header, &body);
    header[retail::CHECKSUM_OFF..retail::CHECKSUM_OFF + 4].copy_from_slice(&crc.to_le_bytes());
    header.extend_from_slice(&body);
    header
}

fn write_utf16(dst: &mut [u8], text: &str) {
    for (i, unit) in text.encode_utf16().enumerate() {
        if (i + 1) * 2 > dst.len() {
            break;
        }
        dst[i * 2..i * 2 + 2].copy_from_slice(&unit.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let n = N.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "prototype-save-slots-{}-{tag}-{n}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn fixture_dir() -> PathBuf {
        std::env::var("PROTOTYPE_SAVE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(retail::DEFAULT_SAVE_DIR))
    }

    #[test]
    fn filenames_and_paths_match_the_engine_mapping() {
        assert_eq!(SAVE_SLOT_COUNT, 20);
        assert_eq!(PROFILE_SLOT_INDEX, 20);
        assert_eq!(slot_filename(0).as_deref(), Some("slot-A.bin"));
        assert_eq!(slot_filename(1).as_deref(), Some("slot-B.bin"));
        assert_eq!(slot_filename(19).as_deref(), Some("slot-T.bin"));
        assert_eq!(slot_filename(20).as_deref(), Some("profile.bin"));
        assert_eq!(slot_filename(21), None);
        assert_eq!(slot_filename(255), None);
        assert_eq!(
            slot_path(Path::new("/saves"), 2),
            Some(PathBuf::from("/saves/slot-C.bin"))
        );
        assert_eq!(
            slot_path(Path::new("/saves"), 20),
            Some(PathBuf::from("/saves/profile.bin"))
        );
        assert_eq!(slot_path(Path::new("/saves"), 99), None);
    }

    #[test]
    fn scans_the_real_retail_saves_directory() {
        let dir = fixture_dir();
        if !dir.join("slot-A.bin").is_file() || !dir.join("slot-B.bin").is_file() {
            eprintln!("skipping: no retail saves at {}", dir.display());
            return;
        }
        let scan = SaveDirectory::scan(&dir);
        assert!(scan.slots[2..].iter().all(SlotState::is_empty), "only A and B exist");

        let a = scan.slots[0].valid().expect("slot-A valid");
        assert_eq!(a.index, 0);
        assert_eq!(a.path, dir.join("slot-A.bin"));
        assert_eq!(a.name(), "UNEXPECTED FAMILY( 1 )");
        assert_eq!(a.difficulty(), "NORMAL");
        assert_eq!(a.counter(), 6);
        assert_eq!(a.mission.as_deref(), Some("e01m02"));
        assert!(a.inner_error.is_none());
        assert!(!a.is_profile());
        assert_eq!(a.save.kind, RetailKind::Slot);

        let b = scan.slots[1].valid().expect("slot-B valid");
        assert_eq!(b.index, 1);
        assert_eq!(b.name(), "MEMORY IN DEATH( 2 )");
        assert_eq!(b.difficulty(), "NORMAL");
        assert_eq!(b.counter(), 33);
        assert_eq!(b.mission.as_deref(), Some("e01m01"));

        assert!(scan.corrupt_slots().is_empty());
        let newest = scan.newest().expect("a newest slot");
        assert_eq!(newest.index, 1, "slot B has the higher counter");
        assert_eq!(newest.name(), "MEMORY IN DEATH( 2 )");
        assert_eq!(scan.first_free_slot(), Some(2), "A and B used -> slot C");

        if dir.join("profile.bin").is_file() {
            let p = scan.profile.valid().expect("profile valid");
            assert_eq!(p.index, 20);
            assert!(p.is_profile());
            assert_eq!(p.save.kind, RetailKind::Profile);
            assert_eq!(p.name(), "PROFILE");
            assert_eq!(p.counter(), 2);
            assert!(p.mission.is_none());
            assert!(scan.slot(20).is_some_and(|s| s.valid().is_some()));
            assert_eq!(scan.slot(21), None);
        }
    }

    #[test]
    fn missing_directory_is_all_empty() {
        let base = TempDir::new("missing");
        let dir = base.0.join("does-not-exist");
        let scan = SaveDirectory::scan(&dir);
        assert!(scan.slots.iter().all(SlotState::is_empty));
        assert!(scan.profile.is_empty());
        assert!(scan.valid_slots().is_empty());
        assert!(scan.corrupt_slots().is_empty());
        assert_eq!(scan.newest(), None);
        assert_eq!(scan.first_free_slot(), Some(0));
    }

    #[test]
    fn selects_highest_counter_then_lowest_index() {
        let tmp = TempDir::new("order");
        let c = synth_file(RetailKind::Slot, "SLOT C", "HARD", 9, None);
        let a = synth_file(RetailKind::Slot, "SLOT A", "EASY", 5, None);
        let d = synth_file(RetailKind::Slot, "SLOT D", "NORMAL", 9, None);
        std::fs::write(tmp.0.join("slot-C.bin"), &c).unwrap();
        std::fs::write(tmp.0.join("slot-A.bin"), &a).unwrap();
        std::fs::write(tmp.0.join("slot-D.bin"), &d).unwrap();
        let scan = SaveDirectory::scan(&tmp.0);
        assert_eq!(scan.valid_slots().len(), 3);
        let names: Vec<&str> = scan.valid_slots().iter().map(|s| s.name()).collect();
        assert_eq!(names, vec!["SLOT A", "SLOT C", "SLOT D"]);
        // C and D tie at 9; the lower index (C, 2) wins; A at 5 is older.
        assert_eq!(scan.newest().expect("newest").index, 2);
        assert_eq!(scan.first_free_slot(), Some(1), "slot B is the first empty");
        // Inner table was empty -> valid container, mission unknown,
        // inner_error recorded rather than invented.
        let c = scan.slots[2].valid().unwrap();
        assert!(c.mission.is_none());
        assert!(c.inner_error.is_some());
    }

    #[test]
    fn corrupt_slots_are_reported_and_never_reused() {
        let tmp = TempDir::new("corrupt");
        let a = synth_file(RetailKind::Slot, "SLOT A", "NORMAL", 1, None);
        let mut b = synth_file(RetailKind::Slot, "SLOT B", "NORMAL", 2, None);
        b[0] ^= 0xFF; // break header -> checksum mismatch
        std::fs::write(tmp.0.join("slot-A.bin"), &a).unwrap();
        std::fs::write(tmp.0.join("slot-B.bin"), &b).unwrap();
        std::fs::write(tmp.0.join("slot-C.bin"), b"not a save").unwrap();
        let mut prof = synth_file(RetailKind::Profile, "PROFILE", "", 4, None);
        prof[100] ^= 0x01;
        std::fs::write(tmp.0.join("profile.bin"), &prof).unwrap();

        let scan = SaveDirectory::scan(&tmp.0);
        assert!(scan.slots[0].valid().is_some());
        let b_err = scan.slots[1].corrupt().expect("slot-B corrupt");
        assert_eq!(b_err.index, 1);
        assert!(b_err.error.contains("checksum"), "{}", b_err.error);
        let c_err = scan.slots[2].corrupt().expect("slot-C corrupt");
        assert_eq!(c_err.index, 2);
        assert!(c_err.error.contains("expected"), "{}", c_err.error);
        assert!(scan.profile.corrupt().is_some(), "profile corrupt");
        assert_eq!(scan.corrupt_slots().len(), 2, "corrupt_slots is numbered only");
        assert_eq!(scan.newest().map(|s| s.index), Some(0));
        // Slots B and C exist on disk; first free is D (index 3).
        assert_eq!(scan.first_free_slot(), Some(3));
    }

    #[test]
    fn valid_mission_is_recovered_from_a_real_slot_copy() {
        let src = fixture_dir().join("slot-B.bin");
        let Ok(bytes) = std::fs::read(&src) else {
            eprintln!("skipping: no retail slot-B.bin at {}", src.display());
            return;
        };
        let tmp = TempDir::new("copy");
        std::fs::write(tmp.0.join("slot-E.bin"), &bytes).unwrap();
        let scan = SaveDirectory::scan(&tmp.0);
        let e = scan.slots[4].valid().expect("slot-E valid");
        assert_eq!(e.index, 4);
        assert_eq!(e.name(), "MEMORY IN DEATH( 2 )");
        assert_eq!(e.counter(), 33);
        assert_eq!(e.mission.as_deref(), Some("e01m01"));
        assert_eq!(scan.newest().map(|s| s.index), Some(4));
        assert_eq!(scan.first_free_slot(), Some(0));
        assert!(scan.profile.is_empty());
    }

    #[test]
    fn profile_is_never_a_continue_candidate() {
        let tmp = TempDir::new("profile-only");
        let prof = synth_file(RetailKind::Profile, "PROFILE", "", 100, None);
        std::fs::write(tmp.0.join("profile.bin"), &prof).unwrap();
        let scan = SaveDirectory::scan(&tmp.0);
        assert!(scan.profile.valid().is_some());
        assert!(scan.valid_slots().is_empty());
        assert_eq!(scan.newest(), None);
        assert_eq!(scan.first_free_slot(), Some(0));
    }
}
