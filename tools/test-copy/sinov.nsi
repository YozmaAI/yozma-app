; Yozma test copy: the test installer, then the speech models beside it.
Unicode true
!include LogicLib.nsh
Name "Yozma sinov"
OutFile "${OUT}"
RequestExecutionLevel user
SetCompressor zlib
ShowInstDetails show
AutoCloseWindow true
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Uzbek.nlf"
Page instfiles

Section
  InitPluginsDir
  SetOutPath $PLUGINSDIR
  DetailPrint "Yozma o'rnatilmoqda..."
  File "/oname=yozma-setup.exe" "${APP}"
  ExecWait '"$PLUGINSDIR\yozma-setup.exe" /S' $0
  ${If} $0 <> 0
    MessageBox MB_ICONSTOP "Yozma o'rnatilmadi (xato $0)." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  ; The folder the installer really used; it is written there in quotes.
  ReadRegStr $1 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Yozma" "InstallLocation"
  StrCpy $2 $1 1
  ${If} $2 == '"'
    StrCpy $1 $1 "" 1
    StrCpy $1 $1 -1
  ${EndIf}
  ${If} $1 == ""
    StrCpy $1 "$LOCALAPPDATA\Yozma"
  ${EndIf}
  ${IfNot} ${FileExists} "$1\Yozma.exe"
    MessageBox MB_ICONSTOP "Yozma papkasi topilmadi." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  DetailPrint "Nutq modeli qo'yilmoqda..."
  SetOutPath "$1\tinyasr"
  File "${MODELS}/uz.tzf"
  File "${MODELS}/en-ru-uk.tzf"
  File "${MODELS}/silero_vad.onnx"
  SetOutPath "$1"
  ${IfNot} ${Silent}
    Exec '"$1\Yozma.exe"'
  ${EndIf}
SectionEnd
