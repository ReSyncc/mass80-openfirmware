; MASS80 Manager's NSIS installer hooks (docs/contracts/lifecycle/README.md "Windows"; merged into the
; release build by src-tauri/tauri.bundle.conf.json). Compile-checked only: no Windows build has run it.
;
; Uninstalling the app stops the service it carries and removes its Start at login value (the Run value
; HKCU\Software\Microsoft\Windows\CurrentVersion\Run\m80d), so nothing is left that would start a program
; that no longer exists. An update (the installer run over an existing install, $UpdateMode 1) keeps both.
; The configuration, the data directory and the log files stay (README "Uninstalling and what stays").

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    nsExec::Exec '"$INSTDIR\m80d.exe" stop --json'
    Pop $0
    nsExec::Exec '"$INSTDIR\m80d.exe" login-item off --json'
    Pop $0
  ${EndIf}
!macroend
