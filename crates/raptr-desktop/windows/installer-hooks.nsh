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
!macroend
