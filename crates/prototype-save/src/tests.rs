//! Regression tests for the save container: round-trip, migration,
//! checksum, truncation and the bit-packed boolean arrays.

use super::*;

fn sample() -> SaveState {
    let mut s = SaveState::default();
    s.chapter = 7;
    s.mission_id = "e04m02".into();
    s.player_pos = [12.5, -3.25, 99.0];
    s.health = 87.5;
    s.biomass = 42.0;
    s.ep_total = 1_000_000;
    s.ep_spent = 250_000;
    s.powers_unlocked[0] = true;
    s.powers_unlocked[7] = true;
    s.disguise_unlocked[0] = true;
    s.disguise_unlocked[15] = true;
    s.woi_unlocked[0] = true;
    s.woi_unlocked[130] = true;
    s.achievements_unlocked[24] = true;
    s.stats[0] = 3;
    s.stats[79] = u32::MAX;
    s.play_time_ms = 123_456_789;
    s.timestamp_ms = 1_796_245_741_000;
    s.tod_hours = 21.75;
    s.weather = 3;
    s
}

#[test]
fn round_trip_preserves_every_field() {
    let s = sample();
    let bytes = encode(&s).expect("encode");
    assert_eq!(&bytes[..8], &MAGIC);
    assert_eq!(u16::from_le_bytes([bytes[8], bytes[9]]), CURRENT_VERSION);
    assert_eq!(bytes[18], 0, "reserved header byte");
    let back = decode(&bytes).expect("decode");
    assert_eq!(back, s);
    assert_eq!(back.ep_available(), 750_000);
    assert_eq!(back.powers_count(), 2);
    assert_eq!(back.woi_count(), 2);
}

#[test]
fn bit_packing_uses_the_last_bits_correctly() {
    let s = sample();
    let bytes = encode(&s).expect("encode");
    let back = decode(&bytes).expect("decode");
    // WOI[130] is byte 16, bit 2 (130 = 16*8 + 2).
    assert!(back.woi_unlocked[130]);
    assert!(!back.woi_unlocked[129]);
    // Achievements[24] is byte 3, bit 0.
    assert!(back.achievements_unlocked[24]);
    // Disguise[15] is byte 1, bit 7.
    assert!(back.disguise_unlocked[15]);
}

#[test]
fn corruption_is_detected_by_crc() {
    let s = sample();
    let mut bytes = encode(&s).expect("encode");
    let last = bytes.len() - 1;
    bytes[last] ^= 0x40;
    match decode(&bytes) {
        Err(SaveError::ChecksumMismatch { expected, actual }) => {
            assert_ne!(expected, actual);
        }
        other => panic!("expected CRC mismatch, got {other:?}"),
    }
}

#[test]
fn bad_magic_and_versions_fail_closed() {
    let s = sample();
    let mut bytes = encode(&s).expect("encode");
    bytes[0] = b'X';
    assert_eq!(decode(&bytes), Err(SaveError::BadMagic));

    let mut bytes = encode(&s).expect("encode");
    bytes[8] = 9;
    bytes[9] = 0;
    assert_eq!(decode(&bytes), Err(SaveError::UnsupportedVersion(9)));
}

#[test]
fn truncated_and_trailing_inputs_are_rejected() {
    let s = sample();
    let bytes = encode(&s).expect("encode");
    assert_eq!(
        decode(&bytes[..HEADER_LEN - 1]),
        Err(SaveError::Truncated {
            needed: HEADER_LEN,
            got: HEADER_LEN - 1
        })
    );
    let mut short = bytes.clone();
    short.truncate(bytes.len() - 4);
    assert!(matches!(decode(&short), Err(SaveError::Truncated { .. })));
    let mut long = bytes.clone();
    long.push(0);
    assert_eq!(decode(&long), Err(SaveError::TrailingBytes(1)));
}

#[test]
fn v1_payload_migrates_with_v2_defaults() {
    let s = sample();
    let mut p = Vec::new();
    p.push(s.chapter);
    let mission = s.mission_id.as_bytes();
    p.push(mission.len() as u8);
    p.extend_from_slice(mission);
    for v in s.player_pos {
        p.extend_from_slice(&v.to_bits().to_le_bytes());
    }
    p.extend_from_slice(&s.health.to_bits().to_le_bytes());
    p.extend_from_slice(&s.biomass.to_bits().to_le_bytes());
    p.extend_from_slice(&s.ep_total.to_le_bytes());
    p.extend_from_slice(&s.ep_spent.to_le_bytes());
    p.extend_from_slice(&pack_bools(&s.powers_unlocked));
    for st in &s.stats {
        p.extend_from_slice(&st.to_le_bytes());
    }
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&MAGIC);
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&(p.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&crc32(&p).to_le_bytes());
    bytes.push(0);
    bytes.extend_from_slice(&p);

    let back = decode(&bytes).expect("v1 decode");
    assert_eq!(back.chapter, s.chapter);
    assert_eq!(back.mission_id, s.mission_id);
    assert_eq!(back.player_pos, s.player_pos);
    assert_eq!(back.health, s.health);
    assert_eq!(back.ep_total, s.ep_total);
    assert_eq!(back.powers_count(), 2);
    assert_eq!(back.stats[79], u32::MAX);
    // v2-only fields take documented defaults.
    assert_eq!(back.play_time_ms, 0);
    assert_eq!(back.timestamp_ms, 0);
    assert_eq!(back.tod_hours, 12.0);
    assert_eq!(back.weather, 0);
    assert!(back.woi_unlocked.iter().all(|&b| !b));
    assert!(back.achievements_unlocked.iter().all(|&b| !b));
}

#[test]
fn ep_available_saturates_instead_of_underflowing() {
    let mut s = SaveState::default();
    s.ep_total = 10;
    s.ep_spent = 25;
    assert_eq!(s.ep_available(), 0);
}

#[test]
fn crc32_matches_the_standard_check_value() {
    // IEEE CRC-32 of "123456789" is 0xCBF43926.
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
}
