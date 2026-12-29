use flipbook_score_engine::{
    compose, plan, render, render_note, render_section, Note, ScoreError, Section, Trial,
    SAMPLE_RATE,
};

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

const SOUNDS: &str = r#"{"wave":{"kind":"additive","partials":[1,"1/2",0.3],"envelope":{"attack":0.005,"decay":1,"sustain":0,"release":0.03}},
"hiss":{"kind":"noise","filter":"high","cutoff":5000,"q":1,"envelope":{"attack":0,"decay":0.1,"sustain":0.5,"release":0.5}}}"#;

fn part(id: &str, rhythm: &str, melody: &str) -> String {
    format!(
        r#"{{"id":"{id}","sound":"wave","from":0,"gain":1,"pan":0,"rhythm":{rhythm},"melody":{melody}}}"#
    )
}
fn score(seed: u32, mode: &str, duration: f64, parts: &str) -> String {
    format!(
        r#"{{"seed":{seed},"duration":{duration},"beatsPerBar":4,"tempo":[{{"beat":0,"bpm":120,"curve":"step"}}],"scale":{{"root":45,"mode":"{mode}"}},"sounds":{SOUNDS},"parts":[{parts}]}}"#
    )
}
/// One part alone, for the whole track.
fn whole(json: &[u8], id: &str) -> Result<Vec<f32>, ScoreError> {
    render_section(json, id, 0..usize::MAX).map(|section| section.samples)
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
    let message = |json: &str| compose(json.as_bytes()).err().map(|e| e.message).unwrap();
    assert!(message("{").contains("EOF"));
    let good = score(1, "minor", 1.0, &part("a", EVEN, RULES[0]));
    let with = |from: &str, to: &str| message(&good.replace(from, to));
    assert_eq!(
        with(r#""pulses":5"#, r#""pulses":17"#),
        "parts[0].rhythm.pulses must be from 0 to 16."
    );
    assert!(with(r#""steps":16"#, r#""steps":0"#).contains("steps"));
    assert!(with(r#""duration":1"#, r#""duration":301"#).starts_with("duration"));
    assert!(with(r#""duration":1"#, r#""duration":0"#).starts_with("duration"));
    assert!(with(r#""bpm":120"#, r#""bpm":0"#).starts_with("tempo[0].bpm"));
    assert!(with(r#"[{"beat":0"#, r#"[{"beat":1"#).contains("beat 0"));
    assert!(with(r#""from":0"#, r#""from":4,"to":4"#).contains("after from"));
    assert!(with(r#""pan":0"#, r#""pan":2"#).contains("pan"));
    assert!(with("markov", "random").contains("random"));
    assert!(with(r#""octaves":2"#, r#""octaves":0"#).contains("octaves"));
}

#[test]
fn noise_repeats_with_its_seed() {
    let hiss = part("a", EVEN, RULES[0]).replace("wave", "hiss");
    let left = |seed| {
        let track = render(score(seed, "minor", 1.0, &hiss).as_bytes()).unwrap();
        track.audio.left
    };
    assert_eq!(left(1), left(1));
    assert_ne!(left(1), left(2));
    // Two notes of the same part do not repeat each other's noise.
    let sound = left(1);
    let second = SAMPLE_RATE / 2; // Step 4 of 16 at 120 bpm.
    assert_ne!(sound[100..200], sound[second + 100..second + 200]);
}

#[test]
fn a_loud_mix_is_turned_down_and_reported() {
    let loud = part("a", EVEN, RULES[0]);
    let quiet = score(1, "minor", 1.0, &loud);
    let gain = |json: &str| render(json.as_bytes()).unwrap().audio.gain;
    assert_eq!(gain(&quiet), 1.0);
    assert!(gain(&quiet.replace("[1,", "[10,")) < 0.8);
}

#[test]
fn the_end_of_the_track_does_not_click() {
    let hiss = part("a", EVEN, RULES[0]).replace("wave", "hiss");
    let track = render(score(1, "minor", 1.0, &hiss).as_bytes()).unwrap();
    assert!(track.audio.left.last().unwrap().abs() < 1e-3);
}

#[test]
fn refuses_missing_sounds_and_too_much_work() {
    let good = part("a", EVEN, RULES[0]);
    let error = |parts: &str, duration| {
        render(score(1, "minor", duration, parts).as_bytes())
            .err()
            .unwrap()
            .message
    };
    assert!(error(&good.replace("wave", "nope"), 1.0).contains("does not exist"));
    let dense = r#"{"rule":"steps","pattern":"x","step":0.0625,"gate":1,"chance":1}"#;
    let heavy = SOUNDS
        .replace(r#"[1,"1/2",0.3]"#, &format!("[{}1]", "1,".repeat(31)))
        .replace(
            r#""sustain":0,"release":0.03"#,
            r#""sustain":1,"release":5"#,
        );
    let json = score(1, "minor", 60.0, &part("a", dense, RULES[0])).replace(SOUNDS, &heavy);
    let error = render(json.as_bytes()).err().unwrap();
    assert!(error.message.contains("too heavy"));
    assert!(error.message.contains(r#"in: "a"."#), "{}", error.message);
}

#[test]
fn a_long_track_may_be_as_dense_as_a_short_one() {
    let dense = r#"{"rule":"steps","pattern":"x","step":0.0625,"gate":1,"chance":1}"#;
    let busy = SOUNDS
        .replace(r#"[1,"1/2",0.3]"#, &format!("[{}1]", "1,".repeat(31)))
        .replace(
            r#""sustain":0,"release":0.03"#,
            r#""sustain":1,"release":1.8"#,
        );
    let make = |duration| {
        let json = score(1, "minor", duration, &part("a", dense, RULES[0]));
        plan(json.replace(SOUNDS, &busy).as_bytes()).map(|_| ())
    };
    assert_eq!(make(60.0).err().map(|e| e.message), None);
    assert_eq!(make(300.0).err().map(|e| e.message), None);
}

const HELD: &str = r#"{"rule":"steps","pattern":"x","step":1,"gate":1,"chance":1}"#;
const RISE: &str = r#"[{"beat":0,"bpm":60,"curve":"step"},{"beat":8,"bpm":120,"curve":"linear"}]"#;
const STEADY: &str = r#"[{"beat":0,"bpm":120,"curve":"step"}]"#;

#[test]
fn every_part_follows_a_tempo_change() {
    let slow = HELD.replace(r#""step":1"#, r#""step":2"#);
    let parts = format!(
        "{},{}",
        part("a", HELD, RULES[0]),
        part("b", &slow, RULES[1])
    );
    let found = notes(&score(1, "minor", 15.0, &parts).replace(STEADY, RISE));
    let times = |id: &str| -> Vec<&Note> { found.iter().filter(|n| n.part == id).collect() };
    let (a, b) = (times("a"), times("b"));
    assert!(b.len() > 8);
    for (i, note) in b.iter().enumerate() {
        assert_eq!(note.time, a[i * 2].time, "both parts use the same clock");
    }
    // Beat 8 is at 8 · ln 2 seconds, and a held note ends exactly where the next one starts.
    assert!((a[8].time - 8.0 * 2f64.ln()).abs() < 1e-9);
    for pair in a.windows(2) {
        assert!((pair[0].time + pair[0].duration - pair[1].time).abs() < 1e-12);
    }
}

#[test]
fn sections_start_and_stop_on_their_beats() {
    let section = part("a", HELD, RULES[0]).replace(r#""from":0"#, r#""from":4,"to":8"#);
    let found = notes(&score(1, "minor", 10.0, &section));
    let times: Vec<f64> = found.iter().map(|n| n.time).collect();
    assert_eq!(times, [2.0, 2.5, 3.0, 3.5]);
    let late = section.replace(r#""from":4,"to":8"#, r#""from":99"#);
    assert!(notes(&score(1, "minor", 10.0, &late)).is_empty());
}

#[test]
fn gain_and_pan_place_a_part() {
    let peaks = |pan: f64, gain: f64| {
        let placed = part("a", HELD, RULES[0]).replace(
            r#""gain":1,"pan":0"#,
            &format!(r#""gain":{gain},"pan":{pan}"#),
        );
        let audio = render(score(1, "minor", 1.0, &placed).as_bytes())
            .unwrap()
            .audio;
        let peak = |side: &[f32]| {
            side.iter()
                .fold(0.0f64, |max, v| max.max(f64::from(v.abs())))
        };
        (peak(&audio.left), peak(&audio.right))
    };
    let (left, right) = peaks(0.0, 1.0);
    assert_eq!(left, right);
    let half = peaks(0.0, 0.5);
    assert!((half.0 / left - 0.5).abs() < 1e-6);
    let (l, r) = peaks(-1.0, 1.0);
    assert!(r < 1e-9 && (l / left - 2f64.sqrt()).abs() < 1e-6);
    let (l, r) = peaks(0.4, 1.0);
    assert!(r > l && ((l * l + r * r) / (2.0 * left * left) - 1.0).abs() < 1e-6);
    assert_eq!(peaks(0.0, 0.0), (0.0, 0.0));
}

#[test]
fn notes_past_the_end_fade_out_and_are_reported() {
    let ring = SOUNDS.replace(r#""release":0.5"#, r#""release":2"#);
    let play = |to: &str| {
        let hiss = part("a", HELD, RULES[0]).replace("wave", "hiss");
        let json = score(
            1,
            "minor",
            4.0,
            &hiss.replace(r#""from":0"#, &format!(r#""from":0{to}"#)),
        );
        render(json.replace(SOUNDS, &ring).as_bytes())
            .unwrap()
            .audio
    };
    let cut = play("");
    assert_eq!(cut.trimmed, ["a"]);
    assert_eq!(cut.left.len(), 4 * SAMPLE_RATE);
    let peak = |sound: &[f32]| sound.iter().fold(0.0f32, |max, v| max.max(v.abs()));
    assert!(cut.left[cut.left.len() - 1].abs() < 1e-9);
    assert!(peak(&cut.left[cut.left.len() - 480..]) < 0.01);
    assert!(peak(&cut.left[cut.left.len() - 24_000..]) > 0.05);
    // Ending the part at beat 4, 2 seconds, leaves room for the release.
    assert!(play(r#","to":4"#).trimmed.is_empty());
}

#[test]
fn energy_follows_each_part() {
    let muted = part("b", EVEN, RULES[0]).replace(r#""gain":1"#, r#""gain":0"#);
    let once = r#"{"rule":"steps","pattern":"x...","step":1,"gate":1,"chance":1}"#;
    let parts = format!("{},{muted}", part("a", once, RULES[0]));
    let audio = render(score(1, "minor", 1.99, &parts).as_bytes())
        .unwrap()
        .audio;
    let energy = audio.energy;
    assert_eq!((energy.rate, energy.mix.len()), (60, 120));
    let a = &energy.parts["a"];
    assert!(a.iter().all(|v| (0.0..=1.0).contains(v)) && a.contains(&1.0));
    assert!(
        a[1] > 0.5 && a[50] < 0.2 && a[100] == 0.0,
        "loud at the hit, then silent"
    );
    assert_eq!(&energy.mix, a);
    assert!(energy.parts["b"].iter().all(|v| *v == 0.0));
}

#[test]
fn whole_beats_are_listed() {
    let json = score(1, "minor", 2.0, &part("a", HELD, RULES[0]));
    assert_eq!(
        render(json.as_bytes()).unwrap().beat_times,
        [0.0, 0.5, 1.0, 1.5]
    );
}

#[test]
fn parts_played_alone_add_up_to_the_track() {
    let hiss = part("b", EVEN, RULES[1])
        .replace("wave", "hiss")
        .replace(r#""gain":1,"pan":0"#, r#""gain":0.5,"pan":-1"#);
    let json = score(
        7,
        "minor",
        3.0,
        &format!("{},{hiss}", part("a", EVEN, RULES[0])),
    );
    let track = render(json.as_bytes()).unwrap();
    let a = whole(json.as_bytes(), "a").unwrap();
    let b = whole(json.as_bytes(), "b").unwrap();
    assert_eq!(a.len(), track.audio.left.len());
    for i in 0..a.len() {
        let gain = track.audio.gain as f32;
        let left = (a[i] + b[i] * 0.5 * 2.0f32.sqrt()) * gain;
        assert!((left - track.audio.left[i]).abs() < 1e-6);
        assert!((a[i] * gain - track.audio.right[i]).abs() < 1e-6);
    }
    assert!(whole(json.as_bytes(), "c").is_err());
}

#[test]
fn a_plan_has_the_notes_of_the_track_and_finds_heavy_scores() {
    let json = score(7, "minor", 5.0, &part("a", EVEN, RULES[0]));
    let (plan, track) = (
        plan(json.as_bytes()).unwrap(),
        render(json.as_bytes()).unwrap(),
    );
    assert_eq!(plan.notes, track.notes);
    assert_eq!(plan.beat_times, track.beat_times);
    assert_eq!(plan.beats, track.beats);
}

#[test]
fn a_plan_refuses_a_score_that_is_too_heavy() {
    let fast = EVEN
        .replace(r#""pulses":5"#, r#""pulses":16"#)
        .replace("0.25", "0.0625");
    let json = score(7, "minor", 60.0, &part("a", &fast, RULES[0]))
        .replace(r#"[1,"1/2",0.3]"#, &format!("[1{}]", ",1".repeat(31)))
        .replace(
            r#""sustain":0,"release":0.03"#,
            r#""sustain":1,"release":5"#,
        );
    let error = plan(json.as_bytes()).err().unwrap();
    assert!(error.message.contains("too heavy"), "{}", error.message);
}

#[test]
fn one_note_lasts_until_its_release_ends() {
    let json = score(7, "minor", 1.0, &part("a", EVEN, RULES[0]));
    let play = |sound: &str, pitch, duration| {
        let trial = Trial {
            sound: sound.into(),
            pitch,
            velocity: 0.8,
            duration,
        };
        render_note(json.as_bytes(), &trial)
    };
    // Longer than the score itself: trying a sound does not depend on the song's length.
    let note = play("hiss", 60, 2.0).unwrap();
    assert_eq!(note.len(), (2.5 * SAMPLE_RATE as f64) as usize);
    assert!(note.iter().any(|v| v.abs() > 0.001));
    for refused in [
        play("none", 60, 1.0),
        play("wave", 128, 1.0),
        play("wave", 60, 11.0),
    ] {
        assert!(refused.is_err());
    }
}

const HISS: &str = r#"{"rule":"steps","pattern":"x.xX","step":0.5,"gate":0.5,"chance":0.8}"#;

/// A part of noise with random hits, and more fields.
fn hiss(id: &str, more: &str) -> String {
    part(id, HISS, RULES[0])
        .replace("wave", "hiss")
        .replace(r#""pan":0"#, &format!(r#""pan":0{more}"#))
}
/// Everything in a part's notes except its name.
fn music(json: &str) -> Vec<(f64, f64, i32, f64)> {
    let found = notes(json).into_iter();
    found
        .map(|n| (n.time, n.duration, n.pitch, n.velocity))
        .collect()
}

#[test]
fn a_part_seed_changes_only_its_part() {
    let make = |more: &str| {
        let parts = format!("{},{}", hiss("a", more), hiss("b", ""));
        score(1, "minor", 8.0, &parts)
    };
    let (plain, own) = (make(""), make(r#","seed":9"#));
    let play = |json: &str, id| whole(json.as_bytes(), id).unwrap();
    assert_eq!(play(&plain, "b"), play(&own, "b"));
    assert_ne!(play(&plain, "a"), play(&own, "a"));
    // It takes the place of the score's seed, so the same number changes nothing.
    assert_eq!(play(&plain, "a"), play(&make(r#","seed":1"#), "a"));
}

#[test]
fn a_renamed_part_and_a_copy_keep_their_notes_and_noise() {
    let one = |id, more| score(1, "minor", 8.0, &hiss(id, more));
    let (old, new) = (one("a", ""), one("b", r#","seedName":"a""#));
    assert_ne!(music(&old), music(&one("b", "")));
    assert_eq!(music(&old), music(&new));
    let a = whole(old.as_bytes(), "a").unwrap();
    assert_eq!(a, whole(new.as_bytes(), "b").unwrap());
}

#[test]
fn equal_blocks_play_the_same_phrase() {
    let blocks = r#","blocks":[{"from":0,"to":4},{"from":8,"to":12}]"#;
    let json = score(1, "minor", 8.0, &hiss("a", blocks));
    let found = music(&json);
    let (first, second) = found.split_at(found.len() / 2);
    assert!(first.len() > 3);
    for (a, b) in first.iter().zip(second) {
        assert_eq!((a.0 + 4.0, a.1, a.2, a.3), *b);
    }
    // The noise is the same too: 4 seconds later, after the first block has rung out.
    let sound = whole(json.as_bytes(), "a").unwrap();
    let length = 3 * SAMPLE_RATE;
    assert_eq!(sound[..length], sound[4 * SAMPLE_RATE..][..length]);
}

#[test]
fn one_block_sounds_like_from_and_to() {
    let block = hiss("a", r#","blocks":[{"from":2,"to":7}]"#);
    let section = hiss("a", "").replace(r#""from":0"#, r#""from":2,"to":7"#);
    let play = |part: &str| render(score(1, "minor", 4.0, part).as_bytes()).unwrap();
    let (a, b) = (play(&block), play(&section));
    assert_eq!((a.notes, a.midi), (b.notes, b.midi));
    assert_eq!(a.audio.left, b.audio.left);
}

#[test]
fn a_longer_block_keeps_its_notes_and_a_late_one_is_silent() {
    let make = |to: u32| {
        let blocks = format!(r#","blocks":[{{"from":4,"to":{to}}},{{"from":90,"to":99}}]"#);
        music(&score(1, "minor", 8.0, &hiss("a", &blocks)))
    };
    let (short, long) = (make(8), make(12));
    assert!(short.len() < long.len());
    let starts = |notes: &[(f64, f64, i32, f64)]| -> Vec<_> {
        notes.iter().map(|n| (n.0, n.2, n.3)).collect()
    };
    assert_eq!(starts(&short), starts(&long[..short.len()]));
}

#[test]
fn refuses_blocks_that_overlap_or_go_back() {
    for blocks in [
        r#"{"from":0,"to":4},{"from":3,"to":8}"#,
        r#"{"from":8,"to":9},{"from":0,"to":4}"#,
        r#"{"from":4,"to":4}"#,
        r#"{"from":-1,"to":4}"#,
        r#"{"from":0,"to":2000}"#,
    ] {
        let json = score(
            1,
            "minor",
            4.0,
            &hiss("a", &format!(r#","blocks":[{blocks}]"#)),
        );
        let error = compose(json.as_bytes()).expect_err(blocks);
        assert!(error.message.contains("blocks"), "{}", error.message);
    }
}

#[test]
fn a_muted_part_is_missing_from_the_track_but_can_be_planned() {
    let make = |more: &str| {
        let parts = format!("{},{}", part("a", EVEN, RULES[0]), hiss("b", more));
        score(1, "minor", 4.0, &parts)
    };
    let json = make(r#","mute":true"#);
    let track = render(json.as_bytes()).unwrap();
    let alone = render(score(1, "minor", 4.0, &part("a", EVEN, RULES[0])).as_bytes()).unwrap();
    assert_eq!(track.audio.left, alone.audio.left);
    assert_eq!(track.audio.energy.mix, alone.audio.energy.mix);
    assert!(track.audio.energy.parts["b"].iter().all(|v| *v == 0.0));
    assert!(track.audio.trimmed.is_empty());
    assert_eq!(track.notes, alone.notes);
    assert!(plan(json.as_bytes())
        .unwrap()
        .notes
        .iter()
        .any(|n| n.part == "b"));
    assert_eq!(
        whole(json.as_bytes(), "b").unwrap(),
        whole(make("").as_bytes(), "b").unwrap()
    );
}

/// Four kinds of sound, long releases and changing tempo, so that notes cross every edge.
fn every_kind(duration: f64) -> String {
    let envelope = r#""envelope":{"attack":0.01,"decay":0.4,"sustain":0.4,"release":1.3}"#;
    let kinds = [
        r#""kind":"additive","partials":[1,"0.5 * exp(-3 * t)",0.2]"#,
        r#""kind":"fm","ratio":2.01,"index":"4 * exp(-3 * t)""#,
        r#""kind":"resonator","modes":[1,2.7,5.4],"decay":1.5"#,
        r#""kind":"noise","filter":"band","cutoff":"freq * 4","q":2"#,
    ];
    let sounds: Vec<String> = (kinds.iter().enumerate())
        .map(|(i, kind)| format!(r#""s{i}":{{{kind},{envelope}}}"#))
        .collect();
    let parts: Vec<String> = (0..kinds.len())
        .map(|i| part(&format!("p{i}"), EVEN, RULES[i % 3]).replace("wave", &format!("s{i}")))
        .collect();
    score(3, "minor", duration, &parts.join(","))
        .replace(SOUNDS, &format!("{{{}}}", sounds.join(",")))
        .replace(STEADY, RISE)
}

#[test]
fn sections_join_into_the_whole_part() {
    // The track ends in the middle of an energy value and of several notes.
    let json = every_kind(9.31);
    let energy = render(json.as_bytes()).unwrap().audio.energy.parts;
    let step = SAMPLE_RATE / 60;
    for id in ["p0", "p1", "p2", "p3"] {
        let all = render_section(json.as_bytes(), id, 0..usize::MAX).unwrap();
        assert!(all.peak > 0.0);
        // Shorter and longer than the longest note.
        for length in [97 * step, 180 * step] {
            let mut joined = Section {
                samples: Vec::new(),
                peak: 0.0,
                power: Vec::new(),
            };
            while joined.samples.len() < all.samples.len() {
                let from = joined.samples.len();
                let next = render_section(json.as_bytes(), id, from..from + length).unwrap();
                joined.samples.extend(next.samples);
                joined.power.extend(next.power);
                joined.peak = joined.peak.max(next.peak);
            }
            assert!(joined == all, "{id}, {length}");
        }
        let most = all.power.iter().fold(0.0f64, |max, v| max.max(*v));
        let relative: Vec<f64> = (all.power.iter())
            .map(|v| (v / most * 1000.0).round() / 1000.0)
            .collect();
        assert_eq!(relative, energy[id]);
    }
}

#[test]
fn refuses_sections_outside_the_track_or_between_energy_values() {
    let json = every_kind(1.0);
    for range in [1..800, 48_000..49_000, 800..800] {
        let error = render_section(json.as_bytes(), "p0", range).unwrap_err();
        assert!(error.message.contains("section"), "{}", error.message);
    }
}
