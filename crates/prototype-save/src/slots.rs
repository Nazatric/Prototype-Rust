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
    self, RetailKind, RetailSave, SlotTime, COUNTER_OFF, DIFFICULTY_LEN, HEADER_LEN, ICON_OFF,
    NAME_LEN, SLOT_TIME_LEN, SLOT_TIME_OFF,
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

/// English fallback for `$NewDataSlot` (textbible.tsv line 2497).
pub const NEW_DATA_SLOT_TEXT: &str = "Create new slot";
/// English fallback for `$SlotCorrupted` (textbible.tsv line 2498).
pub const SLOT_CORRUPTED_TEXT: &str = "Slot corrupted";

/// Which kind of host record a `storage.gfx` picker row came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerRowState {
    /// Existing container that passed validation (`FUN_108748a0` state 1).
    Valid,
    /// File present but invalid (`FUN_108748a0` state 2, name `SlotCorrupted`).
    Corrupt,
    /// Synthetic trailing `NewDataSlot` record (`FUN_10875100` state 0).
    New,
}

/// One row of the `storage.gfx` `Select entry to load` / `Select entry to
/// save` picker, after the host scan (`FUN_10875100`) and the AVM1
/// `Initialize01` name/gap post-processing.
///
/// [EVIDENCE: `prototypeenginef.dll` `FUN_108748a0` (0xE0-byte record:
/// state +0x00, slot index +0x04, name +0x08, difficulty +0x88, counter
/// +0xC8, SlotTime +0xD0, icon +0xD8), `FUN_10875100` (walk slots 0..19,
/// append the first free index as `NewDataSlot`), `storage.gfx`
/// `Initialize01` (parse trailing `( N )`, gap splice); `storagedialog.cpp`
/// `GetSelectionName/Icon/Date/Time/Detail`]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerRow {
    /// Physical slot index `0..=19` (the record's `slotIndex`).
    pub slot_index: u8,
    /// Valid save, corrupt file, or the synthetic new-data row.
    pub state: PickerRowState,
    /// Display name with the trailing `( N )` removed.
    pub episode: String,
    /// Save number shown in `txtSlotIndex` (`SetSlotIndex` zero-pads < 10).
    pub save_number: u32,
    /// `GetSelectionDate` (`10/31/2026`), or empty for no/sentinel time.
    pub date: String,
    /// `GetSelectionTime` (`1:06 AM`), or empty for no/sentinel time.
    pub time: String,
    /// `GetSelectionDetail` (difficulty; empty for new/corrupt rows).
    pub difficulty: String,
    /// `GetSelectionIcon` (1-based into `slotImage`; 0 -> frame 0).
    pub icon: u16,
}

impl PickerRow {
    /// The three-line `UpdateSlotList` string:
    /// `episode + "\n" + time + "  " + date + "\n" + difficulty`.
    pub fn description(&self) -> String {
        format!(
            "{}\n{}  {}\n{}",
            self.episode, self.time, self.date, self.difficulty
        )
    }

    /// Zero-based `protolistsaveimages.gfx` `slotImage` frame for the
    /// thumbnail: `SetImage(icon)` calls `gotoAndStop(icon)` (1-based) when
    /// `1 <= icon <= 33`, else frame 0 (`gotoAndStop(1)`).
    ///
    /// [EVIDENCE: `storage.gfx` `protosaveentry.SetImage`; 33-frame
    /// `slotImage` export in `protolistsaveimages.gfx`]
    pub fn image_frame(&self) -> u16 {
        if (1..=33).contains(&self.icon) {
            self.icon - 1
        } else {
            0
        }
    }

    /// `txtSlotIndex` text: `SetSlotIndex` prefixes a zero below 10.
    pub fn index_text(&self) -> String {
        if self.save_number < 10 {
            format!("{:02}", self.save_number)
        } else {
            self.save_number.to_string()
        }
    }
}

/// Split a retail slot name the way `storage.gfx` `Initialize01` does:
/// when the name contains `"( "`, the save number is
/// `toNumber(substring(pos+2, len-2))` and the episode is the prefix
/// before `"( "`; otherwise the episode is the whole name and the save
/// number is the selection index + 1 (`fallback_number`).
///
/// [EVIDENCE: `storage.gfx` `Initialize01` AVM1: `indexOf("( ")` /
/// `lastIndexOf("( ")`, `substring`, `toNumber`]
pub fn split_episode_number(name: &str, fallback_number: u32) -> (String, u32, bool) {
    let Some(pos) = name.rfind("( ") else {
        return (name.to_string(), fallback_number, false);
    };
    let num_text = if name.ends_with(" )") && name.len() >= pos + 5 {
        &name[pos + 2..name.len() - 2]
    } else {
        &name[pos + 2..]
    };
    let number = num_text.trim().parse::<u32>().unwrap_or(0);
    (name[..pos].to_string(), number, true)
}

