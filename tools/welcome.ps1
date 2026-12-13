# welcome.ps1 - the first sign-in screen. Shows what firstboot.ps1 is doing, asks for a password
# (setup creates the account without one), then says what this PC is set to.
#   -StateFile/-SetupPid  follow a running firstboot.ps1 (it writes "step|steps|text", then "done")
#   -PasswordOnly         just the password page, in a normal window (set-password.ps1)
#   -Snapshot <folder>    save each page as PNG and exit (for docs/tests)
param([string]$StateFile, [int]$SetupPid, [switch]$PasswordOnly, [string]$Snapshot)
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$mark = 'HKCU:\Software\QuantOS'
if (-not $PasswordOnly -and -not $Snapshot) {
  if ((Get-ItemProperty $mark -ErrorAction SilentlyContinue).WelcomeDone) { exit }
  $first = $false
  $mutex = New-Object Threading.Mutex $true, 'Local\QuantOSWelcome', ([ref]$first)
  if (-not $first) { exit }
}
. (Join-Path $here 'ui\theme.ps1')

function Test-NoPassword { [bool](([ADSI]"WinNT://./$env:USERNAME,user").UserFlags.Value -band 0x20) }
# ADSI keeps the password off any command line. Resetting needs administrator rights; changing the
# empty password doesn't, so that is the fallback when this runs from RunOnce.
function Set-AccountPassword([string]$user, [string]$new) {
  $u = [ADSI]"WinNT://./$user,user"
  try { $u.psbase.Invoke('SetPassword', $new) } catch { $u.psbase.Invoke('ChangePassword', '', $new) }
  try { $u.UserFlags.Value = $u.UserFlags.Value -band (-bnot 0x20); $u.SetInfo() } catch {}   # clear "password not required"
}

