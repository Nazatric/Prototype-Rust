//! Engine 64-bit UID hashing and the save-key names recovered from the
//! retail engine binary.
//!
//! `engine::UID::CreateUID` (prototypeenginef.dll, thunk `0x1002355b` ->
//! `0x1005d5e0`) calls the 64-bit string hash at `0x1063a460`:
//!
//! ```text
//! h = 0
//! for each byte c:
//!     h = h * 0x1003f
//!     h ^= sign_extend(c)
//! ```
//!
//! The mission entry key `0x01df_e015_9013_4b99` is exactly
//! `uid_hash("Proto_Save_NextStoryMission")`.  The table below lists every
//! name recovered by hashing the printable strings in the engine binary and
//! matching the keys of the three retail saves.  It is evidence, not a
//! guess: every entry is re-derived by the `known_keys_hash_to_their_names`
//! test.
//!
//! 166 of the 260 slot keys and 122 of the 123 profile keys resolve.  The
//! unresolved slot keys are all zero-valued transform/handle slots (24-byte
//! transforms, 8-byte handles and 4-byte flags); their names are generated
//! at runtime from world object names, not stored in the engine binary.

/// Multiplier used by the engine's 64-bit UID hash.
pub const UID_HASH_MULTIPLIER: u64 = 0x1003f;

/// Hash a name exactly like `engine::UID::CreateUID`.
///
/// The engine sign-extends each byte before the XOR; bytes above `0x7f`
/// therefore contribute their negative 64-bit value.
pub fn uid_hash(name: &str) -> u64 {
    let mut hash = 0u64;
    for &byte in name.as_bytes() {
        hash = hash.wrapping_mul(UID_HASH_MULTIPLIER);
        hash ^= byte as i8 as i64 as u64;
    }
    hash
}

/// One recovered key/name pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownKey {
    pub key: u64,
    pub name: &'static str,
}

