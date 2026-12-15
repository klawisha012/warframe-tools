use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let vendor_dir = manifest_dir.join("vendor").join("abcurves");
    let inc_dir = vendor_dir.join("include");
    let src_dir = vendor_dir.join("src");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=vendor/abcurves/include");
    println!("cargo:rerun-if-changed=vendor/abcurves/src");

    let mut build = cc::Build::new();
    build
        .opt_level(2)
        .warnings(false)
        .include(&inc_dir)
        .include(&src_dir)
        .file(src_dir.join("abc_online.c"))
        .file(src_dir.join("abc_fixed.c"))
        .file(src_dir.join("abc_w5_stream.c"));

    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        build.flag("/fp:strict");
    } else {
        build.std("c99");
    }

    build.compile("abcurves_renderer");
}
