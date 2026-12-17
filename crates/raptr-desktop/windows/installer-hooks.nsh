; Hooks for Tauri's NSIS installer (tauri.conf.json: bundle > windows > nsis > installerHooks).
;
; An AI tool keeps `raptr.exe mcp` running, and Windows won't replace or delete a running
; .exe, so updating or uninstalling would fail. Before files change, stop the raptr.exe
; processes that run from this install folder. Other copies of raptr.exe (another
; install, a raptr you built) are left alone. The AI tool starts `raptr mcp` again
; when it next needs it.
;
; PowerShell reads the folder from an environment variable, so no path is ever quoted
; into the command. Win32_Process has every process's full path, also from this 32-bit
; installer.
;
; Uninstalling (not updating, which runs this uninstaller with /UPDATE): once the app is
; closed, `raptr.exe uninstall --installer` takes out what points at the app's files and
; would break without them: opening at login (the Run key, also its StartupApproved
; entry) and Raptr's entry in the AI tools' MCP settings. The app's "Remove Raptr from
; this computer…" did this already if it was used; then there's nothing left to do.
;
; The data folder (%LOCALAPPDATA%\Xena Studios\Raptr: servers, backups, settings) is
; never deleted here. Tauri's "Delete the application data" box (Tauri 2.13) removes
; $APPDATA\dev.raptr.desktop and $LOCALAPPDATA\dev.raptr.desktop: the web view's data,
; not Raptr's. Afterwards the uninstaller says where the servers still are.

!macro RAPTR_STOP_SIDECARS
  Push $0
  System::Call 'Kernel32::SetEnvironmentVariable(t "RAPTR_INSTDIR", t "$INSTDIR")'
  nsExec::Exec `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$$dir = $$env:RAPTR_INSTDIR.TrimEnd('\') + '\'; Get-CimInstance Win32_Process | Where-Object { $$_.Name -eq 'raptr.exe' -and $$_.ExecutablePath -and $$_.ExecutablePath.StartsWith($$dir, [StringComparison]::OrdinalIgnoreCase) } | ForEach-Object { Stop-Process -Id $$_.ProcessId -Force -ErrorAction SilentlyContinue }"`
  Pop $0 ; the exit code: nothing to do if it failed, the install says what's locked
  Pop $0
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro RAPTR_STOP_SIDECARS
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro RAPTR_STOP_SIDECARS
  ${If} $UpdateMode <> 1
    ; Closed first (Tauri asks again below, finding it closed), so the clean-up isn't
    ; done for an uninstall that's then cancelled.
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    ${If} ${FileExists} "$INSTDIR\raptr.exe"
      Push $0
      nsExec::Exec `"$INSTDIR\raptr.exe" uninstall --installer`
      Pop $0 ; the exit code: nothing to do if it failed, the entries point at a missing program
      Pop $0
    ${EndIf}
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${PRODUCTNAME}"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
  ${AndIf} $PassiveMode <> 1
  ${AndIf} ${FileExists} "$LOCALAPPDATA\Xena Studios\Raptr\*.*"
    MessageBox MB_OK|MB_ICONINFORMATION "Your servers, backups and settings are still in $LOCALAPPDATA\Xena Studios\Raptr. Delete that folder to remove them too." /SD IDOK
  ${EndIf}
!macroend
