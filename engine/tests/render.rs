use flipbook_score_engine::{
    audio_range, compose, plan, play_effects, render, render_note, render_section,
    render_section_with, render_with, Note, ScoreError, Section, Trial, SAMPLE_RATE,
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

const FILTER: &str = r#"{"kind":"filter","type":"low","cutoff":1800,"q":0.7}"#;
const ECHO: &str = r#"{"kind":"echo","time":0.75,"feedback":0.6,"mix":0.4}"#;
const REVERB: &str = r#"{"kind":"reverb","size":0.4,"mix":0.4}"#;

/// Gives every part the same effects.
fn with_effects(json: &str, effects: &str) -> String {
    json.replace(r#""from":0"#, &format!(r#""from":0,"effects":[{effects}]"#))
}
fn loudest(sound: &[f32]) -> f64 {
    sound
        .iter()
        .fold(0.0f64, |max, v| max.max(f64::from(*v).abs()))
}
/// The largest difference, in decibels below the loudest moment.
fn difference(a: &[f32], b: &[f32]) -> f64 {
    assert_eq!(a.len(), b.len());
    let pairs = a.iter().zip(b);
    let most = pairs.fold(0.0f64, |max, (a, b)| {
        max.max((f64::from(*a) - f64::from(*b)).abs())
    });
    20.0 * (most.max(1e-12) / loudest(a)).log10()
}
/// A click at the start, and then silence.
fn click(effects: &str, tempo: &str) -> Vec<f32> {
    let json = with_effects(&score(1, "minor", 6.0, &part("a", EVEN, RULES[0])), effects);
    let mut samples = vec![0.0; 6 * SAMPLE_RATE];
    samples[0] = 1.0;
    let json = json.replace(STEADY, tempo);
    play_effects(json.as_bytes(), "a", 0, &samples, &[])
        .unwrap()
        .0
        .samples
}

#[test]
fn an_echo_repeats_on_the_beat_and_gets_quieter() {
    // Half a beat is 12,000 samples at 120 bpm.
    let heard = click(
        r#"{"kind":"echo","time":0.5,"feedback":0.5,"mix":0.4}"#,
        STEADY,
    );
    let found: Vec<(usize, f32)> = (heard.iter().copied().enumerate())
        .filter(|(_, v)| v.abs() > 0.04)
        .collect();
    assert_eq!(
        found,
        [
            (0, 0.6),
            (12_000, 0.4),
            (24_000, 0.2),
            (36_000, 0.1),
            (48_000, 0.05)
        ]
    );
}

#[test]
fn an_echo_lands_on_its_beat_when_the_tempo_changes() {
    // Beat 1 is at 0.5 seconds. Then the tempo halves, so beat 2 is at 1.5 seconds.
    let slower = STEADY.replace("}]", r#"},{"beat":1,"bpm":60,"curve":"step"}]"#);
    let heard = click(r#"{"kind":"echo","time":2,"feedback":0,"mix":1}"#, &slower);
    let (at, _) = (heard.iter().enumerate())
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .unwrap();
    assert!(at.abs_diff(SAMPLE_RATE * 3 / 2) < 4, "{at}");
}

#[test]
fn a_reverb_fades_by_60_db_in_its_time() {
    for (size, seconds) in [(0.0, 0.3), (0.5, 1.34)] {
        let heard = click(
            &format!(r#"{{"kind":"reverb","size":{size},"mix":1}}"#),
            STEADY,
        );
        let power = |from: f64| {
            let from = (from * SAMPLE_RATE as f64) as usize;
            let range = heard[from..from + 4_800].iter();
            range.map(|v| f64::from(*v).powi(2)).sum::<f64>()
        };
        let fall = 10.0 * (power(0.15) / power(0.15 + seconds)).log10();
        // High tones fall faster, so it is a little more than 60.
        assert!((57.0..80.0).contains(&fall), "{size}: {fall}");
    }
}

#[test]
fn a_filter_keeps_its_side() {
    let json = score(1, "minor", 2.0, &part("a", EVEN, RULES[0]));
    let play = |kind: &str, freq: f64| {
        let effect = format!(r#"{{"kind":"filter","type":"{kind}","cutoff":1000,"q":0.7}}"#);
        let tone: Vec<f32> = (0..SAMPLE_RATE)
            .map(|i| (std::f64::consts::TAU * freq * i as f64 / SAMPLE_RATE as f64).sin() as f32)
            .collect();
        let json = with_effects(&json, &effect);
        let (section, _) = play_effects(json.as_bytes(), "a", 0, &tone, &[]).unwrap();
        loudest(&section.samples[24_000..])
    };
    assert!(play("low", 100.0) > 0.95 && play("low", 10_000.0) < 0.02);
    assert!(play("high", 100.0) < 0.02 && play("high", 10_000.0) > 0.95);
    assert!(play("band", 1000.0) > 0.95 && play("band", 50.0) < 0.1);
}

#[test]
fn sections_with_effects_match_the_whole_part() {
    let step = SAMPLE_RATE / 60;
    let long = r#"{"kind":"echo","time":1.5,"feedback":0.9,"mix":0.5}"#;
    let ring = r#"{"kind":"filter","type":"band","cutoff":60,"q":20}"#;
    for tempo in [STEADY, RISE] {
        for effects in [
            [FILTER, ECHO, REVERB].join(","),
            [ECHO, ECHO, ECHO, ECHO].join(","),
            [REVERB, REVERB, REVERB].join(","),
            [ring, ring].join(","),
            long.to_string(),
        ] {
            let plain = every_kind(24.31).replace(RISE, tempo);
            let json = with_effects(&plain, &effects);
            for id in ["p0", "p3"] {
                let all = render_section(json.as_bytes(), id, 0..usize::MAX).unwrap();
                // Alone, as after a jump.
                for from in [240 * step, 1200 * step] {
                    let alone = render_section(json.as_bytes(), id, from..from + 48_000).unwrap();
                    let same = &all.samples[from..from + 48_000];
                    let found = difference(same, &alone.samples);
                    assert!(found < -90.0, "{effects} {id} {from}: {found}");
                }
                // One after the other, from the sound without effects.
                let own = whole(plain.as_bytes(), id).unwrap();
                let (mut joined, mut memory) = (Vec::new(), Vec::new());
                let mut once = Vec::new();
                for (length, out) in [(own.len(), &mut once), (97 * step, &mut joined)] {
                    memory.clear();
                    for piece in own.chunks(length) {
                        let first = out.len();
                        let (section, next) =
                            play_effects(json.as_bytes(), id, first, piece, &memory).unwrap();
                        out.extend(section.samples);
                        memory = next;
                    }
                }
                let other = joined.iter().zip(&once).position(|(a, b)| a != b);
                assert_eq!(other, None, "{effects} {id} {tempo}: another sample");
                // Not the same bits, because the part's own sound was rounded to 32 bits.
                let found = difference(&all.samples, &joined);
                assert!(found < -110.0, "{effects} {id}: {found}");
            }
        }
    }
}

#[test]
fn effects_that_are_bypassed_or_missing_change_nothing() {
    let plain = every_kind(3.0);
    let off = |effect: &str| effect.replace('}', r#","bypass":true}"#);
    let same = render(plain.as_bytes()).unwrap().audio;
    for effects in [
        String::new(),
        [off(FILTER), off(ECHO), off(REVERB)].join(","),
    ] {
        let audio = render(with_effects(&plain, &effects).as_bytes())
            .unwrap()
            .audio;
        assert!(audio.left == same.left && audio.right == same.right);
        assert!(audio.ringing.is_empty());
    }
}

#[test]
fn order_and_bypass_can_be_heard() {
    let off = FILTER.replace('}', r#","bypass":true}"#);
    let play = |effects: &[&str]| {
        let json = with_effects(&every_kind(3.0), &effects.join(","));
        whole(json.as_bytes(), "p0").unwrap()
    };
    // The order of two linear effects matters only with a mix of the sound itself, or a tempo
    // change that bends the echo.
    let late = r#"{"kind":"echo","time":1,"feedback":0.6,"mix":0.4}"#;
    assert!(difference(&play(&[FILTER, late]), &play(&[late, FILTER])) > -60.0);
    assert!(difference(&play(&[FILTER, ECHO]), &play(&[&off, ECHO])) > -40.0);
}

#[test]
fn a_track_with_effects_repeats_and_fades_out_at_its_end() {
    let effects = [FILTER, ECHO, REVERB].join(",");
    let json = with_effects(&every_kind(4.0), &effects);
    let [a, b] = [0, 1].map(|_| render(json.as_bytes()).unwrap());
    assert!(a.audio.left == b.audio.left && a.audio.right == b.audio.right);
    assert_eq!(a.audio.ringing, ["p0", "p1", "p2", "p3"]);
    assert!(a.audio.left[a.audio.left.len() - 1].abs() < 1e-9);
    assert!(loudest(&a.audio.left[a.audio.left.len() - 480..]) < 0.01);
    // Stopping early enough leaves room for the echo, and a muted part is not heard anyway.
    let early = every_kind(12.0).replace(r#""from":0"#, r#""from":0,"to":2"#);
    let short = r#"{"kind":"echo","time":0.5,"feedback":0.2,"mix":0.4}"#;
    let ringing = |json: &str, effects: &str| {
        let track = render(with_effects(json, effects).as_bytes()).unwrap();
        track.audio.ringing.len()
    };
    assert_eq!(ringing(&early, short), 0);
    let muted = every_kind(4.0).replace(r#""from":0"#, r#""from":0,"mute":true"#);
    assert_eq!(ringing(&muted, &effects), 0);
}

#[test]
fn refuses_effects_outside_their_limits() {
    let json = score(1, "minor", 2.0, &part("a", EVEN, RULES[0]));
    for (effect, field) in [
        (ECHO.replace("0.6", "0.91"), "feedback"),
        (ECHO.replace("0.75", "5"), "time"),
        (FILTER.replace("1800", "1"), "cutoff"),
        (REVERB.replace(r#""size":0.4"#, r#""size":2"#), "size"),
        ([ECHO; 5].join(","), "effects"),
    ] {
        let error = render(with_effects(&json, &effect).as_bytes())
            .err()
            .unwrap();
        assert!(error.message.contains(field), "{}", error.message);
    }
    // Memory of another chain, or a damaged one.
    let samples = vec![0.0; 4_800];
    let echo = with_effects(&json, ECHO);
    let reverb = with_effects(&json, REVERB);
    let (_, memory) = play_effects(echo.as_bytes(), "a", 0, &samples, &[]).unwrap();
    for (json, memory) in [
        (&reverb, &memory[..]),
        (&echo, &memory[..9]),
        (&echo, &[255; 8]),
    ] {
        let error = play_effects(json.as_bytes(), "a", 4_800, &samples, memory).unwrap_err();
        assert!(error.message.contains("memory"), "{}", error.message);
    }
    assert!(play_effects(echo.as_bytes(), "a", 95_000, &samples, &[]).is_err());
}

/// A part with written notes: beat, pitch, length and strength.
fn written(id: &str, sound: &str, notes: &[(f64, i32, f64, f64)]) -> String {
    let notes: Vec<String> = notes
        .iter()
        .map(|(beat, pitch, length, strength)| {
            format!(r#"{{"beat":{beat},"pitch":{pitch},"length":{length},"strength":{strength}}}"#)
        })
        .collect();
    part(id, EVEN, RULES[0]).replace("wave", sound).replace(
        "\"gain\"",
        &format!("\"notes\":[{}],\"gain\"", notes.join(",")),
    )
}

#[test]
fn written_notes_replace_the_rules_and_blocks() {
    let own = [(3.0, 61, 1.0, 0.5), (0.5, 60, 0.25, 0.8)];
    let json = score(1, "minor", 4.0, &written("a", "wave", &own));
    let with_blocks = json.replace("\"gain\"", "\"blocks\":[{\"from\":0,\"to\":1}],\"gain\"");
    assert_eq!(notes(&json), notes(&with_blocks));
    let found: Vec<(f64, f64, i32, f64)> = notes(&json)
        .iter()
        .map(|n| (n.time, n.duration, n.pitch, n.velocity))
        .collect();
    // In the order of their time, also outside the scale.
    assert_eq!(found, [(0.25, 0.125, 60, 0.8), (1.5, 0.5, 61, 0.5)]);
    assert!(notes(&score(1, "minor", 4.0, &written("a", "wave", &[]))).is_empty());
}

#[test]
fn a_rule_written_down_sounds_the_same() {
    for sound in ["wave", "hiss"] {
        let tempo =
            r#"[{"beat":0,"bpm":90,"curve":"step"},{"beat":16,"bpm":150,"curve":"linear"}]"#;
        let with_tempo =
            |json: String| json.replace(r#"[{"beat":0,"bpm":120,"curve":"step"}]"#, tempo);
        let rule = part("a", EVEN, RULES[0]).replace("wave", sound);
        let rule = with_tempo(score(3, "minor", 9.0, &rule));
        let plan = plan(rule.as_bytes()).unwrap();
        let own: Vec<(f64, i32, f64, f64)> = (plan.notes.iter())
            .map(|n| (n.beat, n.pitch, n.length, n.velocity))
            .collect();
        let hand = with_tempo(score(3, "minor", 9.0, &written("a", sound, &own)));
        assert_eq!(whole(rule.as_bytes(), "a"), whole(hand.as_bytes(), "a"));
        assert_eq!(
            render(rule.as_bytes()).unwrap().midi,
            render(hand.as_bytes()).unwrap().midi
        );
    }
}

#[test]
fn written_notes_stop_at_the_end_of_the_track() {
    // Two seconds are four beats.
    let own = [
        (3.0, 60, 100.0, 0.8),
        (4.0, 61, 1.0, 0.8),
        (90.0, 62, 1.0, 0.8),
    ];
    let json = score(1, "minor", 2.0, &written("a", "wave", &own));
    let found = notes(&json);
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].time, found[0].duration), (1.5, 0.5));
}

#[test]
fn plays_four_thousand_written_notes_and_no_more() {
    let own = |count: usize| -> Vec<(f64, i32, f64, f64)> {
        (0..count)
            .map(|i| (i as f64 * 0.1, 40 + (i % 50) as i32, 0.1, 0.8))
            .collect()
    };
    let json = |count| score(1, "minor", 300.0, &written("a", "wave", &own(count)));
    assert_eq!(notes(&json(4000)).len(), 4000);
    // A section is the same as in the whole part.
    let all = whole(json(4000).as_bytes(), "a").unwrap();
    let part = render_section(json(4000).as_bytes(), "a", 800_000..848_000).unwrap();
    assert_eq!(part.samples, all[800_000..848_000]);
    let error = compose(json(4001).as_bytes()).unwrap_err();
    assert!(error.message.contains("notes"), "{error:?}");
}

#[test]
fn refuses_written_notes_that_cannot_be_played() {
    for wrong in [
        (-1.0, 60, 1.0, 0.8),
        (0.0, 128, 1.0, 0.8),
        (0.0, 60, 0.0, 0.8),
        (0.0, 60, 1.0, 1.1),
    ] {
        let json = score(1, "minor", 2.0, &written("a", "wave", &[wrong]));
        assert!(compose(json.as_bytes()).is_err(), "{wrong:?}");
    }
}

/// The notes of the last MIDI track: tick, whether it starts, and pitch.
fn midi_notes(midi: &[u8]) -> Vec<(u32, bool, u8)> {
    let start = midi.windows(4).rposition(|w| w == b"MTrk").unwrap() + 8;
    let (mut at, mut tick, mut found) = (start, 0u32, Vec::new());
    while at < midi.len() {
        let mut delta = 0u32;
        loop {
            let byte = midi[at];
            at += 1;
            delta = delta << 7 | u32::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                break;
            }
        }
        tick += delta;
        if midi[at] == 0xff {
            at += 3 + usize::from(midi[at + 2]);
        } else {
            found.push((tick, midi[at] & 0xf0 == 0x90, midi[at + 1]));
            at += 3;
        }
    }
    found
}

#[test]
fn overlapping_written_notes_stay_apart_in_midi() {
    // A chord, and the same pitch again before it ended.
    let own = [
        (0.0, 60, 3.0, 0.8),
        (0.0, 64, 1.0, 0.8),
        (1.0, 60, 1.0, 0.8),
        (2.0, 67, 1.0, 0.8),
    ];
    let json = score(1, "minor", 4.0, &written("a", "wave", &own));
    let found = midi_notes(&render(json.as_bytes()).unwrap().midi);
    assert_eq!(
        found,
        [
            (0, true, 60),
            (0, true, 64),
            (960, false, 60),
            (960, false, 64),
            (960, true, 60),
            (1920, false, 60),
            (1920, true, 67),
            (2880, false, 67),
        ]
    );
}

/// A recording of 1.5 seconds.
fn recorded() -> Vec<f32> {
    (0..72_000)
        .map(|i| (f64::from(i) / 30.0).sin() as f32 * 0.6)
        .collect()
}
fn recording(id: &str, audio: &str, more: &str) -> String {
    part(id, EVEN, RULES[0]).replace("\"gain\"", &format!("\"audio\":{audio},{more}\"gain\""))
}
fn needed(json: &str, id: &str, range: std::ops::Range<usize>) -> Vec<f32> {
    let all = recorded();
    let range = audio_range(json.as_bytes(), id, range).unwrap();
    all[range.from.min(all.len())..range.to.min(all.len())].to_vec()
}

#[test]
fn a_recording_is_the_same_in_sections_and_in_the_track() {
    let tempo = r#"[{"beat":0,"bpm":90,"curve":"step"},{"beat":8,"bpm":150,"curve":"linear"}]"#;
    for audio in [
        r#"{"src":"a.wav","at":1.3,"from":0}"#,
        r#"{"src":"a.wav","at":0,"from":0.2,"to":0.9}"#,
        r#"{"src":"a.wav","at":3.1,"from":0,"to":300}"#,
    ] {
        let json = score(1, "minor", 3.0, &recording("a", audio, ""));
        let json = json.replace(r#"[{"beat":0,"bpm":120,"curve":"step"}]"#, tempo);
        // The reader of a file knows `src`; the engine gets samples.
        let json = json.replace(r#""src":"a.wav","#, "");
        assert!(notes(&json).is_empty());
        let track = render_with(json.as_bytes(), |id| needed(&json, id, 0..144_000)).unwrap();
        assert!(track.audio.left.iter().any(|v| v.abs() > 0.4));
        assert!(track.audio.left.last().unwrap().abs() < 1e-6);
        for from in (0..144_000).step_by(8000) {
            let range = from..from + 8000;
            let own = needed(&json, "a", range.clone());
            let section = render_section_with(json.as_bytes(), "a", range.clone(), &own).unwrap();
            for (value, wanted) in section.samples.iter().zip(&track.audio.left[range]) {
                assert!((value - wanted).abs() < 1e-7);
            }
        }
    }
}

#[test]
fn refuses_recordings_that_cannot_be_played() {
    for audio in [
        r#"{"at":-1,"from":0}"#,
        r#"{"at":0,"from":301}"#,
        r#"{"at":0,"from":2,"to":1}"#,
    ] {
        let json = score(1, "minor", 3.0, &recording("a", audio, ""));
        assert!(compose(json.as_bytes()).is_err(), "{audio}");
    }
}
