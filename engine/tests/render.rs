use flipbook_score_engine::{compose, render, Note, SAMPLE_RATE};

const EVEN: &str =
    r#"{"rule":"euclidean","pulses":5,"steps":16,"rotate":0,"step":0.25,"gate":0.9,"chance":1}"#;
const RULES: [&str; 3] = [
    r#"{"rule":"markov","order":2,"octaves":2,"octave":1}"#,
    r#"{"rule":"logistic","r":3.95,"octaves":2,"octave":1}"#,
    r#"{"rule":"lsystem","axiom":"A","grammar":{"A":"A+B","B":"A--B"},"iterations":6,"octaves":2,"octave":0}"#,
];
const MODES: [&str; 12] = [
    "major",
    "minor",
    "harmonic_minor",
    "dorian",
    "phrygian",
    "lydian",
    "mixolydian",
    "major_pentatonic",
    "minor_pentatonic",
    "blues",
    "whole_tone",
    "chromatic",
];

fn part(id: &str, rhythm: &str, melody: &str) -> String {
    format!(r#"{{"id":"{id}","rhythm":{rhythm},"melody":{melody}}}"#)
}
fn score(seed: u32, mode: &str, duration: f64, parts: &str) -> String {
    format!(
        r#"{{"seed":{seed},"duration":{duration},"beatsPerBar":4,"bpm":120,"scale":{{"root":45,"mode":"{mode}"}},"parts":[{parts}]}}"#
    )
}
fn notes(json: &str) -> Vec<Note> {
    compose(json.as_bytes()).unwrap().1
}
fn pitches(json: &str) -> Vec<i32> {
    notes(json).iter().map(|n| n.pitch).collect()
}

#[test]
fn every_rule_repeats_with_its_seed_and_changes_with_another() {
    for rule in RULES {
        let make = |seed| pitches(&score(seed, "minor", 10.0, &part("a", EVEN, rule)));
        assert!(make(1).len() > 20);
        assert_eq!(make(1), make(1));
        assert_ne!(make(1), make(2), "{rule}");
    }
}

#[test]
fn every_note_belongs_to_the_scale() {
    for (mode, size) in MODES.iter().zip([7, 7, 7, 7, 7, 7, 7, 5, 5, 6, 6, 12]) {
        for rule in RULES {
            for seed in 0..20 {
                let found = pitches(&score(seed, mode, 30.0, &part("a", EVEN, rule)));
                let mut names: Vec<i32> = found.iter().map(|p| (p - 45).rem_euclid(12)).collect();
                names.sort_unstable();
                names.dedup();
                assert!(names.len() <= size, "{mode} {rule}");
                if *mode == "minor_pentatonic" {
                    assert!(names.iter().all(|n| [0, 3, 5, 7, 10].contains(n)));
                }
                assert!(found.iter().all(|p| (24..=108).contains(p)));
            }
        }
    }
}

#[test]
fn a_new_part_leaves_the_others_unchanged() {
    let a = part("a", EVEN, RULES[0]);
    let both = format!("{a},{}", part("b", EVEN, RULES[1]));
    let only = |id: &str, json: &str| -> Vec<Note> {
        notes(json).into_iter().filter(|n| n.part == id).collect()
    };
    assert_eq!(
        only("a", &score(1, "minor", 5.0, &a)),
        only("a", &score(1, "minor", 5.0, &both))
    );
}

#[test]
fn chance_removes_hits_the_same_way_each_time() {
    let some = EVEN.replace(r#""chance":1"#, r#""chance":0.5"#);
    let count = |rhythm: &str| notes(&score(1, "minor", 30.0, &part("a", rhythm, RULES[0]))).len();
    assert!(count(&some) < count(EVEN) && count(&some) > 0);
    assert_eq!(count(&some), count(&some));
    assert_eq!(count(&EVEN.replace(r#""chance":1"#, r#""chance":0"#)), 0);
}

#[test]
fn written_notes_repeat_in_order() {
    let melody = r#"{"rule":"notes","notes":[60,64,67],"octave":0}"#;
    let found = pitches(&score(1, "minor", 5.0, &part("a", EVEN, melody)));
    assert_eq!(found[..4], [60, 64, 67, 60]);
}

#[test]
fn notes_are_sorted_and_end_inside_the_track() {
    let parts = format!(
        "{},{}",
        part("a", EVEN, RULES[0]),
        part("b", EVEN, RULES[1])
    );
    let found = notes(&score(1, "minor", 5.3, &parts));
    assert!(found.windows(2).all(|w| w[0].time <= w[1].time));
    assert!(found.iter().all(|n| n.time + n.duration <= 5.3 + 1e-9));
    assert!(found.iter().all(|n| n.velocity > 0.0 && n.velocity <= 1.0));
}

#[test]
fn renders_the_requested_length_at_a_safe_level() {
    let many: Vec<String> = (0..32)
        .map(|i| part(&format!("p{i}"), EVEN, RULES[0]))
        .collect();
    let track = render(score(1, "minor", 1.5, &many.join(",")).as_bytes()).unwrap();
    let left = &track.audio.left;
    assert_eq!(left.len(), SAMPLE_RATE * 3 / 2);
    assert_eq!(left.len(), track.audio.right.len());
    let peak = left.iter().fold(0.0f32, |max, v| max.max(v.abs()));
    assert!((0.3..=0.981).contains(&peak), "peak {peak}");
}

#[test]
fn plays_the_right_pitch() {
    let rhythm = r#"{"rule":"steps","pattern":"x","step":4,"gate":1,"chance":1}"#;
    let melody = r#"{"rule":"notes","notes":[69],"octave":0}"#;
    let track = render(score(1, "minor", 1.0, &part("a", rhythm, melody)).as_bytes()).unwrap();
    // The strength of one frequency in the sound.
    let strength = |freq: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in track.audio.left.iter().enumerate() {
            let phase = std::f64::consts::TAU * freq * i as f64 / SAMPLE_RATE as f64;
            re += *v as f64 * phase.cos();
            im += *v as f64 * phase.sin();
        }
        re.hypot(im)
    };
    assert!(strength(440.0) > 10.0 * strength(466.16));
    assert!(strength(440.0) > 10.0 * strength(415.3));
}

#[test]
fn zero_pulses_is_silence() {
    let none = EVEN.replace(r#""pulses":5"#, r#""pulses":0"#);
    let track = render(score(1, "minor", 1.0, &part("a", &none, RULES[0])).as_bytes()).unwrap();
    assert!(track.notes.is_empty());
    assert!(track.audio.left.iter().all(|v| *v == 0.0));
}

#[test]
fn explains_invalid_scores() {
    let message = |json: &str| compose(json.as_bytes()).err().map(|e| e.0).unwrap();
    assert!(message("{").contains("EOF"));
    let good = score(1, "minor", 1.0, &part("a", EVEN, RULES[0]));
    let with = |from: &str, to: &str| message(&good.replace(from, to));
    assert_eq!(
        with(r#""pulses":5"#, r#""pulses":17"#),
        "parts[0].rhythm.pulses must be from 0 to 16"
    );
    assert!(with(r#""steps":16"#, r#""steps":0"#).contains("steps"));
    assert!(with(r#""duration":1"#, r#""duration":61"#).starts_with("duration"));
    assert!(with(r#""duration":1"#, r#""duration":0"#).starts_with("duration"));
    assert!(with(r#""bpm":120"#, r#""bpm":0"#).starts_with("bpm"));
    assert!(with("markov", "random").contains("random"));
    assert!(with(r#""octaves":2"#, r#""octaves":0"#).contains("octaves"));
}
