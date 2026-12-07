#![no_main]

//! An egg (PTDL_v1/v2, RPTR_v1 JSON), optionally followed by a NUL byte and the
//! library's `raptr.yaml` for it.

use libfuzzer_sys::fuzz_target;
use raptr_core::catalog::eggs::{self, LibraryHints, RaptrSettings};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let (json, yaml) = match text.split_once('\0') {
        Some((json, yaml)) => (json, Some(yaml)),
        None => (text, None),
    };
    let settings = yaml.and_then(|y| RaptrSettings::from_yaml(y).ok());
    let hints = yaml.map(|_| LibraryHints {
        id: "fuzz/egg",
        settings,
        default_port: 25565,
    });
    if let Ok(recipe) = eggs::convert_with(json, hints) {
        raptr_fuzz::exercise_recipe(&recipe);
    }
    if yaml.is_none()
        && let Ok(recipe) = eggs::convert(json)
    {
        raptr_fuzz::exercise_recipe(&recipe);
    }
});
