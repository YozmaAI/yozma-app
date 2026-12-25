; Yozma test copy: the released installer, then the same program with another Uzbek model inside.
Unicode true
!include LogicLib.nsh
!include WordFunc.nsh
!insertmacro VersionCompare
Name "Yozma sinov"
OutFile "${OUT}"
RequestExecutionLevel user
SetCompressor /FINAL zlib
AutoCloseWindow true
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Uzbek.nlf"
Page instfiles

Section
  ReadRegStr $3 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Yozma" "DisplayVersion"
  ${If} $3 != ""
    ${VersionCompare} "$3" "${VERSION}" $4
    ${If} $4 == 1
      MessageBox MB_YESNO|MB_ICONQUESTION "Kompyuteringizda yangiroq Yozma bor ($3). Uning o'rniga yangi modelli ${VERSION} o'rnatilsinmi?" /SD IDYES IDYES go
      Quit
      go:
    ${EndIf}
  ${EndIf}
  InitPluginsDir
  SetOutPath $PLUGINSDIR
  DetailPrint "Yozma o'rnatilmoqda..."
  SetCompress off
  File "/oname=yozma-setup.exe" "${APP}"
  SetCompress auto
  ExecWait '"$PLUGINSDIR\yozma-setup.exe" /S' $0
  ${If} $0 <> 0
    MessageBox MB_ICONSTOP "Yozma o'rnatilmadi (xato $0)." /SD IDOK
    SetErrorLevel 1
    Quit
  ${EndIf}
  Delete "$PLUGINSDIR\yozma-setup.exe"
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
    Quit
  ${EndIf}
  DetailPrint "Yangi nutq modeli qo'yilmoqda..."
  SetOutPath "$1"
  ClearErrors
  File "${EXE}"
  ${If} ${Errors}
    MessageBox MB_ICONSTOP "Yangi model qo'yilmadi. Yozma'ni yopib, qayta urinib ko'ring." /SD IDOK
    SetErrorLevel 1
    Quit
  ${EndIf}
  ${IfNot} ${Silent}
    Exec '"$1\Yozma.exe"'
  ${EndIf}
SectionEnd
