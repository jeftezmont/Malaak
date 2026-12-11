use std::path::PathBuf;

#[path = "src/credentials/pair.rs"]
mod pair;

fn main() {
    // Only a file explicitly selected by the builder can enter the binary.
    // Never capture a developer's TELEGRAM_API_* variables or emit keys in Cargo output.
    println!("cargo:rerun-if-env-changed=MALAAK_APP_FILE");
    println!("cargo:rustc-check-cfg=cfg(malaak_app)");
    if let Some(file) = std::env::var_os("MALAAK_APP_FILE") {
        let path = PathBuf::from(file)
            .canonicalize()
            .expect("No se encontró MALAAK_APP_FILE");
        let app = std::fs::read_to_string(&path).expect("No se pudo leer MALAAK_APP_FILE");
        pair::parse(&app).expect("MALAAK_APP_FILE no contiene un par de aplicación válido");
        println!("cargo:rerun-if-changed={}", path.display());
        println!("cargo:rustc-env=MALAAK_APP_FILE={}", path.display());
        println!("cargo:rustc-cfg=malaak_app");
    }

    println!("cargo:rerun-if-env-changed=TDLIB_LIB_DIR");
    let lib = std::env::var_os("TDLIB_LIB_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("vendor/tdlib-1.8.61/lib")
        });
    let path = lib
        .canonicalize()
        .expect("TDLib: ejecuta sh scripts/setup-native.sh");
    println!("cargo:rustc-link-search=native={}", path.display());
    println!("cargo:rustc-link-lib=dylib=tdjson");
    println!("cargo:rustc-link-arg=-Wl,-rpath,{}", path.display());
}
