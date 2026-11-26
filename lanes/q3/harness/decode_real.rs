//! Lane q3 harness: decodes the user's real personal provider configuration and Built-in cache
//! with the ported codecs and prints only a structural summary (no keys, URLs or names), plus
//! whether re-encoding reproduces the file byte for byte (`JSON.stringify` form).
//! Usage: decode_real <provider_config.json> <zcode-builtin.json>

use serde_json::Value;
use zc_provider_node::provider_config_file_codec::{decode_provider_config_file, encode_provider_config_file};
use zc_provider_node::zcode_builtin_release::{decode_zcode_builtin_release, serialize_zcode_builtin_release};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let personal: Value = serde_json::from_str(&std::fs::read_to_string(&args[1]).expect("readable"))
        .expect("personal file is JSON");
    match decode_provider_config_file(&personal) {
        Ok(update) => {
            let encoded = encode_provider_config_file(&update).expect("encodes");
            println!(
                "personal: providers={} model_rules={} order={:?} default={} canonical_round_trip={}",
                update.providers.len(),
                update.models.rules().len(),
                update.provider_order.as_ref().map(Vec::len),
                update.default_model_selection.is_some(),
                zc_json::stringify::to_string(&encoded) == zc_json::stringify::to_string(&personal)
            );
        }
        Err(error) => println!("personal: DECODE FAILED: {error}"),
    }
    let builtin: Value = serde_json::from_str(&std::fs::read_to_string(&args[2]).expect("readable"))
        .expect("builtin file is JSON");
    if args.get(3).map(String::as_str) == Some("dump") {
        let release = decode_zcode_builtin_release(&builtin).expect("decodes");
        println!("{}", serialize_zcode_builtin_release(&release).expect("encodes"));
        return;
    }
    match decode_zcode_builtin_release(&builtin) {
        Ok(release) => println!(
            "builtin: revision={} providers={} templates={} model_rules={} canonical_round_trip={}",
            release.revision,
            release.config.providers.len(),
            release.config.provider_templates.keys().len(),
            release.config.model_config_rules.rules().len(),
            serialize_zcode_builtin_release(&release).expect("encodes") == zc_json::stringify::to_string(&builtin)
        ),
        Err(error) => println!("builtin: DECODE FAILED: {error}"),
    }
}
