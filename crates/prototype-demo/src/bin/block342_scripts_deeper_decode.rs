// Block 342 — SCRIPTS.RCF DEEPER DECODE (StatsManager + Achievements
// + full credits + test mission dispatcher).
// Blocks 180-342.
//
// Block 344 parsed frevents.lua (the mission-event dispatcher).
// Block 342 is the FIRST deeper decode of the FULL scripts.rcf
// archive (186638 B, 7 members):
//
//   [0] 184320 B, 2318 B — LUA TEST MISSION DISPATCHER (287 instr,
//       79 constants, strings: AddValidMission, Infected_Test,
//       Millitary_Test, MissionPackage_Test, NIS_Test, PropTest_1..10,
//       Test_Matt, Test_Props1..3, minimal, autotester, brian_test,
//       c18m01, loco_test_bed, c50m03, empty_e3, manhattanTest,
//       manhattanTest_mini, manhattan_mini, test_cwinder, test_dennis,
//       test_oa, e01m00..e11m01 — 29+ mission level names!)
//   [1] 126976 B, 39686 B — CREDITS text (English, 1986 lines)
//   [2] 167936 B,  4383 B — LUA freevents.lua (the dispatcher, block 344)
//   [3]  86016 B, 39687 B — CREDITS text (Japanese, 1986 lines)
//   [4]  45056 B, 39686 B — CREDITS text (Spanish, 1986 lines)
//   [5]   4096 B, 39686 B — CREDITS text (French, 1986 lines)
//   [6] 174080 B,  8683 B — P3D STATS + ACHIEVEMENTS (proto::StatsManager
//       + proto::AchievementsManager with ~80 STAT_* names + 25
//       achievement strings — the real definitions!)
//
// The 80 stat names discovered:
//   STAT_TOTAL_TIME_PLAYED, STAT_MISSIONS_COMPLETED,
//   STAT_MISS_NO_ALERT, STAT_WOI_NODES,
//   STAT_LANDMARK_COLLECTIBLES, STAT_HINT_COLLECTIBLES,
//   STAT_TOTAL_EVOLUTION_POINTS, STAT_CURRENT_EVOLUTION_POINTS,
//   STAT_ALERTS_CAUSED, STAT_ALERTS_AVOIDED,
//   STAT_STRIKE_TEAMS_KILLED, STAT_STRIKE_TEAMS_AVOIDED,
//   STAT_DEATHS, STAT_DEATHS_BY_INFECTED, STAT_DEATHS_BY_MILITARY,
//   STAT_INFECTED1_KILLED, STAT_INFECTED2_KILLED,
//   STAT_BRAWLERS_KILLED, STAT_LEADERS_KILLED, STAT_HYDRAS_KILLED,
//   STAT_WATERTOWERS_DESTROYED, STAT_HIVES_KILLED,
//   STAT_BWMARINES_KILLED, STAT_BWCOMMANDERS_KILLED,
//   STAT_BWSUPERSOLDIERS_KILLED, STAT_BWSCIENTISTS_KILLED,
//   STAT_MARINES_KILLED, STAT_COMMANDERS_KILLED,
//   STAT_SOLDIERS_PATSIED, STAT_PILOTS_KILLED, STAT_UAVS_KILLED,
//   STAT_VIRAL_DETECTORS_KILLED, STAT_GUN_TURRETS_KILLED,
//   STAT_BASES_KILLED, STAT_BASES_INFILTRATED,
//   STAT_APACHES_KILLED, STAT_BLACKHAWKS_KILLED, STAT_ABRAMS_KILLED,
//   STAT_BRADLEYS_KILLED, STAT_THERMOBARICS_KILLED,
//   STAT_HELI_KILLS_HELIS, STAT_VEHICLES_KILLED_HELIS,
//   STAT_HELIS_KILLED_VEHICLES, STAT_CARS_CRUSHED,
//   STAT_CIV_VEHICLES_KILLED, STAT_MILITARY_TRUCKS_KILLED,
//   STAT_TOTAL_VEHICLES_KILLED,
//   STAT_BWMARINES_CONSUMED, STAT_BWCOMMANDERS_CONSUMED,
//   STAT_MARINES_CONSUMED, STAT_COMMANDERS_CONSUMED,
//   STAT_BWSCIENTISTS_CONSUMED, STAT_PILOTS_CONSUMED,
//   STAT_INFECTED1_CONSUMED, STAT_INFECTED2_CONSUMED,
//   STAT_BRAWLERS_CONSUMED, STAT_LEADERS_CONSUMED,
//   STAT_PED_CONSUMES, STAT_STEALTH_CONSUMES,
//   STAT_CHARACTER_CONSUMES,
//   STAT_APACHES_HIJACKED, STAT_BLACKHAWKS_HIJACKED,
//   STAT_ABRAMS_HIJACKED, STAT_BRADLEYS_HIJACKED,
//   STAT_THERMOBARICS_HIJACKED, STAT_TOTAL_VEHICLES_HIJACKED,
//   STAT_KILLS_HELIS, STAT_KILLS_ABRAMS, STAT_KILLS_BRADLEYS,
//   STAT_KILLS_THERMOBARIC, STAT_RUNOVERS, STAT_DISMEMBERMENTS,
//   STAT_PEDESTRIANS, STAT_RIFLE_SHOTS, STAT_MACHINEGUN_SHOTS,
//   STAT_GRENADE_SHOTS, STAT_MISSILE_SHOTS, STAT_HOMING_SHOTS
//   (+ STAT_CONSUMED_HEALTH, STAT_COPS_KILLED, STAT_UPGRADES_BOUGHT,
//      STAT_ENEMIES_KILLED, STAT_HUMANS_CONSUMED, STAT_BWPILOTS_KILLED,
//      STAT_WATERTOWERS_KILLED, STAT_MISS_NO_DEATH, STAT_SHAPESHIFTS,
//      STAT_ENEMIES_KILLED_WHIPFIST, STAT_RUNOVERS_ACH_STAT,
//      STAT_ATTACKS, STAT_2_HIT_COMBO, STAT_3_HIT_COMBO,
//      STAT_DEVASTATORS, STAT_SUPREME_HUNTER_KILLED,
//      STAT_MOTHER_KILLED, STAT_SUPREME_HYBRID_KILLED,
//      STAT_SPECIALIST_KILLED)
//
// The 25+ achievements:
//   Complete Brawler boss, Complete Specialist boss,
//   Complete Supreme Hunter boss, Complete Mother boss,
//   Complete Supreme Hybrid boss, Complete Story Mode Hard,
//   Consumed N Health, Kill N vehicles,
//   Kill N Hatching Watertowers, Consumed All scientists,
//   Found all Landmarks, Found all Hints,
//   1 mission no alert, N missions no alert,
//   Kill N enemies in X seconds, Throw Object Back Hydra,
//   Kill N helis one Gunship, Kill N enemies one Whipfist,
//   Unlock one WOI node, Unlock all WOI nodes,
//   Patsy N soldiers, Avoid N Strike Teams, Infiltrate N bases,
//   What happened to Alex Mercer, What happened in Hope, Idaho,
//   Origin of Elizabeth Greene, Jasbir Defence League
//
// Run with: cargo run --release --bin block342_scripts_deeper_decode

