fn main() {
    println!("cargo:rerun-if-changed=vendor/pl_mpeg.h");
    println!("cargo:rerun-if-changed=vendor/shim.c");
    cc::Build::new()
        .file("vendor/shim.c")
        .include("vendor")
        .opt_level(2)
        .warnings(false)
        .compile("bsxx_pl_mpeg");
}