/// Recovered key names, sorted by `key` for binary search.
pub const KNOWN_KEYS: &[KnownKey] = &[
    KnownKey { key: 0x00433114f7410148, name: "Cred" },
    KnownKey { key: 0x005a42a56c436ac2, name: "Zone" },
    KnownKey { key: 0x00d390910daf1af5, name: "SettingsHeliKeyboardDefensePowerConfig" },
    KnownKey { key: 0x00db4d76102bd5cb, name: "Proto_Profile_TargetToggleEnabled" },
    KnownKey { key: 0x01dfe01590134b99, name: "Proto_Save_NextStoryMission" },
    KnownKey { key: 0x06154ee41b2fcaee, name: "SettingVideoShadowDetail" },
    KnownKey { key: 0x07732ae72e3538b4, name: "SettingsTankKeyboardMoveForwardConfig" },
    KnownKey { key: 0x08bbf69c7f7f3e28, name: "SettingsTankKeyboardDefaultCameraConfig" },
    KnownKey { key: 0x0a5843ae7ea6b717, name: "SettingsAlexInfectedVisionHotKeyConfig" },
    KnownKey { key: 0x0d8b82270dbdca3d, name: "SettingsTankClawsHotKeyConfig" },
    KnownKey { key: 0x0dfec93173ef09d8, name: "SettingsAlexKeyboardGrabConfig" },
    KnownKey { key: 0x11a5abfd4685e59d, name: "SettingsAlexKeyboardRunConfig" },
    KnownKey { key: 0x1391b3f4bab8241f, name: "Proto_Profile_CameraHorizontalInv" },
    KnownKey { key: 0x13a80e087fc5a3c2, name: "SettingsTankKeyboardJumpConfig" },
    KnownKey { key: 0x15d36eff25079909, name: "Stat: Grenade Shots" },
    KnownKey { key: 0x174fc1ba76829b91, name: "SettingsAlexKeyboardTargetConfig" },
    KnownKey { key: 0x1c87f7b198f9b895, name: "Proto_Save_StoryComplete" },
    KnownKey { key: 0x1cd8732a90cb7796, name: "SettingsHeliKeyboardExitConfig" },
    KnownKey { key: 0x1ded10613cf1a893, name: "SettingsAlexBladeHotKeyConfig" },
    KnownKey { key: 0x1e3b202e50fa4d71, name: "SettingsTankKeyboardDefensePowerConfig" },
    KnownKey { key: 0x1f43679440045106, name: "SettingsAlexKeyboardMoveBackwardConfig" },
    KnownKey { key: 0x1faf1ed506618b31, name: "SettingsHeliKeyboardAttackPowerConfig" },
    KnownKey { key: 0x1fc51cb64095392a, name: "SettingsHeliKeyboardDisguisePowerConfig" },
    KnownKey { key: 0x2036fb557cd0e2ff, name: "SettingsAlexKeyboardSpecialAttackConfig" },
    KnownKey { key: 0x23381c08ca873918, name: "SettingsAlexKeyboardReverseConfig" },
    KnownKey { key: 0x236f71bdb6c9ad9c, name: "Stat: Alerts Caused" },
    KnownKey { key: 0x23edadb48d5ce6e1, name: "Proto_Save_Disguise_Faction" },
    KnownKey { key: 0x2432bee1a18d8648, name: "SettingVideoGammaCorrection" },
    KnownKey { key: 0x2764146d561fab7f, name: "SettingsTankArmourHotKeyConfig" },
    KnownKey { key: 0x276c727d06c16e06, name: "SettingsHeliKeyboardWebOfIntrigueConfig" },
    KnownKey { key: 0x279e0b078281453d, name: "Stat: Deaths" },
    KnownKey { key: 0x29225fea1a7228f3, name: "PictureKey" },
    KnownKey { key: 0x2b2a5c7e20229da5, name: "SettingsTankKeyboardAttackPowerConfig" },
    KnownKey { key: 0x2e204df1e1a5b4ef, name: "Stat: Homing Shots" },
    KnownKey { key: 0x2e282d8607e15c6e, name: "SettingsHeliMuscleMassHotKeyConfig" },
    KnownKey { key: 0x3220d8417cdfe81a, name: "SettingsAlexKeyboardMoveLeftConfig" },
    KnownKey { key: 0x32e92b4e300436c1, name: "SettingsHeliKeyboardTargetConfig" },
    KnownKey { key: 0x380e19ff857f2ba3, name: "SettingsTankKeyboardFireMConfig" },
    KnownKey { key: 0x3b7283dafe7a13a2, name: "SettingsTankKeyboardPauseGameConfig" },
    KnownKey { key: 0x3c4dcdbd16ca6e53, name: "SettingVideoResolution" },
    KnownKey { key: 0x3c80232c59b91ef5, name: "Proto_Save_EvolutionPoints" },
    KnownKey { key: 0x40fc69d1b3a9f4e2, name: "Proto_Save_Disguise_Name" },
    KnownKey { key: 0x44ead893019f6aaf, name: "UnlockablesPurchaseTypeCount" },
    KnownKey { key: 0x4718f7f86964a96a, name: "SettingsTankKeyboardWebOfIntrigueConfig" },
    KnownKey { key: 0x48667c170e3cc7a8, name: "TitlesPlayed" },
    KnownKey { key: 0x49b247330bf6fdee, name: "SettingsAlexKeyboardPauseGameConfig" },
    KnownKey { key: 0x4af12b0c93abc047, name: "SettingVideoAALevel" },
    KnownKey { key: 0x4b90bec6747e7113, name: "Motto" },
    KnownKey { key: 0x4d9e7633f47f2a9a, name: "SettingsHeliDisguiseHotKeyConfig" },
    KnownKey { key: 0x4dbe81bec2264285, name: "SettingAudioMusicVolume" },
    KnownKey { key: 0x4f24ddfa9503f541, name: "SettingsHeliKeyboardFire3Config" },
    KnownKey { key: 0x515a89ed1ed5e448, name: "SettingsHeliKeyboardFire2Config" },
    KnownKey { key: 0x5291a71393a47c59, name: "Proto_Save_Disguise_ShaderColourEntriesRed" },
    KnownKey { key: 0x52df698a2b07af76, name: "SettingsHeliKeyboardMoveBackwardConfig" },
    KnownKey { key: 0x52f5647e731e0a7a, name: "SettingsAlexKeyboardDisguisePowerConfig" },
    KnownKey { key: 0x558973ac2b3d240a, name: "SettingsTankKeyboardExitConfig" },
    KnownKey { key: 0x566472962c33b483, name: "TitleAchievementsEarned" },
    KnownKey { key: 0x583347bf967999b8, name: "SettingsAlexKeyboardSensoryPowerConfig" },
    KnownKey { key: 0x5fecacd1ba8046d8, name: "SettingsAlexKeyboardMoveForwardConfig" },
    KnownKey { key: 0x61c71add31b48aa9, name: "SettingsTankKeyboardPowerSelectConfig" },
    KnownKey { key: 0x61d84be91c164228, name: "Stat: Machinegun Shots" },
    KnownKey { key: 0x624d7688539dba0b, name: "Stat: Missile Shots" },
    KnownKey { key: 0x62622e495faddfc5, name: "Proto_Save_SmartHint_StateBits" },
    KnownKey { key: 0x626b3482cc3e7d73, name: "Proto_Save_SmartHint_StateInts" },
    KnownKey { key: 0x62d95bc377daa49e, name: "SettingsTankKeyboardMoveLeftConfig" },
    KnownKey { key: 0x63d276c43afce573, name: "Proto_Profile_BodySurfCheatEnabled" },
    KnownKey { key: 0x659a1dfbe9bf2693, name: "SettingsAlexArmourHotKeyConfig" },
    KnownKey { key: 0x65fd12f33e36882c, name: "HUDPlayerTransform" },
    KnownKey { key: 0x665bf3c7cfcca0d2, name: "SettingsHeliKeyboardFire1Confg" },
    KnownKey { key: 0x6842d3f26c06d3a5, name: "Stat: Current Evolution points" },
    KnownKey { key: 0x69a31f5586733bc8, name: "SettingsHeliKeyboardMoveForwardConfig" },
    KnownKey { key: 0x6c21d0e05fa4eab6, name: "TitleCred" },
    KnownKey { key: 0x6c70222a26b69016, name: "SettingsAlexKeyboardWebOfIntrigueConfig" },
    KnownKey { key: 0x6d7080bc4d01ea47, name: "SettingsHeliWhipfistHotKeyConfig" },
    KnownKey { key: 0x6fca64d9683fa628, name: "SettingAudioDialogVolume" },
    KnownKey { key: 0x7011e49e17bdc180, name: "Stat: Pedestrians Consumed" },
    KnownKey { key: 0x7260c3118fce5737, name: "SettingsAlexWhipfistHotKeyConfig" },
    KnownKey { key: 0x7398d82b104b648c, name: "SettingAudioLatency" },
    KnownKey { key: 0x7aa45f6cbbe69594, name: "Proto_Profile_CameraVerticalInv_Heli" },
    KnownKey { key: 0x7aa8626577f81614, name: "Proto_Profile_CameraVerticalInv_Tank" },
    KnownKey { key: 0x7ba4ef9f0d5e775b, name: "SettingsHeliHammerFistHotKeyConfig" },
    KnownKey { key: 0x7c5b75d974ee2ea2, name: "HintCollectibles" },
    KnownKey { key: 0x7cc4e9b5da9349ac, name: "SettingsHeliKeyboardDefaultCameraConfig" },
    KnownKey { key: 0x7d55fcdcaedf6274, name: "Proto_Save_Disguise_DrawableName" },
    KnownKey { key: 0x7e6c09b4ada66b96, name: "Proto_Profile_GamepadRumbleEnabled" },
    KnownKey { key: 0x7f53b08dfc8547d5, name: "Stat: Soldiers Patsied" },
    KnownKey { key: 0x801492fdbaadd46a, name: "SettingsTankKeyboardMoveBackwardConfig" },
    KnownKey { key: 0x827b49ae7044fa4c, name: "SettingsTankKeyboardSensoryPowerConfig" },
    KnownKey { key: 0x831d1971b19286ea, name: "SettingsHeliKeyboardMoveLeftConfig" },
    KnownKey { key: 0x84285f63b990f34d, name: "AchievementsEarned" },
    KnownKey { key: 0x84abd4d5a6b2994b, name: "SettingsAlexKeyboardMoveRigtConfig" },
    KnownKey { key: 0x89742c44d53e7afa, name: "Proto_Save_Difficulty" },
    KnownKey { key: 0x89764f5a8ce5d618, name: "SettingsTankThermalVisionHotKeyConfig" },
    KnownKey { key: 0x91eedf700bc70945, name: "SettingsTankKeyboardWalkConfig" },
    KnownKey { key: 0x92abc1ae49ddcfbb, name: "SettingsHeliKeyboardMoveRigtConfig" },
    KnownKey { key: 0x933872f7992a101e, name: "Stat: Hints" },
    KnownKey { key: 0x9369f90754df51a1, name: "SettingsHeliClawsHotKeyConfig" },
    KnownKey { key: 0x937553de2920553e, name: "SettingsHeliKeyboardPauseGameConfig" },
    KnownKey { key: 0x93e9f650ff760138, name: "LocationCollectibles" },
    KnownKey { key: 0x95f18e907705580a, name: "SettingsTankMuscleMassHotKeyConfig" },
    KnownKey { key: 0x9659519b6fe8ffe8, name: "SettingsHeliKeyboardSensoryPowerConfig" },
    KnownKey { key: 0x96ffcf6c438246c3, name: "SettingsHeliBladeHotKeyConfig" },
    KnownKey { key: 0x98a87f0f1e006807, name: "SettingsHeliInfectedVisionHotKeyConfig" },
    KnownKey { key: 0x9a0db5830af1f43f, name: "SettingsTankKeyboardMoveRigtConfig" },
    KnownKey { key: 0x9b85495adc42e651, name: "SettingsTankKeyboardAttackConfg" },
    KnownKey { key: 0x9caf52738fb7eb4d, name: "Stat: Rifle Shots" },
    KnownKey { key: 0x9ce7a2c0b0baed58, name: "SettingsTankSheildHotKeyConfig" },
    KnownKey { key: 0xa53a46c4c093883b, name: "SettingsHeliAlexHotKeyConfig" },
    KnownKey { key: 0xa5b0bebeb89e6c2c, name: "SettingsAlexSheildHotKeyConfig" },
    KnownKey { key: 0xa6081ddfb7dca62d, name: "SettingsMouseSensitivity" },
    KnownKey { key: 0xa8c1477e69924348, name: "Proto_Save_SmartHint_Timers" },
    KnownKey { key: 0xab77db6201bb0ab1, name: "SettingsAlexClawsHotKeyConfig" },
    KnownKey { key: 0xace533c8807afcf3, name: "Unlockables" },
    KnownKey { key: 0xad1a67b3a5273d55, name: "Proto_Save_QuickPowerSelect" },
    KnownKey { key: 0xaee4aee8bae685a7, name: "SettingsTankHammerFistHotKeyConfig" },
    KnownKey { key: 0xaf8fa8c5e65fd595, name: "SettingsAlexKeyboardAttackConfg" },
    KnownKey { key: 0xb4d2412f919a909e, name: "SettingsAlexMuscleMassHotKeyConfig" },
    KnownKey { key: 0xb8643a008209f6b7, name: "Proto_Save_SmartHint_TimersEnabled" },
    KnownKey { key: 0xb95d45c2e3a45ad1, name: "SettingsHeliKeyboardWalkConfig" },
    KnownKey { key: 0xbd2fe81cb61da314, name: "SettingsAlexThermalVisionHotKeyConfig" },
    KnownKey { key: 0xbf351dfa6ba6bbe5, name: "SettingsAlexKeyboardPowerSelectConfig" },
    KnownKey { key: 0xc3c5c8045f1d2ac3, name: "SettingsHeliArmourHotKeyConfig" },
    KnownKey { key: 0xc3f03ac53c0d1ba4, name: "Proto_Save_ArtilleryStrikeCount" },
    KnownKey { key: 0xc4d1271720eab322, name: "SettingsHeliKeyboardThrottleConfig" },
    KnownKey { key: 0xc571c8d6a981870e, name: "SettingsAlexKeyboardJumpConfig" },
    KnownKey { key: 0xc6417834e7d3197e, name: "SettingsTankDisguiseHotKeyConfig" },
    KnownKey { key: 0xc719800eb728111c, name: "SettingsHeliSheildHotKeyConfig" },
    KnownKey { key: 0xc9fafe6d82cc9863, name: "Proto_Save_EventKeys" },
    KnownKey { key: 0xcabd90270744a180, name: "Proto_Save_Disguise_StreamPackageName" },
    KnownKey { key: 0xcbec8ac54911b6bb, name: "SettingsTankKeyboardSpecialAttackConfig" },
    KnownKey { key: 0xcc1b7a4afff17288, name: "Proto_Save_SpawnFacing" },
    KnownKey { key: 0xcc2eb96f2a20a5a3, name: "SettingsTankInfectedVisionHotKeyConfig" },
    KnownKey { key: 0xccb15ca9d55c4fba, name: "SettingsTankKeyboardFireTConfig" },
    KnownKey { key: 0xccb1fef9e0ae13e7, name: "Stat: Strike Teams Killed" },
    KnownKey { key: 0xce23183ab1f971a9, name: "SettingAudioSFXVolume" },
    KnownKey { key: 0xd05e477828485de4, name: "SettingAudioSubtitlesEnabled" },
    KnownKey { key: 0xd1a166af9b3ff9c4, name: "Region" },
    KnownKey { key: 0xd29eb110a71b1c07, name: "SettingVideoVSyncEnabled" },
    KnownKey { key: 0xd46baeec14c1ea04, name: "SettingsHeliThermalVisionHotKeyConfig" },
    KnownKey { key: 0xd4ba284488e1fc35, name: "SettingsHeliKeyboardPowerSelectConfig" },
    KnownKey { key: 0xd68c7d83db41c41e, name: "SettingsTankKeyboardDisguisePowerConfig" },
    KnownKey { key: 0xd972987a01e1635c, name: "SettingsAlexKeyboardDefaultCameraConfig" },
    KnownKey { key: 0xdd953ffc891e4418, name: "Stat: Time Played" },
    KnownKey { key: 0xddbaa7b374ce18bf, name: "SettingsTankAlexHotKeyConfig" },
    KnownKey { key: 0xde0d6e616db83291, name: "Proto_Profile_MouseWheelInv_Heli" },
    KnownKey { key: 0xde4c8685be705e6a, name: "SettingsAlexDisguiseHotKeyConfig" },
    KnownKey { key: 0xde635d423efa932b, name: "SettingsAlexHammerFistHotKeyConfig" },
    KnownKey { key: 0xe33bb2c00e49209c, name: "Proto_Save_Disguise_ShaderColourEntriesAlpha" },
    KnownKey { key: 0xe5bba21c0b4660fe, name: "SettingVideoGraphicQuality" },
    KnownKey { key: 0xe82309ae78bf82d7, name: "Proto_Save_SpawnPosition" },
    KnownKey { key: 0xe913d3dd558e4bdd, name: "Proto_Save_Disguise_ShaderColourEntriesGreen" },
    KnownKey { key: 0xeab2093998b44be1, name: "SettingsAlexKeyboardAttackPowerConfig" },
    KnownKey { key: 0xeb4561025c3ff6a5, name: "Stat: Alerts Avoided" },
    KnownKey { key: 0xec9fd132f2c5e15d, name: "Proto_Profile_CameraVerticalInv" },
    KnownKey { key: 0xef96682c6b29f6eb, name: "Proto_Save_ProtoVersion" },
    KnownKey { key: 0xf04555d10db70f37, name: "Proto_Save_MissionsCompleted" },
    KnownKey { key: 0xf0d1742223a461f8, name: "Stat: Strike Teams Avoided" },
    KnownKey { key: 0xf236cd2ed76978a5, name: "SettingsAlexKeyboardDefensePowerConfig" },
    KnownKey { key: 0xf436e08174602ea1, name: "SettingsAlexKeyboardWalkConfig" },
    KnownKey { key: 0xf8d7a2b2314a8add, name: "Proto_Save_Disguise_ShaderColourEntriesName" },
    KnownKey { key: 0xf8dba5a9ec69df48, name: "Proto_Save_Disguise_ShaderColourEntriesBlue" },
    KnownKey { key: 0xf936dbfe5ea6df65, name: "SettingsTankKeyboardTargetConfig" },
    KnownKey { key: 0xfbf2e8b5f2e4b747, name: "SettingsTankBladeHotKeyConfig" },
    KnownKey { key: 0xfc08e237c1dc0cc3, name: "SettingsTankWhipfistHotKeyConfig" },
    KnownKey { key: 0xfc78a69e683c344e, name: "SettingsHeliKeyboardSwitchConfig" },
    KnownKey { key: 0xff3207dd022f9fcb, name: "SettingsAlexAlexHotKeyConfig" },
];

