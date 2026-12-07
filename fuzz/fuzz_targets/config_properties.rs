#![no_main]

use libfuzzer_sys::fuzz_target;
use raptr_core::fuzzing;

fuzz_target!(|data: &[u8]| {
    raptr_fuzz::check_idempotent(data, |text, pairs| {
        Ok(fuzzing::edit_properties(text, pairs))
    });
});
