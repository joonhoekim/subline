use subline_hangul::Automaton;

/// Vectors from libhangul's own "2" keyboard (tools/hangul-vectors): after every key, whether it
/// was consumed, what was committed and what is composing; then what a flush returns.
#[test]
fn matches_libhangul() {
    let vectors = include_str!("libhangul-vectors.jsonl");
    let mut checked = 0;
    for line in vectors.lines() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        let keys = v["keys"].as_str().unwrap();
        let mut a = Automaton::new();
        for (i, (k, want)) in keys.chars().zip(v["steps"].as_array().unwrap()).enumerate() {
            let step = if k == '~' { a.backspace() } else { a.key(k) };
            let got = (step.consumed, step.commit.as_str(), step.preedit.as_str());
            let want = (
                want[0].as_bool().unwrap(),
                want[1].as_str().unwrap(),
                want[2].as_str().unwrap(),
            );
            assert_eq!(got, want, "keys {keys:?}, key {i} {k:?}");
        }
        assert_eq!(
            a.flush(),
            v["flush"].as_str().unwrap(),
            "flush after {keys:?}"
        );
        checked += 1;
    }
    assert_eq!(checked, 3000);
}