$size = if ($PasswordOnly) { 'Width="620" Height="640" MinWidth="420" MinHeight="420"' } else { 'WindowStyle="None" ResizeMode="NoResize" WindowState="Maximized" Topmost="True"' }
$win = New-UiWindow (@'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="Welcome to QuantOS" #SIZE# WindowStartupLocation="CenterScreen" Background="@canvas@" Foreground="@ink@" FontFamily="@font@" FontSize="15" UseLayoutRounding="True">
  <Window.Resources>
<!--styles-->
  </Window.Resources>
  <Grid Background="@canvas@">
    <Grid.RowDefinitions><RowDefinition Height="Auto"/><RowDefinition/></Grid.RowDefinitions>
    <Border x:Name="Wave" Grid.RowSpan="2"/>
    <StackPanel x:Name="Logo" Orientation="Horizontal" HorizontalAlignment="Left" Margin="40,32,40,12">
      <!--mark 36-->
      <TextBlock Text="QuantOS" FontSize="21" FontWeight="SemiBold" VerticalAlignment="Center" Margin="13,0,0,0"/>
    </StackPanel>
    <ScrollViewer Grid.Row="1" VerticalScrollBarVisibility="Auto" Focusable="False"><Grid x:Name="Body" MaxWidth="@body@" HorizontalAlignment="Left" VerticalAlignment="Center" Margin="40,12,40,48">

      <StackPanel x:Name="Busy" VerticalAlignment="Center">
        <TextBlock Text="Welcome to QuantOS" FontSize="52" FontWeight="Medium" TextWrapping="Wrap" AutomationProperties.HeadingLevel="Level1"/>
        <TextBlock Text="Getting your PC ready. This takes a minute or two." FontSize="18" Foreground="@ink2@" TextWrapping="Wrap" Margin="2,16,0,34"/>
        <ProgressBar x:Name="Progress" Maximum="7" AutomationProperties.Name="Setup progress"/>
        <TextBlock x:Name="Step" Style="{StaticResource Note}" FontSize="14" Margin="0,12,0,0" Text="Getting ready" AutomationProperties.LiveSetting="Polite"/>
      </StackPanel>

      <StackPanel x:Name="Password" Visibility="Collapsed" VerticalAlignment="Center">
        <TextBlock Text="Set a password" FontSize="46" FontWeight="Medium" AutomationProperties.HeadingLevel="Level1"/>
        <TextBlock x:Name="Why" Foreground="@ink2@" FontSize="16.5" TextWrapping="Wrap" Margin="2,12,0,26"/>
        <TextBlock Text="Password" FontWeight="Medium" Margin="2,0,0,7"/>
        <PasswordBox x:Name="P1" AutomationProperties.Name="Password"/>
        <TextBlock Text="Type it again" FontWeight="Medium" Margin="2,16,0,7"/>
        <PasswordBox x:Name="P2" AutomationProperties.Name="Type it again"/>
        <TextBlock x:Name="Msg" Style="{StaticResource Warn}" FontSize="14" MinHeight="20" Margin="2,10,0,12" AutomationProperties.LiveSetting="Assertive"/>
        <WrapPanel>
          <Button x:Name="Ok" Style="{StaticResource Accent}" Content="Set password" MinHeight="48" Padding="26,0" IsDefault="True"/>
          <Button x:Name="Later" Content="Not now" MinHeight="48" Padding="26,0"/>
        </WrapPanel>
      </StackPanel>

      <StackPanel x:Name="Done" Visibility="Collapsed" VerticalAlignment="Center">
        <TextBlock x:Name="DoneTitle" Text="You're all set" FontSize="52" TextWrapping="Wrap" FontWeight="Medium" AutomationProperties.HeadingLevel="Level1"/>
        <TextBlock x:Name="DoneText" Text="You can switch most QuantOS changes back in QuantOS Settings, in Start." Foreground="@ink2@" FontSize="16.5" TextWrapping="Wrap" Margin="2,12,0,24"/>
        <Border x:Name="FactCard" Style="{StaticResource Card}" Margin="0,0,0,24"><Grid x:Name="Facts"><Grid.ColumnDefinitions><ColumnDefinition Width="Auto"/><ColumnDefinition/></Grid.ColumnDefinitions></Grid></Border>
        <WrapPanel>
          <Button x:Name="Desktop" Style="{StaticResource Accent}" Content="Go to the desktop  &#x2192;" AutomationProperties.Name="Go to the desktop" MinHeight="48" Padding="26,0"/>
          <Button x:Name="Settings" Content="Open QuantOS Settings" MinHeight="48" Padding="26,0"/>
        </WrapPanel>
      </StackPanel>
    </Grid></ScrollViewer>
  </Grid>
</Window>
'@.Replace('#SIZE#', $size).Replace('@body@', "$([int](540 * [Math]::Min($script:uiText, 1.5)))"))
$el = @{}; foreach ($n in 'Busy', 'Progress', 'Step', 'Password', 'P1', 'P2', 'Msg', 'Ok', 'Later', 'Why', 'Done', 'DoneTitle', 'DoneText', 'FactCard', 'Facts', 'Desktop', 'Settings') { $el[$n] = $win.FindName($n) }
$win.Tag.Quiet.Add($win.FindName('Logo')); $win.Tag.Quiet.Add($win.FindName('Body'))
$el.Why.Text = "Your Windows account `"$env:USERNAME`" has none yet, so anyone can open this PC and your files. Windows keeps the password on this PC; QuantOS doesn't save or send it."

function Show-Screen([string]$name) {
  foreach ($n in 'Busy', 'Password', 'Done') { $el[$n].Visibility = if ($n -eq $name) { 'Visible' } else { 'Collapsed' } }
  if ($name -ne 'Busy') { $win.Tag.SetBoost(0); $win.Topmost = $false }   # only setup itself covers everything
  if ($name -eq 'Password') { [void]$el.P1.Focus() }
  if ($name -eq 'Done') { Show-Facts; [void]$el.Desktop.Focus() }
  $win.Tag.Refresh()
}
function Show-Facts {
  $cfg = try { Get-Content "$env:windir\Setup\Scripts\quantos.json" -Raw -ErrorAction Stop | ConvertFrom-Json } catch { $null }
  $rows = @(,@('Password', $(if (Test-NoPassword) { 'Not set. Add one in Settings > Accounts > Sign-in options' } else { 'Set' }), (Test-NoPassword)))
  if ($cfg) {
    $rows += ,@('Antivirus', $(if ($cfg.Defender -eq 'Off') { 'Off: this PC has no virus protection' } else { 'Microsoft Defender is on' }), ($cfg.Defender -eq 'Off'))
    $rows += ,@('Updates', $(if ($cfg.Updates -eq 'Manual') { 'Only when you check for them' } else { 'Automatic' }), ($cfg.Updates -eq 'Manual'))
    $rows += ,@('Folders open in', $(if ($cfg.FileManager) { 'QuantOS file manager (beta)' } else { 'File Explorer' }), $false)
  }
  $g = $el.Facts; $g.Children.Clear(); $g.RowDefinitions.Clear()
  for ($i = 0; $i -lt $rows.Count; $i++) {
    $g.RowDefinitions.Add((New-Object Windows.Controls.RowDefinition -Property @{ Height = 'Auto' }))
    for ($c = 0; $c -lt 2; $c++) {
      $tb = New-Object Windows.Controls.TextBlock -Property @{ Text = $rows[$i][$c]; Margin = $(if ($c) { '0,5' } else { '0,5,28,5' }); TextWrapping = 'Wrap' }
      $tb.Foreground = Get-UiBrush $(if (-not $c) { 'muted' } elseif ($rows[$i][2]) { 'amber' } else { 'ink' })
      [Windows.Controls.Grid]::SetRow($tb, $i); [Windows.Controls.Grid]::SetColumn($tb, $c); [void]$g.Children.Add($tb)
    }
  }
}
function Show-Next { if (Test-NoPassword) { Show-Screen 'Password' } else { Show-Screen 'Done' } }
function Close-Welcome {
  if (-not (Test-Path $mark)) { New-Item $mark -Force | Out-Null }
  Set-ItemProperty $mark WelcomeDone 1 -Type DWord
  $win.Close()
}

# the password window from set-password.ps1 ends on the same last page, without the summary
function Show-Finished([string]$title, [string]$text) {
  Show-Screen 'Done'
  $el.DoneTitle.Text = $title; $el.DoneText.Text = $text
  $el.FactCard.Visibility = 'Collapsed'; $el.Settings.Visibility = 'Collapsed'; $el.Desktop.Content = 'Close'
  [Windows.Automation.AutomationProperties]::SetName($el.Desktop, 'Close')
}
# help while typing, without nagging: only once the second entry can't become the first one any more
$hint = {
  $a = $el.P1.Password; $b = $el.P2.Password
  $el.Msg.Text = if ($b -and -not $a.StartsWith($b, [StringComparison]::Ordinal)) { "The two passwords don't match." } elseif ([Windows.Input.Keyboard]::IsKeyToggled('CapsLock')) { 'Caps Lock is on.' } else { '' }
}
foreach ($p in $el.P1, $el.P2) { $p.Add_PasswordChanged($hint); $p.Add_PreviewKeyUp({ param($s, $e) if ($e.Key -eq 'CapsLock') { & $hint } }) }
$el.Ok.Add_Click({
  if ($el.P1.Password.Length -lt 4) { $el.Msg.Text = 'Use at least 4 characters.'; [void]$el.P1.Focus(); return }
  if ($el.P1.Password -ne $el.P2.Password) { $el.P2.Clear(); $el.Msg.Text = "The two passwords don't match."; [void]$el.P2.Focus(); return }
  try { Set-AccountPassword $env:USERNAME $el.P1.Password } catch {
    $e = $_.Exception; while ($e.InnerException) { $e = $e.InnerException }
    $el.Msg.Text = "Windows didn't accept it: $($e.Message)"; return
  }
  $el.P1.Clear(); $el.P2.Clear()
  if ($PasswordOnly) { Show-Finished 'Password set' 'Use it the next time you sign in.' } else { Show-Screen 'Done' }
})
$el.Later.Add_Click({ if ($PasswordOnly) { $win.Close() } else { Show-Screen 'Done' } })
$el.Desktop.Add_Click({ if ($PasswordOnly) { $win.Close() } else { Close-Welcome } })
$el.Settings.Add_Click({
  Start-Process powershell -WindowStyle Hidden -ArgumentList "-NoProfile -ExecutionPolicy Bypass -STA -File `"$(Join-Path $here 'quantos-settings.ps1')`""
  Close-Welcome
})

