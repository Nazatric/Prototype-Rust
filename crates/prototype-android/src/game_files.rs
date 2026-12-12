//! Game-file discovery inside the asset folder.
//!
//! Scans `Prototype Rust/` and classifies everything the engine can use:
//! the launcher exe, the engine DLL, the `.rcf` archives (the PC set, in the
//! order the game's own `cementfiles.p3d` lists them), loose `.p3d` files and
//! scripts.
//!
//! # Evidence — the PC archive set (PROVEN, from the shipped file)
//!
//! `cementfiles.p3d` (338 B, a `ContentCementFileDefinition`) is the game's
//! own list of content archives.  It names exactly eleven, unprefixed:
//!
//! ```text
//! scripts, 00audio, 01audio, shaders, art, cells, movies,
//! 00woi, 01woi, 02woi, 03woi        (+ an empty `cached` group)
//! ```
//!
//! That is the PC install's real content set, and it is what [`PC_ARCHIVES`]
//! and [`missing_summary`] check.
//!
//! The numbered `00cells/01cells/00art/01art/02art` names are the **Xbox 360**
//! partition of the same content (recovered from `prototypef.exe` strings and
//! a Xenia mount log).  They do not exist on PC and are never required here;
//! see [`CONSOLE_360_ARCHIVES`] and `prototype_stream::ArchiveKind`.
//!
//! `scan_folder` emits [`PC_ARCHIVES`] first, in that order, then any
//! *unknown* `.rcf` (mods, language packs) alphabetically — so the mount list
//! is deterministic regardless of how the file manager laid files down.

use std::fs;
use std::path::{Path, PathBuf};

use thiserror::Error;

/// The PC build's content archives, as listed by the shipped
/// `cementfiles.p3d` (`ContentCementFileDefinition`).  This is the set the
/// PC game actually ships and mounts; eleven files, no zero-padded
/// `art`/`cells` variants.
pub const PC_ARCHIVES: [&str; 11] = [
    "scripts.rcf",
    "00audio.rcf",
    "01audio.rcf",
    "shaders.rcf",
    "art.rcf",
    "cells.rcf",
    "movies.rcf",
    "00woi.rcf",
    "01woi.rcf",
    "02woi.rcf",
    "03woi.rcf",
];

/// The Xbox 360 partition of the same content (PROVEN from `prototypef.exe`
/// strings + a Xenia mount log).  Not part of the PC install; kept for the
/// 360 streaming model and as aliases so a 360-derived folder also scans.
pub const CONSOLE_360_ARCHIVES: [&str; 5] = [
    "00cells.rcf",
    "01cells.rcf",
    "00art.rcf",
    "01art.rcf",
    "02art.rcf",
];

/// Everything discovered in one asset-folder scan.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GameFileSet {
    /// `Prototype.exe` / `prototypef.exe` if present (used for version sniffing).
    pub exe: Option<PathBuf>,
    /// The engine DLL — `prototypeenginef.dll` preferred over any other
    /// `prototypeengine*.dll`.
    pub dll: Option<PathBuf>,
    /// All `*.rcf` archives: the five canonical ones first (mount order),
    /// then unknown ones alphabetically.
    pub rcf_archives: Vec<PathBuf>,
    /// Loose `*.p3d` files (top level only).
    pub p3d_files: Vec<PathBuf>,
    /// Loose `*.lua` files (top level only).
    pub lua_files: Vec<PathBuf>,
    /// Anything else — kept so "what did the user bring" is always answerable.
    pub other: Vec<PathBuf>,
}

