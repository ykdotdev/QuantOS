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
rem its copy goes too, once the program has let go of it
ping -n 2 127.0.0.1 >nul
del /q "%LOCALAPPDATA%\QuantOS\quantos.exe" "%LOCALAPPDATA%\QuantOS\old*.exe" 2>nul
rmdir "%LOCALAPPDATA%\QuantOS" 2>nul
echo Folders and Win+E open in File Explorer again.
