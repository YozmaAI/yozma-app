; What the installer's own template does not do. Tauri includes this from its installer script.
;
; The uninstaller also runs during an update, where nothing of the person's may go.

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Yozma"
    DeleteRegKey HKCU "Software\Classes\yozma"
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
      RMDir "$LOCALAPPDATA\Yozma"
    ${EndIf}
  ${EndIf}
!macroend
