# Builds crates/yozma-mobile for the phone and writes its Kotlin bindings. Both land under
# app/build/generated/uniffi, which Gradle reads and git ignores.
#   powershell -File apps\android\rust.ps1            # arm64 only: every phone made since ~2017
#   powershell -File apps\android\rust.ps1 -AllAbis   # also 32-bit ARM, for older and cheaper phones
#   powershell -File apps\android\rust.ps1 -AllAbis -Emulator   # and x86_64, for an emulator
param([switch]$AllAbis, [switch]$Emulator)
$ErrorActionPreference = "Stop"

$env:ANDROID_HOME = "D:\DevTools\android-sdk"
$env:ANDROID_NDK_HOME = "D:\DevTools\android-sdk\ndk\27.2.12479018"
# Symbols stripped for the phone only; the desktop's release profile is untouched.
$env:CARGO_PROFILE_RELEASE_STRIP = "symbols"

$repo = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$out = Join-Path $PSScriptRoot "app\build\generated\uniffi"
$abis = @("-t", "arm64-v8a")
if ($AllAbis) { $abis += @("-t", "armeabi-v7a") }
if ($Emulator) { $abis += @("-t", "x86_64") }

Push-Location $repo
try {
    & cargo ndk @abis --platform 26 -o (Join-Path $out "jniLibs") build -p yozma-mobile --release --lib
    if ($LASTEXITCODE -ne 0) { throw "cargo ndk failed ($LASTEXITCODE)" }

    # The bindings come from a host build: UniFFI reads them from symbols, which the phone's
    # stripped library no longer has. The interface is the same on every target.
    $env:CARGO_PROFILE_RELEASE_STRIP = $null
    & cargo build -q -p yozma-mobile --lib
    if ($LASTEXITCODE -ne 0) { throw "host build failed ($LASTEXITCODE)" }
    $lib = Join-Path $repo "target\debug\yozma_mobile.dll"
    & cargo run -q -p yozma-mobile --features bindgen --bin uniffi-bindgen -- generate --library $lib --language kotlin --out-dir (Join-Path $out "kotlin") --no-format
    if ($LASTEXITCODE -ne 0) { throw "uniffi-bindgen failed ($LASTEXITCODE)" }

    Get-ChildItem -Recurse (Join-Path $out "jniLibs") -Filter *.so | ForEach-Object {
        Write-Host ("{0}: {1} MB" -f $_.Directory.Name, [math]::Round($_.Length / 1MB, 2))
    }
} finally {
    Pop-Location
}
