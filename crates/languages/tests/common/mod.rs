use subline_languages::{Key, Method, MethodId};

pub fn method(id: MethodId) -> Box<dyn Method> {
    id.start()
        .unwrap_or_else(|| panic!("{id:?} runs elsewhere"))
}

/// What the field holds after `keys`, a US layout's, and what is still composed.
pub fn typed(method: &mut dyn Method, keys: &str) -> String {
    let mut field = String::new();
    for c in keys.chars() {
        let step = method.key(Key {
            us: Some(c),
            text: Some(c),
        });
        assert_eq!(step.preedit, method.preedit());
        field += &step.commit;
        if !step.taken {
            field.push(c);
        }
    }
    field
}

/// The words of `tests/words/<name>.tsv`: keys and text.
pub fn words(name: &str) -> Vec<(String, String)> {
    let path = format!("{}/tests/words/{name}.tsv", env!("CARGO_MANIFEST_DIR"));
    let file = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    file.lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let (keys, text) = l.split_once('\t').unwrap();
            (keys.to_owned(), text.to_owned())
        })
        .collect()
}