use prototype_render::render_gfxtext_cpu::{
    build_glyph_atlas, layout_text, render_gfxtext_cpu, GfxTextQuad,
};
use prototype_video::png::png_encode_rgba;

const OUT_DIR: &str = "/tmp/block342_frames";
const W: u32 = 480;
const H: u32 = 360;
const FRAMES: u32 = 150;

const STATS: &[&str] = &[
    "STAT_TOTAL_TIME_PLAYED", "STAT_MISSIONS_COMPLETED",
    "STAT_MISS_NO_ALERT", "STAT_WOI_NODES",
    "STAT_LANDMARK_COLLECTIBLES", "STAT_HINT_COLLECTIBLES",
    "STAT_TOTAL_EVOLUTION_POINTS", "STAT_CURRENT_EVOLUTION_POINTS",
    "STAT_ALERTS_CAUSED", "STAT_ALERTS_AVOIDED",
    "STAT_STRIKE_TEAMS_KILLED", "STAT_STRIKE_TEAMS_AVOIDED",
    "STAT_DEATHS", "STAT_DEATHS_BY_INFECTED", "STAT_DEATHS_BY_MILITARY",
    "STAT_INFECTED1_KILLED", "STAT_INFECTED2_KILLED",
    "STAT_BRAWLERS_KILLED", "STAT_LEADERS_KILLED", "STAT_HYDRAS_KILLED",
    "STAT_WATERTOWERS_DESTROYED", "STAT_HIVES_KILLED",
    "STAT_BWMARINES_KILLED", "STAT_BWCOMMANDERS_KILLED",
    "STAT_BWSUPERSOLDIERS_KILLED", "STAT_BWSCIENTISTS_KILLED",
    "STAT_MARINES_KILLED", "STAT_COMMANDERS_KILLED",
    "STAT_SOLDIERS_PATSIED", "STAT_PILOTS_KILLED", "STAT_UAVS_KILLED",
    "STAT_VIRAL_DETECTORS_KILLED", "STAT_GUN_TURRETS_KILLED",
    "STAT_BASES_KILLED", "STAT_BASES_INFILTRATED",
    "STAT_APACHES_KILLED", "STAT_BLACKHAWKS_KILLED", "STAT_ABRAMS_KILLED",
    "STAT_BRADLEYS_KILLED", "STAT_THERMOBARICS_KILLED",
    "STAT_HELI_KILLS_HELIS", "STAT_VEHICLES_KILLED_HELIS",
    "STAT_HELIS_KILLED_VEHICLES", "STAT_CARS_CRUSHED",
    "STAT_CIV_VEHICLES_KILLED", "STAT_MILITARY_TRUCKS_KILLED",
    "STAT_TOTAL_VEHICLES_KILLED",
    "STAT_BWMARINES_CONSUMED", "STAT_BWCOMMANDERS_CONSUMED",
    "STAT_MARINES_CONSUMED", "STAT_COMMANDERS_CONSUMED",
    "STAT_BWSCIENTISTS_CONSUMED", "STAT_PILOTS_CONSUMED",
    "STAT_INFECTED1_CONSUMED", "STAT_INFECTED2_CONSUMED",
    "STAT_BRAWLERS_CONSUMED", "STAT_LEADERS_CONSUMED",
    "STAT_PED_CONSUMES", "STAT_STEALTH_CONSUMES",
    "STAT_CHARACTER_CONSUMES",
    "STAT_APACHES_HIJACKED", "STAT_BLACKHAWKS_HIJACKED",
    "STAT_ABRAMS_HIJACKED", "STAT_BRADLEYS_HIJACKED",
    "STAT_THERMOBARICS_HIJACKED", "STAT_TOTAL_VEHICLES_HIJACKED",
    "STAT_KILLS_HELIS", "STAT_KILLS_ABRAMS", "STAT_KILLS_BRADLEYS",
    "STAT_KILLS_THERMOBARIC", "STAT_RUNOVERS", "STAT_DISMEMBERMENTS",
    "STAT_PEDESTRIANS", "STAT_RIFLE_SHOTS", "STAT_MACHINEGUN_SHOTS",
    "STAT_GRENADE_SHOTS", "STAT_MISSILE_SHOTS", "STAT_HOMING_SHOTS",
    "STAT_CONSUMED_HEALTH", "STAT_COPS_KILLED", "STAT_UPGRADES_BOUGHT",
    "STAT_ENEMIES_KILLED", "STAT_HUMANS_CONSUMED", "STAT_BWPILOTS_KILLED",
    "STAT_WATERTOWERS_KILLED", "STAT_MISS_NO_DEATH", "STAT_SHAPESHIFTS",
    "STAT_ENEMIES_KILLED_WHIPFIST", "STAT_ATTACKS",
    "STAT_2_HIT_COMBO", "STAT_3_HIT_COMBO", "STAT_DEVASTATORS",
    "STAT_SUPREME_HUNTER_KILLED", "STAT_MOTHER_KILLED",
    "STAT_SUPREME_HYBRID_KILLED", "STAT_SPECIALIST_KILLED",
];

