@echo off
rem updates-manual.cmd - run as administrator. Windows Update only runs when you click
rem "Check for updates" in Settings. Remember to do that regularly: security fixes stop otherwise.
set P=HKLM\SOFTWARE\Policies\Microsoft
reg add "%P%\Windows\WindowsUpdate\AU" /v NoAutoUpdate /t REG_DWORD /d 1 /f >nul || (echo Run this as administrator. & exit /b 1)
reg add "%P%\Windows\DeliveryOptimization" /v DODownloadMode /t REG_DWORD /d 0 /f >nul
reg add "%P%\WindowsStore" /v AutoDownload /t REG_DWORD /d 2 /f >nul
echo Windows Update is now manual.
