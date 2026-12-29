//! With threads, the page makes the memory, and has to know its limits.
//! They are also in `app/src/web/crew.ts`.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-check-cfg=cfg(threads)");
    if std::env::var("TARGET").is_ok_and(|t| t == "wasm32-wasip1-threads") {
        println!("cargo:rustc-cfg=threads");
        println!("cargo:rustc-link-arg=--initial-memory={}", 64 << 20);
        println!("cargo:rustc-link-arg=--max-memory={}", 4u64 << 30);
    }
}
