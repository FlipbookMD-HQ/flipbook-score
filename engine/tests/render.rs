use flipbook_score_engine::{render, SAMPLE_RATE};

fn one(note: &str, duration: f64) -> String {
    format!(r#"{{"duration":{duration},"notes":[{note}]}}"#)
}
const A4: &str = r#"{"time":0,"duration":1,"pitch":69,"velocity":0.8}"#;

#[test]
fn renders_the_requested_length() {
    let audio = render(one(A4, 1.5).as_bytes()).unwrap();
    assert_eq!(audio.left.len(), SAMPLE_RATE * 3 / 2);
    assert_eq!(audio.right.len(), audio.left.len());
    assert!(audio.left.iter().any(|v| v.abs() > 0.05));
    assert!(audio.left[SAMPLE_RATE..].iter().all(|v| *v == 0.0));
}

#[test]
fn plays_the_right_pitch() {
    let audio = render(one(A4, 1.0).as_bytes()).unwrap();
    // The strength of one frequency in the sound.
    let strength = |freq: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in audio.left.iter().enumerate() {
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
fn pans_and_stays_below_full_level() {
    let left = render(one(&A4.replace('}', r#","pan":-1}"#), 1.0).as_bytes()).unwrap();
    assert!(left.right.iter().all(|v| v.abs() < 1e-6));
    let loud = vec![A4; 40].join(",");
    let audio = render(one(&loud, 1.0).as_bytes()).unwrap();
    let peak = audio.left.iter().fold(0.0f32, |max, v| max.max(v.abs()));
    assert!((0.97..=0.981).contains(&peak), "peak {peak}");
}

#[test]
fn gives_the_same_samples_every_time() {
    let run = || render(one(A4, 1.0).as_bytes()).unwrap().left;
    assert_eq!(run(), run());
}

#[test]
fn explains_invalid_input() {
    let message = |json: &str| render(json.as_bytes()).unwrap_err().0;
    assert!(message("{").contains("EOF"));
    assert!(message(&one("", 61.0)).starts_with("duration"));
    assert!(message(&one("", 0.0)).starts_with("duration"));
    let high = A4.replace("69", "200");
    assert_eq!(
        message(&one(&high, 1.0)),
        "notes[0].pitch must be from 0 to 127"
    );
    assert!(message(&one(&A4.replace("time", "tme"), 1.0)).contains("tme"));
}

#[test]
fn ignores_notes_after_the_end_and_accepts_silence() {
    let late = A4.replace(r#""time":0"#, r#""time":5"#);
    for json in [one(&late, 1.0), one("", 1.0)] {
        assert!(render(json.as_bytes())
            .unwrap()
            .left
            .iter()
            .all(|v| *v == 0.0));
    }
}
