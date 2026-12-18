# Builds the Android app with the tools in D:\DevTools, so nothing has to be on PATH and the
# Gradle cache stays off the nearly full C: drive.
#   powershell -File apps\android\build.ps1              # debug APK
#   powershell -File apps\android\build.ps1 -Install     # and install it on the connected phone
param(
    [switch]$Install,
    [switch]$AllAbis,
    [switch]$SkipRust,
    [string]$Task = "assembleDebug"
)
$ErrorActionPreference = "Stop"

if (-not $SkipRust) {
    & (Join-Path $PSScriptRoot "rust.ps1") -AllAbis:$AllAbis
}

$env:JAVA_HOME = "D:\DevTools\jdk-21"
$env:ANDROID_HOME = "D:\DevTools\android-sdk"
$env:GRADLE_USER_HOME = "D:\DevTools\gradle-home"
$env:Path = "$env:JAVA_HOME\bin;$env:ANDROID_HOME\platform-tools;$env:Path"

$root = $PSScriptRoot
$local = Join-Path $root "local.properties"
if (-not (Test-Path $local)) {
    Set-Content -Path $local -Encoding ascii -Value "sdk.dir=D\:\\DevTools\\android-sdk"
}

Push-Location $root
try {
    & .\gradlew.bat --no-daemon $Task
    if ($LASTEXITCODE -ne 0) { throw "Gradle failed ($LASTEXITCODE)" }
    $apk = Join-Path $root "app\build\outputs\apk\debug\app-debug.apk"
    if (Test-Path $apk) { Write-Host "APK: $apk ($([math]::Round((Get-Item $apk).Length / 1MB, 2)) MB)" }
    if ($Install) {
        & adb install -r $apk
        if ($LASTEXITCODE -ne 0) { throw "adb install failed" }
        & adb shell am start -n app.yozma/.MainActivity
    }
} finally {
    Pop-Location
}
