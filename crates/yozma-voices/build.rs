//! With `YOZMA_VOICES_DIR` set at build time (a folder holding `segmentation.onnx` and `voice.onnx`)
//! the models go into the binary and need nothing at run time. Without it they are read from a
//! folder when a meeting begins (see `Source`).

fn main() {
    println!("cargo::rustc-check-cfg=cfg(embedded_voices)");
    println!("cargo::rerun-if-env-changed=YOZMA_VOICES_DIR");
    if let Ok(dir) = std::env::var("YOZMA_VOICES_DIR") {
        for file in ["segmentation.onnx", "voice.onnx"] {
            let path = std::path::Path::new(&dir).join(file);
            assert!(path.is_file(), "YOZMA_VOICES_DIR has no {file}: {}", path.display());
            println!("cargo::rerun-if-changed={}", path.display());
        }
        println!("cargo::rustc-cfg=embedded_voices");
    }
}
