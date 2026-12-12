@echo off
rem updates-auto.cmd - run as administrator. Automatic Windows Update again (undoes updates-manual.cmd).
net session >nul 2>&1 || (echo Run this as administrator. & exit /b 1)
set P=HKLM\SOFTWARE\Policies\Microsoft
reg delete "%P%\Windows\WindowsUpdate\AU" /v NoAutoUpdate /f >nul 2>&1
reg delete "%P%\Windows\DeliveryOptimization" /v DODownloadMode /f >nul 2>&1
reg delete "%P%\WindowsStore" /v AutoDownload /f >nul 2>&1
echo Windows Update is automatic again.