$timer = New-Object Windows.Threading.DispatcherTimer -Property @{ Interval = [TimeSpan]::FromMilliseconds(400) }
$script:seen = ''; $script:seenAt = Get-Date
$timer.Add_Tick({
  $t = try { [IO.File]::ReadAllText($StateFile) } catch { '' }
  if ($t -and $t -ne $script:seen) { $script:seen = $t; $script:seenAt = Get-Date }
  # setup ended without saying so, or one step has taken 10 minutes: carry on, never trap anyone here
  $stuck = ((Get-Date) - $script:seenAt).TotalMinutes -gt 10
  if ($t -eq 'done' -or $stuck -or -not (Get-Process -Id $SetupPid -ErrorAction SilentlyContinue)) { $timer.Stop(); $el.Progress.Value = 7; Show-Next; return }
  $p = $t -split '\|'
  if ($p.Count -eq 3) { $el.Step.Text = $p[2]; $el.Progress.Value = [int]$p[0] - 0.5; $win.Tag.SetBoost(([int]$p[0]) / 7) }
})

$win.Add_ContentRendered({
  if ($Snapshot) {
    New-Item -ItemType Directory -Force $Snapshot | Out-Null
    $el.Progress.Value = 4.5; $el.Step.Text = 'Tidying the desktop'
    foreach ($n in 'Busy', 'Password', 'Done') {
      Show-Screen $n; $win.UpdateLayout()
      $win.Dispatcher.Invoke([action] {}, 'Background')
      $bmp = New-Object Windows.Media.Imaging.RenderTargetBitmap ([int]$win.ActualWidth), ([int]$win.ActualHeight), 96, 96, ([Windows.Media.PixelFormats]::Pbgra32)
      $bmp.Render($win.Content)
      $enc = New-Object Windows.Media.Imaging.PngBitmapEncoder; $enc.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bmp))
      $fs = [IO.File]::Create((Join-Path $Snapshot "welcome-$n.png")); $enc.Save($fs); $fs.Close()
    }
    $win.Close(); return
  }
  [void]$win.Activate()
  if ($PasswordOnly) { if (-not (Test-NoPassword)) { Show-Finished 'You already have a password' 'Change it in Settings > Accounts > Sign-in options.' } } elseif ($StateFile) { $timer.Start() } else { Show-Next }
})
if ($PasswordOnly) { Show-Screen 'Password' }
if ($Snapshot) { $win.WindowState = 'Normal'; $win.WindowStartupLocation = 'Manual'; $win.Topmost = $false; $win.ShowInTaskbar = $false; $win.Left = -4000; $win.Top = 0; $win.Width = 1366; $win.Height = 768 }
[void]$win.ShowDialog()
