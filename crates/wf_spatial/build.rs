use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let vendor_dir = manifest_dir.join("vendor").join("recastnavigation");
    let cpp_dir = manifest_dir.join("cpp");

    let recast_inc = vendor_dir.join("Recast").join("Include");
    let recast_src = vendor_dir.join("Recast").join("Source");
    let detour_inc = vendor_dir.join("Detour").join("Include");
    let detour_src = vendor_dir.join("Detour").join("Source");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=cpp/wf_recast_shim.h");
    println!("cargo:rerun-if-changed=cpp/wf_recast_shim.cpp");
    println!("cargo:rerun-if-changed=vendor/recastnavigation");

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .opt_level(2)
        .warnings(false)
        .define("DT_VIRTUAL_QUERYFILTER", Some("1"))
        .define("DT_POLYREF64", Some("1"))
        .include(&recast_inc)
        .include(&detour_inc)
        .include(&cpp_dir);

    for src_dir in [&recast_src, &detour_src] {
        let mut files: Vec<PathBuf> = std::fs::read_dir(src_dir)
            .expect("failed to read vendored recastnavigation source dir")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("cpp"))
            .collect();
        files.sort();
        for f in files {
            build.file(f);
        }
    }

    build.file(cpp_dir.join("wf_recast_shim.cpp"));
    build.compile("wf_recast_shim");
}
