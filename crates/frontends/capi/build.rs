use std::error::Error;
use std::path::Path;

const HEADER_OUTPUT: &str = "libdengjen.h";

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=cbindgen.toml");

    let crate_root = std::env::var("CARGO_MANIFEST_DIR")?;
    let crate_root = Path::new(&crate_root);
    // A packaged archive cannot resolve its path dependencies through `cargo metadata`, so it
    // ships the committed header instead of generating one.
    if crate_root.join("Cargo.toml.orig").exists() {
        return Ok(());
    }

    let config = cbindgen::Config::from_file(crate_root.join("cbindgen.toml"))?;
    cbindgen::Builder::new()
        .with_crate(crate_root)
        .with_config(config)
        .generate()?
        .write_to_file(crate_root.join(HEADER_OUTPUT));
    Ok(())
}