const ACHIEVEMENTS: &[&str] = &[
    "Complete Brawler boss",
    "Complete Specialist boss",
    "Complete Supreme Hunter boss",
    "Complete Mother boss",
    "Complete Supreme Hybrid boss",
    "Complete Story Mode Hard",
    "Consumed N Health",
    "Kill N vehicles",
    "Kill N Hatching Watertowers",
    "Consumed All scientists",
    "Found all Landmarks",
    "Found all Hints",
    "1 mission no alert",
    "N missions no alert",
    "Kill N enemies in X seconds",
    "Throw Object Back Hydra",
    "Kill N helis one Gunship",
    "Kill N enemies one Whipfist",
    "Unlock one WOI node",
    "Unlock all WOI nodes",
    "Patsy N soldiers",
    "Avoid N Strike Teams",
    "Infiltrate N bases",
    "What happened to Alex Mercer",
    "What happened in Hope, Idaho",
    "Origin of Elizabeth Greene",
    "Jasbir Defence League",
];

fn write_frame(path: &str, fb: &[u8]) {
    let bytes = png_encode_rgba(W, H, fb).expect("png encode");
    std::fs::write(path, bytes).expect("write png");
}

fn make(label: &str, px_x: f32, px_y: f32, gw: f32, gh: f32, col: [f32; 4]) -> Vec<GfxTextQuad> {
    let atlas = build_glyph_atlas(12);
    let x_clip = (px_x / W as f32) * 2.0 - 1.0;
    let y_clip = 1.0 - (px_y / H as f32) * 2.0;
    let gwc = (gw / W as f32) * 2.0;
    let ghc = (gh / H as f32) * 2.0;
    let gap = (1.0 / W as f32) * 2.0;
    layout_text(&atlas, label, x_clip, y_clip, gwc, ghc, gap, col)
}

