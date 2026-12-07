#![no_main]

use libfuzzer_sys::fuzz_target;
use raptr_core::catalog::configfile;

fuzz_target!(|data: &[u8]| {
    raptr_fuzz::check_idempotent(data, |text, pairs| Ok(configfile::edit_ini(text, pairs)));
});
