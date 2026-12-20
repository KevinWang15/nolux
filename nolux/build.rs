fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/nolux.rc");
        println!("cargo:rerun-if-changed=assets/nolux.ico");
        embed_resource::compile("assets/nolux.rc", embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}
