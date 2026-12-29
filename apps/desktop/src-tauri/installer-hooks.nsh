; What the installer's own template does not do. Tauri includes this from its installer script.
; Saved as UTF-8 with a byte order mark, so NSIS reads the Russian menu line below as it is.
;
; The uninstaller also runs during an update, where nothing of the person's may go.

; Voice messages saved from Telegram Desktop (.ogg) and other audio go to text with Yozma: a
; "Yozma bilan matnga aylantirish" line on the file's right-click menu, and Yozma in "Open with".
; Yozma never becomes the default program for any of these files: a double click still opens the
; player the person had. Tauri's own fileAssociations would make it the default, so it is not used.
!macro YOZMA_AUDIO_TYPE EXT
  WriteRegStr HKCU "Software\Classes\.${EXT}\OpenWithProgids" "Yozma.Audio" ""
  WriteRegStr HKCU "Software\Classes\Applications\Yozma.exe\SupportedTypes" ".${EXT}" ""
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\Yozma" "MUIVerb" "$R9"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\Yozma" "Icon" "$INSTDIR\Yozma.exe,0"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\Yozma\command" "" '"$INSTDIR\Yozma.exe" "%1"'
!macroend

!macro YOZMA_AUDIO_TYPE_REMOVE EXT
  DeleteRegValue HKCU "Software\Classes\.${EXT}\OpenWithProgids" "Yozma.Audio"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\Yozma"
!macroend

; An update comes with no window, so nobody would see it fail. Yozma has just closed itself for it: if
; something still holds on to its file after a while (a virus scanner, a backup), the version that is
; there is started again, and it tries later.
!macro NSIS_HOOK_PREINSTALL
  ${If} ${Silent}
  ${AndIf} $UpdateMode = 1
  ${AndIf} ${FileExists} "$INSTDIR\Yozma.exe"
    StrCpy $R8 0
    ${Do}
      ClearErrors
      FileOpen $R9 "$INSTDIR\Yozma.exe" a
      ${IfNot} ${Errors}
        FileClose $R9
        ${ExitDo}
      ${EndIf}
      IntOp $R8 $R8 + 1
      ${If} $R8 > 60
        nsis_tauri_utils::RunAsUser "$INSTDIR\Yozma.exe" "--quiet"
        SetErrorLevel 1
        Quit
      ${EndIf}
      Sleep 500
    ${Loop}
    ClearErrors
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; The menu line in the installer's language: 1049 is Russian, 1033 English, anything else Uzbek.
  StrCpy $R9 "Yozma bilan matnga aylantirish"
  ${If} $LANGUAGE = 1049
    StrCpy $R9 "Преобразовать в текст в Yozma"
  ${ElseIf} $LANGUAGE = 1033
    StrCpy $R9 "Turn into text with Yozma"
  ${EndIf}
  WriteRegStr HKCU "Software\Classes\Yozma.Audio" "" "Audio"
  WriteRegStr HKCU "Software\Classes\Yozma.Audio\DefaultIcon" "" "$INSTDIR\Yozma.exe,0"
  WriteRegStr HKCU "Software\Classes\Yozma.Audio\shell\open" "FriendlyAppName" "Yozma"
  WriteRegStr HKCU "Software\Classes\Yozma.Audio\shell\open\command" "" '"$INSTDIR\Yozma.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Applications\Yozma.exe\shell\open\command" "" '"$INSTDIR\Yozma.exe" "%1"'
  !insertmacro YOZMA_AUDIO_TYPE "ogg"
  !insertmacro YOZMA_AUDIO_TYPE "oga"
  !insertmacro YOZMA_AUDIO_TYPE "opus"
  !insertmacro YOZMA_AUDIO_TYPE "mp3"
  !insertmacro YOZMA_AUDIO_TYPE "m4a"
  !insertmacro YOZMA_AUDIO_TYPE "wav"
  ; Explorer reads the menus again without a restart.
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

; Claude Code and the others have Yozma in their settings, if the person has put it there. Without the file
; they would complain at every step, so it is taken out while the file can still do it itself.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    nsExec::Exec '"$INSTDIR\Yozma.exe" --forget'
    Pop $0
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Yozma"
    DeleteRegKey HKCU "Software\Classes\yozma"
    DeleteRegKey HKCU "Software\Classes\Yozma.Audio"
    DeleteRegKey HKCU "Software\Classes\Applications\Yozma.exe"
    !insertmacro YOZMA_AUDIO_TYPE_REMOVE "ogg"
    !insertmacro YOZMA_AUDIO_TYPE_REMOVE "oga"
    !insertmacro YOZMA_AUDIO_TYPE_REMOVE "opus"
    !insertmacro YOZMA_AUDIO_TYPE_REMOVE "mp3"
    !insertmacro YOZMA_AUDIO_TYPE_REMOVE "m4a"
    !insertmacro YOZMA_AUDIO_TYPE_REMOVE "wav"
    ; An update that was still waiting.
    RMDir /r "$LOCALAPPDATA\Yozma\update"
    ${If} $DeleteAppDataCheckboxState = 1
      nsExec::Exec 'cmdkey /delete:"Yozma/refresh-token"'
      Pop $0
      nsExec::Exec 'cmdkey /delete:"Yozma/history-key"'
      Pop $0
      Delete "$LOCALAPPDATA\Yozma\yozma.db"
      Delete "$LOCALAPPDATA\Yozma\yozma.db-wal"
      Delete "$LOCALAPPDATA\Yozma\yozma.db-shm"
      Delete "$LOCALAPPDATA\Yozma\crash-report.txt"
      RMDir /r "$LOCALAPPDATA\Yozma\logs"
      RMDir /r "$LOCALAPPDATA\Yozma\audio"
      RMDir "$LOCALAPPDATA\Yozma"
    ${EndIf}
  ${EndIf}
!macroend