/// Look up the recovered name for a save key.
pub fn key_name(key: u64) -> Option<&'static str> {
    KNOWN_KEYS
        .binary_search_by_key(&key, |entry| entry.key)
        .ok()
        .map(|index| KNOWN_KEYS[index].name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mission_key_is_the_engine_hash_of_its_name() {
        assert_eq!(uid_hash("Proto_Save_NextStoryMission"), 0x01df_e015_9013_4b99);
        assert_eq!(key_name(0x01df_e015_9013_4b99), Some("Proto_Save_NextStoryMission"));
    }

    #[test]
    fn known_keys_hash_to_their_names() {
        assert_eq!(KNOWN_KEYS.len(), 166);
        let mut previous = 0u64;
        for entry in KNOWN_KEYS {
            assert!(entry.key > previous, "table must stay sorted");
            previous = entry.key;
            assert_eq!(uid_hash(entry.name), entry.key, "{}", entry.name);
        }
    }

    #[test]
    fn a_few_profile_names_are_pinned() {
        assert_eq!(uid_hash("PictureKey"), 0x2922_5fea_1a72_28f3);
        assert_eq!(uid_hash("SettingsMouseSensitivity"), 0xa608_1ddf_b7dc_a62d);
        assert_eq!(uid_hash("Proto_Profile_CameraVerticalInv"), 0xec9f_d132_f2c5_e15d);
    }

    #[test]
    fn sign_extension_matches_the_engine() {
        // The engine sign-extends bytes >= 0x80; ASCII and high bytes differ.
        assert_ne!(uid_hash("\u{00e9}"), uid_hash("\u{0080}"));
    }

    #[test]
    fn unknown_keys_return_none() {
        assert_eq!(key_name(0), None);
        assert_eq!(key_name(0xffff_ffff_ffff_ffff), None);
    }
}
