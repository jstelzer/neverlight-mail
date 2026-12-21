use std::path::PathBuf;

fn main() {
    let out_dir = PathBuf::from("./generated");

    let bridges = vec![
        // mod.rs first: it declares FfiError, which the others reuse.
        "src/bridge/declarations/mod.rs",
        "src/bridge/declarations/contacts.rs",
        "src/bridge/declarations/folders.rs",
        "src/bridge/declarations/mailto.rs",
        "src/bridge/declarations/masked_email.rs",
        "src/bridge/declarations/original.rs",
        "src/bridge/declarations/outbox.rs",
        "src/bridge/declarations/policy.rs",
        "src/bridge/declarations/push.rs",
        "src/bridge/declarations/push_subscription.rs",
        "src/bridge/declarations/rules.rs",
        "src/bridge/declarations/search.rs",
        "src/bridge/declarations/setup.rs",
        "src/bridge/declarations/trust.rs",
        "src/bridge/declarations/vacation.rs",
    ];
    for path in &bridges {
        println!("cargo:rerun-if-changed={}", path);
    }
    println!("cargo:rerun-if-changed=src/bridge/mod.rs");
    println!("cargo:rerun-if-changed=src/bridge/types.rs");
    println!("cargo:rerun-if-changed=src/bridge/connect.rs");
    println!("cargo:rerun-if-changed=src/bridge/session.rs");

    swift_bridge_build::parse_bridges(bridges)
        .write_all_concatenated(out_dir, env!("CARGO_PKG_NAME"));
}
