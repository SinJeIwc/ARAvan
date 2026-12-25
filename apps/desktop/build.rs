fn main() {
    println!("cargo::rerun-if-changed=icon/aravan.rc");
    println!("cargo::rerun-if-changed=icon/aravan.ico");
    // Does nothing unless the program is built for Windows.
    embed_resource::compile("icon/aravan.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("the icon could not be put into the program");
}
