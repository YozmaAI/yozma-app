//! With `YOZMA_TINYASR_DIR` set at build time (a folder holding `uz.tzf` and `silero_vad.onnx`,
//! and for Russian `en-ru-uk.tzf`, all ungzipped), the models go into the binary and need nothing
//! at run time. Without it they are read from a folder when first needed (see `ModelSource`).

fn main() {
    println!("cargo::rustc-check-cfg=cfg(embedded_model)");
    println!("cargo::rustc-check-cfg=cfg(embedded_russian)");
    println!("cargo::rerun-if-env-changed=YOZMA_TINYASR_DIR");
    if let Ok(dir) = std::env::var("YOZMA_TINYASR_DIR") {
        let dir = std::path::Path::new(&dir);
        for file in ["uz.tzf", "silero_vad.onnx"] {
            let path = dir.join(file);
            assert!(path.is_file(), "YOZMA_TINYASR_DIR has no {file}: {}", path.display());
            println!("cargo::rerun-if-changed={}", path.display());
        }
        println!("cargo::rustc-cfg=embedded_model");
        let russian = dir.join("en-ru-uk.tzf");
        println!("cargo::rerun-if-changed={}", russian.display());
        if russian.is_file() {
            println!("cargo::rustc-cfg=embedded_russian");
        }
    }
}