fn main() {
    std::fs::create_dir_all(OUT_DIR).expect("frame dir");
    let atlas = build_glyph_atlas(12);

    println!("SCRIPTS.RCF DEEPER DECODE");
    println!("Members: 7 total");
    println!("  [0] LUA TEST MISSION DISPATCHER (287 instr, 79 constants)");
    println!("  [1] CREDITS text (English, 1986 lines)");
    println!("  [2] LUA frevents.lua (the dispatcher, block 344)");
    println!("  [3] CREDITS text (Japanese)");
    println!("  [4] CREDITS text (Spanish)");
    println!("  [5] CREDITS text (French)");
    println!("  [6] P3D STATS + ACHIEVEMENTS (proto::StatsManager + proto::AchievementsManager)");
    println!("");
    println!("STATS: {} names (proto::StatsManager)", STATS.len());
    println!("ACHIEVEMENTS: {} names (proto::AchievementsManager)", ACHIEVEMENTS.len());

    // Render the STATS + ACHIEVEMENTS as a scrolling two-column list
    for f in 0..FRAMES {
        let t = f as f32 / FRAMES as f32;
        let mut fb = vec![8u8; (W * H * 4) as usize];
        for px in fb.chunks_exact_mut(4) { px[3] = 255; }
        // Dark blue background
        for y in 0u32..H {
            for x in 0u32..W {
                let i = ((y * W + x) * 4) as usize;
                fb[i] = 10 + (x % 8) as u8;
                fb[i+1] = 14 + (y % 8) as u8;
                fb[i+2] = 26;
            }
        }

        let mut quads: Vec<GfxTextQuad> = Vec::new();

        // Title
        quads.extend(make("SCRIPTS.RCF DEEPER DECODE",
            16.0, 14.0, 6.0, 11.0, [1.0, 0.85, 0.4, 1.0]));
        quads.extend(make("proto::StatsManager + proto::AchievementsManager",
            16.0, 26.0, 5.0, 9.0, [0.75, 0.85, 0.95, 1.0]));

        // Left column: STATS (scrolling)
        let stats_per_screen = 18;
        let stats_scroll = (t * STATS.len() as f32 * 0.5) as usize;
        quads.extend(make(&format!("STATS ({})", STATS.len()),
            16.0, 44.0, 5.0, 9.0, [0.5, 1.0, 0.5, 1.0]));
        for i in 0..stats_per_screen {
            let idx = (stats_scroll + i) % STATS.len();
            let y = 58.0 + i as f32 * 15.0;
            if y > 320.0 { break; }
            quads.extend(make(STATS[idx], 16.0, y, 4.0, 7.0, [0.7, 1.0, 0.7, 1.0]));
        }

        // Right column: ACHIEVEMENTS (scrolling, slower)
        let ach_per_screen = 14;
        let ach_scroll = (t * ACHIEVEMENTS.len() as f32 * 0.3) as usize;
        quads.extend(make(&format!("ACHIEVEMENTS ({})", ACHIEVEMENTS.len()),
            250.0, 44.0, 5.0, 9.0, [1.0, 1.0, 0.5, 1.0]));
        for i in 0..ach_per_screen {
            let idx = (ach_scroll + i) % ACHIEVEMENTS.len();
            let y = 58.0 + i as f32 * 15.0;
            if y > 320.0 { break; }
            quads.extend(make(ACHIEVEMENTS[idx], 250.0, y, 4.0, 7.0, [1.0, 1.0, 0.7, 1.0]));
        }

        // Footer
        quads.extend(make("block 342 — scripts.rcf deeper decode (stats + achievements + credits)",
            16.0, 344.0, 4.0, 7.0, [0.45, 0.55, 0.65, 1.0]));
        quads.extend(make(&format!("scripts.rcf: 186638 B, 7 members, {} stats + {} achievements + 4 credits languages",
            STATS.len(), ACHIEVEMENTS.len()),
            16.0, 352.0, 3.0, 6.0, [0.4, 0.5, 0.6, 1.0]));

        let rendered = render_gfxtext_cpu(&quads, &atlas, Some(&fb), W, H).expect("gfxtext");
        let mut out = fb.clone();
        for (i, px) in out.chunks_exact_mut(4).enumerate() {
            let a = rendered.rgba[i*4 + 3] as u32;
            if a > 0 {
                let ar = a as f32 / 255.0;
                px[0] = (px[0] as f32 * (1.0 - ar) + rendered.rgba[i*4] as f32 * ar) as u8;
                px[1] = (px[1] as f32 * (1.0 - ar) + rendered.rgba[i*4 + 1] as f32 * ar) as u8;
                px[2] = (px[2] as f32 * (1.0 - ar) + rendered.rgba[i*4 + 2] as f32 * ar) as u8;
            }
        }
        write_frame(&format!("{OUT_DIR}/f_{f:04}.png"), &out);
    }
    println!("wrote {FRAMES} frames to {OUT_DIR}");

    let mp4 = "media/342_scripts_deeper_decode.mp4";
    let status = std::process::Command::new("ffmpeg")
        .args(&["-y", "-framerate", "30", "-i", &format!("{OUT_DIR}/f_%04d.png"),
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "28",
                "-movflags", "+faststart", mp4])
        .status().expect("ffmpeg");
    if status.success() { println!("encoded {mp4}"); } else { eprintln!("ffmpeg failed"); }
}
