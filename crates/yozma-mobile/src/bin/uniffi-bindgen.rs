//! Writes the Kotlin side of the bridge from a built library:
//! `cargo run -p yozma-mobile --features bindgen --bin uniffi-bindgen -- generate --library <lib> --language kotlin --out-dir <dir>`
//! `apps/android/rust.ps1` runs it.

fn main() {
    uniffi::uniffi_bindgen_main()
}
