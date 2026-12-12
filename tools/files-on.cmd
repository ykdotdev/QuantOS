@echo off
rem files-on.cmd - folders, drives and Win+E open in the QuantOS file manager (beta). Explorer stays the
rem shell: taskbar, Start, desktop and Settings are unchanged. Per user, no admin needed.
rem "files-on.cmd norestart" skips restarting Explorer (used at first sign-in). files-off.cmd undoes it.
set D=%LOCALAPPDATA%\QuantOS
mkdir "%D%" 2>nul
taskkill /f /im quantos.exe >nul 2>&1
del /q "%D%\old*.exe" 2>nul
if exist "%D%\quantos.exe" ren "%D%\quantos.exe" old%RANDOM%.exe
copy /y "%~dp0quantos.exe" "%D%\quantos.exe" >nul
if not exist "%D%\quantos.exe" (echo quantos.exe not found next to this script & exit /b 1)
for %%K in (Directory Drive) do (
  reg add "HKCU\Software\Classes\%%K\shell" /ve /d open /f >nul
  reg add "HKCU\Software\Classes\%%K\shell\open\command" /ve /d "\"%D%\quantos.exe\" --open \"%%1\"" /f >nul
  reg add "HKCU\Software\Classes\%%K\shell\explore\command" /ve /d "\"%D%\quantos.exe\" --open \"%%1\"" /f >nul
)
reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v QuantOSFiles /d "\"%D%\quantos.exe\" --files-resident" /f >nul
reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced" /v DisabledHotkeys /d E /f >nul
if /i "%~1"=="norestart" goto done
rem Explorer reads DisabledHotkeys when it starts
taskkill /f /im explorer.exe >nul 2>&1
start explorer.exe
ping -n 4 127.0.0.1 >nul
start "" "%D%\quantos.exe" --files-resident
:done
echo Folders, drives and Win+E now open in the QuantOS file manager.
echo To pin it: open a folder, right-click its taskbar button, choose "Pin to taskbar".
