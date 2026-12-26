//! Times the engine natively. Used by scripts/compare-speed.mjs: bench <input.json> <runs>
use std::{env, fs, time::Instant};

fn main() {
    let args: Vec<String> = env::args().collect();
    let json = fs::read(&args[1]).unwrap();
    let runs: usize = args[2].parse().unwrap();
    let mut times = Vec::new();
    let mut sum = 0u64;
    for _ in 0..runs {
        let start = Instant::now();
        let audio = flipbook_score_engine::render(&json).unwrap().audio;
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        // FNV-1a over the samples, to prove that both builds make the same sound.
        sum = 0xcbf29ce484222325;
        for v in audio.left.iter().chain(&audio.right) {
            for byte in v.to_le_bytes() {
                sum = (sum ^ byte as u64).wrapping_mul(0x100000001b3);
            }
        }
    }
    println!("{{\"times\":{times:?},\"hash\":\"{sum:016x}\"}}");
}
