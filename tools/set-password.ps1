# set-password.ps1 - set a password for this account. The welcome screen asks for one at the first
# sign-in, because setup creates the account without it. Run this any time if you chose "Not now".
& (Join-Path (Split-Path -Parent $MyInvocation.MyCommand.Path) 'welcome.ps1') -PasswordOnly