impl SaveDirectory {
    /// Build the rows `storage.gfx` shows for `Select entry to load` /
    /// `Select entry to save`, reproducing the retail host scan and
    /// `Initialize01` post-processing:
    ///
    /// 1. Walk physical slots `0..19`; valid and corrupt files become
    ///    records in physical order, empty slots are skipped (corrupt
    ///    rows carry the localized `SlotCorrupted` name and empty
    ///    date/time/difficulty/icon).
    /// 2. If any slot is empty, append a `NewDataSlot` record for the
    ///    first empty physical index (localized `Create new slot`).
    /// 3. Each record gets `default saveNumber = selection index + 1`;
    ///    names containing `"( "` override it with the parsed number.
    /// 4. While walking numbered names, the first jump `saveNumber >
    ///    previous + 1` remembers the gap position and missing number.
    ///    If the last record is `NewDataSlot` the synthesized row is
    ///    moved into that gap and given the missing number.
    ///
    /// [EVIDENCE: `FUN_10875100`; `storage.gfx` `Initialize01`;
    /// `FUN_108748a0`; `storagedialog.cpp` `GetSelectionDate/Time`]
    pub fn picker_rows(&self) -> Vec<PickerRow> {
        self.picker_rows_with_labels(NEW_DATA_SLOT_TEXT, SLOT_CORRUPTED_TEXT)
    }

