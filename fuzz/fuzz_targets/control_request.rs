#![no_main]

//! One line of the control API (JSON-RPC 2.0).

use libfuzzer_sys::fuzz_target;
use raptr_core::fuzzing;
use serde_json::Value;

fuzz_target!(|data: &[u8]| {
    match fuzzing::parse_request(data) {
        Ok((_id, _method, params)) => assert!(params.is_object(), "params is always an object"),
        Err(reply) => {
            assert_eq!(reply["jsonrpc"], "2.0");
            assert!(reply["error"]["code"].is_i64());
            // The reply goes back as one line.
            let line = reply.to_string();
            assert!(!line.contains('\n'));
            let _: Value = serde_json::from_str(&line).expect("the reply is JSON");
        }
    }
});