/// Scan failures.
#[derive(Debug, Error)]
pub enum ScanError {
    /// The root does not exist.
    #[error("asset folder does not exist: {0}")]
    Missing(PathBuf),
    /// The root is not a directory.
    #[error("asset folder is not a directory: {0}")]
    NotADirectory(PathBuf),
    /// The directory could not be listed.
    #[error("asset folder could not be listed: {0}: {1}")]
    Unreadable(PathBuf, #[source] std::io::Error),
}

/// True when the lowercase file name ends with `ext` (ext must be lowercase,
/// with or without the leading dot — normalised internally).
fn has_ext(name: &str, ext: &str) -> bool {
    let ext = ext.trim_start_matches('.');
    name.to_ascii_lowercase()
        .ends_with(&format!(".{ext}"))
}

/// Archives that can carry world geometry and placement records.
///
/// The boot world scan decompresses every member of every archive it is
/// given.  On the retail PC install only `cells.rcf` (cell placements) and
/// `art.rcf` (drawable geometry, props, the character) contain world data;
/// the audio, movie, shader and script archives cannot, and scanning them
/// cost ~37 s of the 64 s first-frame time (they are 5.2 GB of the 8.3 GB
/// content set).  Input order is preserved: the paired-mesh loader rebuilds
/// the same global member index from the same path list.
pub fn world_archives(archives: &[PathBuf]) -> Vec<PathBuf> {
    let picked: Vec<PathBuf> = archives
        .iter()
        .filter(|p| {
            p.file_stem()
                .map(|s| {
                    let s = s.to_string_lossy().to_ascii_lowercase();
                    s == "cells" || s == "art"
                })
                .unwrap_or(false)
        })
        .cloned()
        .collect();
    if picked.is_empty() {
        // Unknown or console partition: scan what exists rather than
        // booting an empty world.
        archives.to_vec()
    } else {
        picked
    }
}

/// Rank of a known RCF in the PC cement order, or `None` if unknown.
fn canonical_rank(file_name: &str) -> Option<usize> {
    PC_ARCHIVES
        .iter()
        .position(|a| a.eq_ignore_ascii_case(file_name))
}

/// Is this the preferred engine DLL name?
fn is_preferred_dll(file_name: &str) -> bool {
    file_name.eq_ignore_ascii_case("prototypeenginef.dll")
}

/// Is this *an* engine DLL at all (`prototypeengine*.dll`)?
fn is_engine_dll(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    lower.starts_with("prototypeengine") && lower.ends_with(".dll")
}

/// Scan `root` (top level only — subdirectories are intentionally skipped:
/// the engine's own loader only consults the install root and `scripts/`,
/// and `scripts/` lua is picked up by `prototype-boot`, not by this scan).
pub fn scan_folder(root: &Path) -> Result<GameFileSet, ScanError> {
    if !root.exists() {
        return Err(ScanError::Missing(root.to_path_buf()));
    }
    if !root.is_dir() {
        return Err(ScanError::NotADirectory(root.to_path_buf()));
    }
    let entries = fs::read_dir(root)
        .map_err(|e| ScanError::Unreadable(root.to_path_buf(), e))?;

    let mut set = GameFileSet::default();
    let mut known_rcf: Vec<Option<PathBuf>> = vec![None; PC_ARCHIVES.len()];
    let mut unknown_rcf: Vec<PathBuf> = Vec::new();

    for entry in entries {
        let entry = entry.map_err(|e| ScanError::Unreadable(root.to_path_buf(), e))?;
        let path = entry.path();
        if !path.is_file() {
            continue; // subdirectories skipped by design
        }
        let name = entry.file_name();
        let name = name.to_string_lossy().to_string();

        if has_ext(&name, "rcf") {
            match canonical_rank(&name) {
                Some(rank) => known_rcf[rank] = Some(path),
                None => unknown_rcf.push(path),
            }
        } else if has_ext(&name, "p3d") {
            set.p3d_files.push(path);
        } else if has_ext(&name, "lua") {
            set.lua_files.push(path);
        } else if has_ext(&name, "exe") {
            if set.exe.is_none() {
                set.exe = Some(path);
            }
        } else if is_preferred_dll(&name) {
            // Preferred engine DLL always wins, even if a generic one was seen first.
            set.dll = Some(path);
        } else if is_engine_dll(&name) && set.dll.is_none() {
            set.dll = Some(path);
        } else {
            set.other.push(path);
        }
    }

    set.rcf_archives = known_rcf.into_iter().flatten().collect();
    unknown_rcf.sort(); // deterministic: alphabetical by full path
    set.rcf_archives.extend(unknown_rcf);
    Ok(set)
}

/// A set is bootable when it has at least one archive — the loader model
/// keeps everything in `.rcf`s, so one archive is enough to start.
pub fn is_bootable(set: &GameFileSet) -> bool {
    !set.rcf_archives.is_empty()
}

/// Human-readable summary of what is present / missing, for the first-launch
/// UI ("Waiting for game files: ...") and for CI logs.
pub fn missing_summary(set: &GameFileSet) -> String {
    let mut missing: Vec<&str> = Vec::new();
    let have: Vec<String> = set
        .rcf_archives
        .iter()
        .map(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        })
        .collect();
    for archive in PC_ARCHIVES {
        let found = have
            .iter()
            .any(|h| h.eq_ignore_ascii_case(archive));
        if !found {
            missing.push(archive);
        }
    }
    if set.exe.is_none() {
        missing.push("Prototype.exe");
    }
    if set.dll.is_none() {
        missing.push("prototypeenginef.dll");
    }
    if missing.is_empty() {
        format!(
            "ready: {} archive(s), PC cement set complete",
            set.rcf_archives.len()
        )
    } else {
        format!(
            "missing {} item(s): {} ({} archive(s) found)",
            missing.len(),
            missing.join(", "),
            set.rcf_archives.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "proto-android-files-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn touch(root: &Path, name: &str) -> PathBuf {
        let p = root.join(name);
        fs::write(&p, b"fixture").unwrap();
        p
    }

    #[test]
    fn pc_archive_set_matches_cementfiles() {
        // verbatim from `cementfiles.p3d` (ContentCementFileDefinition)
        assert_eq!(
            PC_ARCHIVES,
            [
                "scripts.rcf",
                "00audio.rcf",
                "01audio.rcf",
                "shaders.rcf",
                "art.rcf",
                "cells.rcf",
                "movies.rcf",
                "00woi.rcf",
                "01woi.rcf",
                "02woi.rcf",
                "03woi.rcf"
            ]
        );
        // The 360 partition is a separate, console-only set.  Requiring any of
        // these on PC was the "missing archives" false alarm.
        assert!(!PC_ARCHIVES.contains(&"00art.rcf"));
        assert!(!PC_ARCHIVES.contains(&"00cells.rcf"));
        assert_eq!(CONSOLE_360_ARCHIVES.len(), 5);
    }

    #[test]
    fn scan_orders_pc_rcfs_over_disk_order() {
        let root = temp_root("order");
        // Write the archives in REVERSE disk order on purpose.
        for name in PC_ARCHIVES.iter().rev() {
            touch(&root, name);
        }
        let set = scan_folder(&root).unwrap();
        let names: Vec<String> = set
            .rcf_archives
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, PC_ARCHIVES.to_vec());
    }