    /// [`picker_rows`](Self::picker_rows) with the text-bible labels for
    /// `$NewDataSlot` and `$SlotCorrupted`.
    pub fn picker_rows_with_labels(
        &self,
        new_data_slot: &str,
        slot_corrupted: &str,
    ) -> Vec<PickerRow> {
        // (slot_index, state, raw display name, date, time, difficulty, icon)
        let mut records: Vec<(u8, PickerRowState, String, String, String, String, u16)> =
            Vec::new();
        for (i, state) in self.slots.iter().enumerate() {
            match state {
                SlotState::Valid(info) => {
                    records.push((
                        i as u8,
                        PickerRowState::Valid,
                        info.name().to_string(),
                        info.save.slot_time.date_string(),
                        info.save.slot_time.time_string(),
                        info.difficulty().to_string(),
                        info.save.icon,
                    ));
                }
                SlotState::Corrupt(_) => {
                    records.push((
                        i as u8,
                        PickerRowState::Corrupt,
                        slot_corrupted.to_string(),
                        String::new(),
                        String::new(),
                        String::new(),
                        0,
                    ));
                }
                SlotState::Empty => {}
            }
        }
        if let Some(free) = self.first_free_slot() {
            records.push((
                free,
                PickerRowState::New,
                new_data_slot.to_string(),
                String::new(),
                String::new(),
                String::new(),
                0,
            ));
        }

        let mut rows: Vec<PickerRow> = Vec::with_capacity(records.len());
        let mut gap: Option<(usize, u32)> = None;
        let mut prev_number: u32 = 0;
        for (i, (slot_index, state, raw_name, date, time, difficulty, icon)) in
            records.into_iter().enumerate()
        {
            let fallback = (i + 1) as u32;
            let (episode, mut save_number, numbered) =
                split_episode_number(&raw_name, fallback);
            if numbered {
                if gap.is_none() && save_number > prev_number.saturating_add(1) {
                    gap = Some((i, prev_number + 1));
                }
                prev_number = save_number;
            }
            // `Initialize01` keeps the original name when there is no
            // "( " suffix; split_episode_number already does that.
            save_number = if numbered { save_number } else { fallback };
            rows.push(PickerRow {
                slot_index,
                state,
                episode,
                save_number,
                date,
                time,
                difficulty,
                icon,
            });
        }
        let last_is_new = rows
            .last()
            .is_some_and(|r| r.state == PickerRowState::New);
        if last_is_new {
            if let Some((insert_at, missing)) = gap {
                if let Some(mut new_slot) = rows.pop() {
                    new_slot.save_number = missing;
                    let at = insert_at.min(rows.len());
                    rows.insert(at, new_slot);
                }
            }
        }
        rows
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
    synth_file_full(
        kind,
        name,
        difficulty,
        counter,
        SlotTime::default(),
        0,
        body_payload,
    )
}

/// [`synth_file`] with the header's `SlotTime` and selection icon set.
#[doc(hidden)]
pub fn synth_file_full(
    kind: RetailKind,
    name: &str,
    difficulty: &str,
    counter: u64,
    slot_time: SlotTime,
    icon: u16,
    body_payload: Option<&[u8]>,
) -> Vec<u8> {
    let mut header = vec![0u8; HEADER_LEN];
    write_utf16(&mut header[0..NAME_LEN], name);
    write_utf16(&mut header[NAME_LEN..NAME_LEN + DIFFICULTY_LEN], difficulty);
    header[COUNTER_OFF..COUNTER_OFF + 8].copy_from_slice(&counter.to_le_bytes());
    header[SLOT_TIME_OFF..SLOT_TIME_OFF + SLOT_TIME_LEN]
        .copy_from_slice(&slot_time.to_bytes());
    header[ICON_OFF..ICON_OFF + 2].copy_from_slice(&icon.to_le_bytes());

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

    #[test]
    fn real_slots_build_the_retail_picker_rows() {
        let dir = fixture_dir();
        if !dir.join("slot-A.bin").is_file() || !dir.join("slot-B.bin").is_file() {
            eprintln!("skipping: no retail saves at {}", dir.display());
            return;
        }
        let scan = SaveDirectory::scan(&dir);
        let rows = scan.picker_rows();
        assert_eq!(rows.len(), 3, "slot-A, slot-B and NewDataSlot for slot-C");
        assert_eq!(rows[0].state, PickerRowState::Valid);
        assert_eq!(rows[0].slot_index, 0);
        assert_eq!(rows[0].episode, "UNEXPECTED FAMILY");
        assert_eq!(rows[0].save_number, 1);
        assert_eq!(rows[0].index_text(), "01");
        assert_eq!(rows[0].date, "10/31/2026");
        assert_eq!(rows[0].time, "1:06 AM");
        assert_eq!(rows[0].difficulty, "NORMAL");
        assert_eq!(rows[0].icon, 3);
        assert_eq!(rows[0].image_frame(), 2);
        assert_eq!(
            rows[0].description(),
            "UNEXPECTED FAMILY\n1:06 AM  10/31/2026\nNORMAL"
        );
        assert_eq!(rows[1].episode, "MEMORY IN DEATH");
        assert_eq!(rows[1].save_number, 2);
        assert_eq!(rows[1].date, "11/26/2026");
        assert_eq!(rows[1].time, "3:39 PM");
        assert_eq!(rows[1].icon, 2);
        assert_eq!(rows[1].image_frame(), 1);
        assert_eq!(rows[2].state, PickerRowState::New);
        assert_eq!(rows[2].slot_index, 2);
        assert_eq!(rows[2].episode, "Create new slot");
        assert_eq!(rows[2].save_number, 3);
        assert_eq!(rows[2].index_text(), "03");
        assert_eq!(rows[2].description(), "Create new slot\n  \n");
        assert_eq!(rows[2].image_frame(), 0, "NewDataSlot uses frame 0 logo");
    }

    #[test]
    fn picker_rows_fill_a_gap_with_the_new_slot() {
        let tmp = TempDir::new("picker-gap");
        let time = SlotTime {
            year: 2026,
            month: 11,
            day: 26,
            hour: 15,
            minute: 39,
        };
        // Slot A empty, slot B numbered "( 2 )": Initialize01 finds the gap
        // after the first record and moves NewDataSlot into it with 01.
        let b = synth_file_full(
            RetailKind::Slot,
            "MEMORY IN DEATH( 2 )",
            "NORMAL",
            33,
            time,
            2,
            None,
        );
        std::fs::write(tmp.0.join("slot-B.bin"), &b).unwrap();
        let scan = SaveDirectory::scan(&tmp.0);
        let rows = scan.picker_rows();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].state, PickerRowState::New);
        assert_eq!(rows[0].slot_index, 0, "first empty physical slot");
        assert_eq!(rows[0].save_number, 1);
        assert_eq!(rows[1].state, PickerRowState::Valid);
        assert_eq!(rows[1].slot_index, 1);
        assert_eq!(rows[1].episode, "MEMORY IN DEATH");
        assert_eq!(rows[1].save_number, 2);
    }

    #[test]
    fn picker_rows_keep_corrupt_files_visible() {
        let tmp = TempDir::new("picker-corrupt");
        let a = synth_file(RetailKind::Slot, "SLOT A( 1 )", "NORMAL", 1, None);
        std::fs::write(tmp.0.join("slot-A.bin"), &a).unwrap();
        std::fs::write(tmp.0.join("slot-B.bin"), b"broken").unwrap();
        let scan = SaveDirectory::scan(&tmp.0);
        let rows = scan.picker_rows_with_labels("NEW SLOT", "CORRUPT");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1].state, PickerRowState::Corrupt);
        assert_eq!(rows[1].episode, "CORRUPT");
        assert_eq!(rows[1].save_number, 2);
        assert_eq!(rows[1].date, "");
        assert_eq!(rows[1].time, "");
        assert_eq!(rows[1].difficulty, "");
        assert_eq!(rows[1].image_frame(), 0);
        assert_eq!(rows[2].state, PickerRowState::New);
        assert_eq!(rows[2].episode, "NEW SLOT");
        assert_eq!(rows[2].slot_index, 2);
    }

}
