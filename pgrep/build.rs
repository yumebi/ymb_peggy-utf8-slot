// The fuzzy-search character table is data of the original pgrep.exe and is not part of the repository:
// `python tools/extract_fuzzy.py <your pgrep.exe>` creates fuzzy_table.bin; without it the fuzzy flags are ignored.
fn main() {
    println!("cargo:rustc-check-cfg=cfg(has_fuzzy)");
    println!("cargo:rerun-if-changed=fuzzy_table.bin");
    if std::path::Path::new("fuzzy_table.bin").exists() {
        println!("cargo:rustc-cfg=has_fuzzy");
    }
}