    #[test]
    fn scan_appends_unknown_rcfs_after_canonical_ones_alphabetically() {
        let root = temp_root("unknown");
        touch(&root, "zz_mods.rcf");
        touch(&root, "00cells.rcf");
        touch(&root, "aa_lang.rcf");
        let set = scan_folder(&root).unwrap();
        let names: Vec<String> = set
            .rcf_archives
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["00cells.rcf", "aa_lang.rcf", "zz_mods.rcf"]);
    }

    #[test]
    fn scan_recognises_uppercase_extensions() {
        let root = temp_root("case");
        touch(&root, "00CELLS.RCF");
        touch(&root, "PROTOTYPE.EXE");
        let set = scan_folder(&root).unwrap();
        assert_eq!(set.rcf_archives.len(), 1);
        assert!(set.exe.is_some());
    }

    #[test]
    fn scan_prefers_prototypeenginef_dll_over_generic_engine_dll() {
        let root = temp_root("dll");
        touch(&root, "prototypeengine.dll"); // generic, seen FIRST on disk
        touch(&root, "prototypeenginef.dll"); // preferred, seen SECOND
        let set = scan_folder(&root).unwrap();
        let dll = set.dll.unwrap();
        assert_eq!(dll.file_name().unwrap().to_string_lossy(), "prototypeenginef.dll");
    }

    #[test]
    fn scan_falls_back_to_generic_engine_dll_when_f_missing() {
        let root = temp_root("dll-fallback");
        touch(&root, "prototypeengine64.dll");
        let set = scan_folder(&root).unwrap();
        assert!(set.dll.is_some());
    }

    #[test]
    fn scan_ignores_non_engine_dlls() {
        let root = temp_root("dll-other");
        touch(&root, "d3d9.dll");
        let set = scan_folder(&root).unwrap();
        assert!(set.dll.is_none());
        assert_eq!(set.other.len(), 1);
    }

    #[test]
    fn scan_skips_subdirectories() {
        let root = temp_root("subdirs");
        fs::create_dir_all(root.join("backup")).unwrap();
        touch(&root.join("backup"), "00cells.rcf");
        let set = scan_folder(&root).unwrap();
        assert!(set.rcf_archives.is_empty(), "top-level scan must not descend");
    }

    #[test]
    fn scan_classifies_p3d_lua_and_extras() {
        let root = temp_root("classify");
        touch(&root, "boot_strap.p3d");
        touch(&root, "main.lua");
        touch(&root, "readme.txt");
        let set = scan_folder(&root).unwrap();
        assert_eq!(set.p3d_files.len(), 1);
        assert_eq!(set.lua_files.len(), 1);
        assert_eq!(set.other.len(), 1);
    }

    #[test]
    fn scan_missing_root_errors() {
        let root = temp_root("scan-missing");
        let err = scan_folder(&root.join("nope")).unwrap_err();
        assert!(matches!(err, ScanError::Missing(_)));
    }

    #[test]
    fn scan_file_as_root_errors() {
        let root = temp_root("scan-file");
        let f = touch(&root, "afile.txt");
        let err = scan_folder(&f).unwrap_err();
        assert!(matches!(err, ScanError::NotADirectory(_)));
    }

    #[test]
    fn bootable_requires_one_archive() {
        let mut set = GameFileSet::default();
        assert!(!is_bootable(&set));
        set.rcf_archives.push(PathBuf::from("art.rcf"));
        assert!(is_bootable(&set));
    }

    #[test]
    fn missing_summary_lists_what_is_absent() {
        let mut set = GameFileSet::default();
        let s = missing_summary(&set);
        assert!(s.contains("art.rcf"));
        assert!(s.contains("cells.rcf"));
        assert!(
            !s.contains("00art.rcf") && !s.contains("00cells.rcf"),
            "360-only archives must never be reported on PC: {s}"
        );
        assert!(s.contains("Prototype.exe"));
        assert!(s.contains("prototypeenginef.dll"));

        // Partial: one archive present -> still missing the other ten.
        set.rcf_archives.push(PathBuf::from("art.rcf"));
        let s = missing_summary(&set);
        assert!(s.contains("cells.rcf"), "got: {s}");
        assert!(s.contains("1 archive(s)"), "got: {s}");

        // Complete: all eleven PC archives + exe + dll -> ready.
        set.rcf_archives.clear();
        for name in PC_ARCHIVES {
            set.rcf_archives.push(PathBuf::from(name));
        }
        set.exe = Some(PathBuf::from("Prototype.exe"));
        set.dll = Some(PathBuf::from("prototypeenginef.dll"));
        let s = missing_summary(&set);
        assert!(s.contains("ready"), "got: {s}");
        assert!(s.contains("11 archive(s)"), "got: {s}");
    }

    #[test]
    fn world_archives_are_cells_and_art_in_mount_order() {
        let all: Vec<PathBuf> = PC_ARCHIVES.iter().map(PathBuf::from).collect();
        let picked: Vec<String> = world_archives(&all)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(picked, vec!["art.rcf".to_string(), "cells.rcf".to_string()]);
        // Case-insensitive, and a completely unknown set falls back to all
        // (never an empty world scan).
        let odd: Vec<PathBuf> = vec![PathBuf::from("ART.RCF"), PathBuf::from("Cells.RCF")];
        assert_eq!(world_archives(&odd).len(), 2);
        let unknown: Vec<PathBuf> = vec![PathBuf::from("00art.rcf"), PathBuf::from("01cells.rcf")];
        assert_eq!(world_archives(&unknown).len(), 2);
    }

    #[test]
    fn full_simulated_install_is_ready() {
        let root = temp_root("full");
        for name in PC_ARCHIVES {
            touch(&root, name);
        }
        touch(&root, "Prototype.exe");
        touch(&root, "prototypeenginef.dll");
        let set = scan_folder(&root).unwrap();
        assert!(is_bootable(&set));
        assert!(missing_summary(&set).starts_with("ready"));
        // And the mount order survived the file-manager's alphabetical listing:
        let names: Vec<String> = set
            .rcf_archives
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, PC_ARCHIVES.to_vec());
    }
}
