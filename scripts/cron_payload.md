# AUTONOMOUS BLOCK (prototype-rs)
Goal: 100% sandbox-side completion. NO questions. Same subtask times out 2x = HONEST DEFERRAL + skip.

## Steps
0. cron list — rebuild only if missing OR run_count>=40
1. export PATH=/home/z/my-project/.cargo/bin:$PATH CARGO_HOME=/home/z/my-project/.cargo RUSTUP_HOME=/home/z/my-project/.rustup; cargo --version. crates/ missing → cd /home/z/my-project && tar xzf prototype-rs.tar.gz. disk>90% → rm -rf target/. JUNK: rm -rf tools/rea-rea-agents-*; media <=20 MP4s; rm media/*.png
2. Read /home/z/my-project/prototype-rs/PROGRESS.md top 80 lines. next = headline block + 1
3. Implement one block (~15 min): NEXT-UP priority (1) HONEST DEFERRALS close (NIS cutscene takes, scripts.rcf/shaders.rcf/frevents.lua decode, ADM.zip), (2) Alex montage, (3) frontend/HUD, (4) NIS camera-take, (5) full-map flyover. English. RDFT OFF
4. cargo test --workspace; cargo build -p prototype-android --features winit-app; cargo build -p prototype-render --features render-wgpu; cargo check 3 android targets. ZERO errors/warnings
5. media/NN_<desc>.mp4 (next NN=max+1, 5s, 480p, 150 frames@30fps). Pixel-verify >=1 frame: distinct 5-bit >100 AND non-white >=95%. Update PROGRESS.md <200 lines headline top. git commit. tarball refresh. NEVER add source/ or tools/rea-*
