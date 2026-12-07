#![no_main]

use libfuzzer_sys::fuzz_target;
use raptr_core::Recipe;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(recipe) = Recipe::parse(text) {
        raptr_fuzz::exercise_recipe(&recipe);
    }
});
