#![no_main]

//! An egg: Pterodactyl or Pelican JSON (PTDL_v1/v2) or YAML, or a Raptr `egg.yaml`,
//! optionally followed by a NUL byte and its install script. Whatever imports must
//! compile (in a container and, with `native:`, on this computer) without panicking,
//! and survive export to Pterodactyl JSON and back.

use libfuzzer_sys::fuzz_target;
use raptr_core::catalog::egg::{self, Egg, ptdl};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let (text, script) = match text.split_once('\0') {
        Some((egg, script)) => (egg, Some(script)),
        None => (text, None),
    };
    if let Ok(found) = Egg::from_yaml(text) {
        let again = Egg::from_yaml(&found.to_yaml("s")).expect("a written egg reads back");
        assert_eq!(again, found);
        if let Ok(recipe) = egg::compile(&found, script, None) {
            raptr_fuzz::exercise_recipe(&recipe);
        }
        if let Some(Ok(recipe)) = egg::native::compile(&found, "fuzz") {
            raptr_fuzz::exercise_recipe(&recipe);
        }
    }
    let Ok(imported) = ptdl::import(text) else {
        return;
    };
    // A script only belongs with an egg that has an install step.
    let install = imported
        .egg
        .install_file()
        .and(imported.install.as_deref().or(script));
    if let Ok(recipe) = egg::compile(&imported.egg, install, None) {
        raptr_fuzz::exercise_recipe(&recipe);
    }
    // An egg.yaml read on its own has no install script; Raptr always reads eggs with
    // their folder, so only check the round trip when the script is there.
    if imported.egg.install_file().is_some() && install.is_none() {
        return;
    }
    let json = ptdl::export(&imported.egg, install, false);
    let back = ptdl::import(&json).expect("an exported egg imports");
    assert_eq!(back.egg, imported.egg);
});
