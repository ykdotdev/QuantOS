@echo off
rem Build.cmd - double-click to open QuantOS Builder (asks for administrator rights).
rem Command-line use instead: build.ps1 from an admin PowerShell (see README).
powershell -NoProfile -ExecutionPolicy Bypass -Command "try { Start-Process powershell -Verb RunAs -WindowStyle Hidden -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-STA','-File',('\"' + '%~dp0QuantOS-Builder.ps1' + '\"') -ErrorAction Stop } catch { exit 1 }"
if errorlevel 1 (
  echo QuantOS Builder needs administrator rights to work with Windows images.
  pause
)
