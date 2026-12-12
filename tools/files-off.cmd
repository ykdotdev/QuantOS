@echo off
rem files-off.cmd - folders and Win+E open in File Explorer again (undoes files-on.cmd).
for %%K in (Directory Drive) do (
  reg delete "HKCU\Software\Classes\%%K\shell\open" /f >nul 2>&1
  reg delete "HKCU\Software\Classes\%%K\shell\explore" /f >nul 2>&1
  reg delete "HKCU\Software\Classes\%%K\shell" /ve /f >nul 2>&1
)
reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v QuantOSFiles /f >nul 2>&1
reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced" /v DisabledHotkeys /f >nul 2>&1
taskkill /f /im quantos.exe >nul 2>&1
taskkill /f /im explorer.exe >nul 2>&1
start explorer.exe
echo Folders and Win+E open in File Explorer again.
