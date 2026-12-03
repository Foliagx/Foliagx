fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        match embed_resource::compile("resources/windows/swiftleaf.rc", embed_resource::NONE) {
            embed_resource::CompilationResult::Ok => {}
            result => panic!("could not embed window icon: {result:?}"),
        }
        println!("cargo:rerun-if-changed=resources/windows/swiftleaf.rc");
        println!("cargo:rerun-if-changed=assets/icon.ico");
    }
}
