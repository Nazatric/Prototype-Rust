//! P1-34b: bounded device log.  `prototype-rs.log` used to grow without
//! limit across launches (670 KB after ~20 launches in one evening).  At
//! startup the logger rotates it once it reaches [`PROBE_LOG_MAX_BYTES`],
//! keeping a single previous generation (`prototype-rs.prev.log`).

/// Log rotation threshold: 4 MiB of device log is far more than any one
/// session needs for evidence, while still keeping the last two sessions.
pub const PROBE_LOG_MAX_BYTES: u64 = 4 * 1024 * 1024;

/// Rotate `path` to `<stem>.prev<ext>` when it is at least `max_bytes`.
/// Returns `Ok(true)` when a rotation happened.  Missing files are not an
/// error; other I/O errors are reported and the caller may still append.
pub fn rotate_log_if_large(path: &std::path::Path, max_bytes: u64) -> std::io::Result<bool> {
    let len = match std::fs::metadata(path) {
        Ok(m) => m.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    if len < max_bytes {
        return Ok(false);
    }
    let prev = path.with_extension("prev.log");
    match std::fs::remove_file(&prev) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    std::fs::rename(path, &prev)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::rotate_log_if_large;

    fn tmpdir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "proto-logrot-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn rotates_only_when_at_or_over_limit() {
        let dir = tmpdir("threshold");
        let log = dir.join("prototype-rs.log");
        let prev = dir.join("prototype-rs.prev.log");
        std::fs::write(&log, b"12345").unwrap();
        assert!(!rotate_log_if_large(&log, 6).unwrap());
        assert!(log.exists() && !prev.exists());

        std::fs::write(&log, b"123456").unwrap();
        assert!(rotate_log_if_large(&log, 6).unwrap());
        assert!(!log.exists());
        assert_eq!(std::fs::read(&prev).unwrap(), b"123456");

        // A fresh log rotates into the single previous generation,
        // replacing the old one instead of failing on the existing file.
        std::fs::write(&log, b"abcdef").unwrap();
        assert!(rotate_log_if_large(&log, 6).unwrap());
        assert_eq!(std::fs::read(&prev).unwrap(), b"abcdef");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_log_is_not_an_error() {
        let dir = tmpdir("missing");
        let log = dir.join("prototype-rs.log");
        assert!(!rotate_log_if_large(&log, 1).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
