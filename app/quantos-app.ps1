# quantos-app.ps1 - the QuantOS window for a PC that already has Windows. QuantOS-Beta.exe unpacks and starts it.
#   -Page start   what would you like to do? Needs no administrator rights and changes nothing.
#   -Page slim    choose, confirm, apply (administrator)
#   -Page panel   the QuantOS Panel: live numbers and a switch for every setting (administrator)
#   -Page undo    the Panel, opened on Undo
#   -Snapshot <folder>   saves a picture of every page and exits; changes nothing (for docs and tests)
# Exit code 77 tells the exe that QuantOS was undone and its files can go.
param([ValidateSet('start', 'slim', 'panel', 'undo')][string]$Page = 'start', [string]$UserSid, [string]$Snapshot)
$ErrorActionPreference = 'Stop'
$Version = '0.9.0-beta'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase
trap { [Windows.MessageBox]::Show("QuantOS had to stop:`n`n$($_.Exception.Message)", 'QuantOS (beta)', 'OK', 'Error') | Out-Null; exit 1 }
$tools = @((Join-Path $here 'tools'), (Join-Path (Split-Path $here) 'tools')) | Where-Object { Test-Path "$_\ui\theme.ps1" } | Select-Object -First 1   # unpacked, or the repository
. (Join-Path $tools 'ui\theme.ps1')
$QuantUser = $UserSid; $EngineDir = $here
. (Join-Path $here 'engine.ps1')
$dots = [string][char]0x2026; $dash = [string][char]0x2013
$elevated = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if ($Page -ne 'start' -and -not $elevated -and -not $Snapshot) { throw 'This page needs administrator rights. Start it from QuantOS-Beta.exe or the Start menu.' }
$script:slimmed = Test-Path $BackupFile
$script:exitCode = 0

# ---------- window ----------
$xaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="QuantOS (beta)" Width="1080" Height="760" MinWidth="560" MinHeight="480"
        WindowStartupLocation="CenterScreen" Background="@canvas@" Foreground="@ink@" FontFamily="@font@" FontSize="14.5" UseLayoutRounding="True">
  <Window.Resources>
<!--styles-->
    <Style x:Key="Big" TargetType="TextBlock"><Setter Property="FontFamily" Value="@mono@"/><Setter Property="FontSize" Value="38"/><Setter Property="Foreground" Value="@ink@"/><Setter Property="Margin" Value="0,10,0,2"/></Style>
    <Style x:Key="BetaPill" TargetType="Border"><Setter Property="CornerRadius" Value="10"/><Setter Property="BorderThickness" Value="1"/><Setter Property="BorderBrush" Value="@amber@"/><Setter Property="Background" Value="@amberwash@"/><Setter Property="Padding" Value="9,2"/><Setter Property="Margin" Value="10,0,0,0"/><Setter Property="VerticalAlignment" Value="Center"/></Style>
  </Window.Resources>
  <Grid Background="@canvas@">
    <Border x:Name="Wave"/>

    <!-- start -->
    <DockPanel x:Name="StartView" Visibility="Collapsed" Margin="36,28,24,24">
      <StackPanel DockPanel.Dock="Top" Orientation="Horizontal" HorizontalAlignment="Left" x:Name="StartLogo">
        <!--mark 32--><TextBlock Text="QuantOS" FontSize="19" FontWeight="SemiBold" VerticalAlignment="Center" Margin="12,0,0,0"/>
        <Border Style="{StaticResource BetaPill}"><TextBlock Text="Beta" FontSize="12" FontWeight="SemiBold" Foreground="@amber@"/></Border>
      </StackPanel>
      <TextBlock x:Name="StartLegal" DockPanel.Dock="Bottom" Style="{StaticResource Note}" FontSize="12" HorizontalAlignment="Left" Margin="2,12,0,0" Text="Free and open source. Not affiliated with Microsoft."/>
      <ScrollViewer VerticalScrollBarVisibility="Auto" Focusable="False"><StackPanel Margin="0,0,12,0">
        <StackPanel x:Name="StartHead" HorizontalAlignment="Left" Margin="0,44,0,28">
          <TextBlock Text="A lighter Windows 11" FontSize="40" FontWeight="Medium" TextWrapping="Wrap" AutomationProperties.HeadingLevel="Level1"/>
          <TextBlock FontSize="15.5" Foreground="@ink2@" TextWrapping="Wrap" Margin="2,8,0,0" Text="Nothing changes until you have seen the list and said yes."/>
        </StackPanel>
        <Border x:Name="StartWarn" Style="{StaticResource Card}" Background="@amberwash@" BorderBrush="@amber@">
          <StackPanel><TextBlock Style="{StaticResource H}" Text="This is a beta. Please don't use it on your main PC"/>
          <TextBlock Style="{StaticResource Note}" Foreground="@ink2@" Text="QuantOS is still being built and can break things. Use a spare PC or a virtual machine, and back up your files first."/></StackPanel>
        </Border>
        <UniformGrid x:Name="StartCards" Columns="3" Margin="0,2,-12,0"/>
      </StackPanel></ScrollViewer>
    </DockPanel>

    <!-- slim: choose, then watch, then the result -->
    <DockPanel x:Name="SlimView" Visibility="Collapsed" Margin="36,28,24,20">
      <StackPanel DockPanel.Dock="Top" x:Name="SlimHead" HorizontalAlignment="Left" Margin="0,0,0,18">
        <StackPanel Orientation="Horizontal" Margin="0,0,0,18"><!--mark 32--><TextBlock Text="QuantOS" FontSize="19" FontWeight="SemiBold" VerticalAlignment="Center" Margin="12,0,0,0"/>
          <Border Style="{StaticResource BetaPill}"><TextBlock Text="Beta" FontSize="12" FontWeight="SemiBold" Foreground="@amber@"/></Border></StackPanel>
        <TextBlock x:Name="SlimTitle" FontSize="36" FontWeight="Medium" TextWrapping="Wrap" AutomationProperties.HeadingLevel="Level1"/>
        <TextBlock x:Name="SlimLede" FontSize="15.5" Foreground="@ink2@" TextWrapping="Wrap" MaxWidth="760" HorizontalAlignment="Left" Margin="2,8,0,0"/>
      </StackPanel>
      <DockPanel x:Name="SlimFoot" DockPanel.Dock="Bottom" Margin="0,12,12,0">
        <StackPanel DockPanel.Dock="Right" Orientation="Horizontal" Margin="16,0,0,0">
          <Button x:Name="SlimCancel" Content="Cancel" IsCancel="True"/>
          <Button x:Name="SlimGo" Style="{StaticResource Accent}" Content="Slim this PC" IsEnabled="False" Margin="0"/>
        </StackPanel>
        <CheckBox x:Name="SlimOk" Margin="4,0"><TextBlock TextWrapping="Wrap" Text="My files are backed up, and I know this is a beta that shouldn't go on a main PC"/></CheckBox>
      </DockPanel>
      <Grid>
        <ScrollViewer x:Name="SlimChoose" VerticalScrollBarVisibility="Auto" Focusable="False"><StackPanel x:Name="SlimList" Margin="0,0,12,0"/></ScrollViewer>
        <StackPanel x:Name="SlimRun" Visibility="Collapsed" Margin="0,0,12,0">
          <Border Style="{StaticResource Card}"><StackPanel>
            <ProgressBar x:Name="SlimBar" Margin="0,4,0,12" AutomationProperties.Name="Progress"/>
            <TextBlock x:Name="SlimNow" FontWeight="Medium" TextWrapping="Wrap" AutomationProperties.LiveSetting="Polite"/>
          </StackPanel></Border>
        </StackPanel>
        <ScrollViewer x:Name="SlimEnd" Visibility="Collapsed" VerticalScrollBarVisibility="Auto" Focusable="False"><StackPanel Margin="0,0,12,0">
          <Border Style="{StaticResource Card}"><StackPanel>
            <TextBlock x:Name="SlimResult" TextWrapping="Wrap" LineHeight="23"/>
            <TextBlock x:Name="SlimProblems" Style="{StaticResource Warn}" Margin="0,12,0,0" Visibility="Collapsed"/>
            <WrapPanel Margin="0,20,0,0"><Button x:Name="SlimRestart" Style="{StaticResource Accent}" Content="Restart&#x2026;"/><Button x:Name="SlimPanel" Content="Open QuantOS Panel"/></WrapPanel>
          </StackPanel></Border>
        </StackPanel></ScrollViewer>
      </Grid>
    </DockPanel>

    <!-- panel -->
    <Grid x:Name="PanelView" Visibility="Collapsed">
      <Grid.ColumnDefinitions><ColumnDefinition x:Name="SideCol" Width="244"/><ColumnDefinition/></Grid.ColumnDefinitions>
      <DockPanel x:Name="Side" Margin="20,24,12,20">
        <StackPanel x:Name="PanelLogo" DockPanel.Dock="Top" Orientation="Horizontal" HorizontalAlignment="Left" Margin="10,0,0,26">
          <!--mark 32--><TextBlock Text="QuantOS" FontSize="19" FontWeight="SemiBold" VerticalAlignment="Center" Margin="12,0,0,0"/>
          <Border Style="{StaticResource BetaPill}"><TextBlock Text="Beta" FontSize="12" FontWeight="SemiBold" Foreground="@amber@"/></Border>
        </StackPanel>
        <TextBlock x:Name="PanelLegal" DockPanel.Dock="Bottom" Style="{StaticResource Note}" FontSize="12" LineHeight="17" HorizontalAlignment="Left" Margin="12,12,6,0" Text="Beta software: not for your main PC."/>
        <ListBox x:Name="Nav" BorderThickness="0" Background="Transparent" Foreground="@ink2@" ScrollViewer.HorizontalScrollBarVisibility="Disabled" AutomationProperties.Name="Pages">
          <ListBox.Template><ControlTemplate TargetType="ListBox"><ScrollViewer Focusable="False" VerticalScrollBarVisibility="Auto"><ItemsPresenter/></ScrollViewer></ControlTemplate></ListBox.Template>
          <ListBox.ItemContainerStyle><Style TargetType="ListBoxItem">
            <Setter Property="FocusVisualStyle" Value="{StaticResource FocusPill}"/><Setter Property="Padding" Value="14,0"/><Setter Property="Margin" Value="4,2"/><Setter Property="MinHeight" Value="38"/><Setter Property="Cursor" Value="Hand"/>
            <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ListBoxItem">
              <Border x:Name="b" CornerRadius="19" Padding="{TemplateBinding Padding}" Background="Transparent"><ContentPresenter VerticalAlignment="Center" Margin="0,6"><ContentPresenter.Resources><Style TargetType="TextBlock"><Setter Property="TextWrapping" Value="Wrap"/></Style></ContentPresenter.Resources></ContentPresenter></Border>
              <ControlTemplate.Triggers>
                <Trigger Property="IsMouseOver" Value="True"><Setter TargetName="b" Property="Background" Value="@sunken@"/></Trigger>
                <Trigger Property="IsSelected" Value="True"><Setter TargetName="b" Property="Background" Value="@ink@"/><Setter Property="Foreground" Value="@on@"/><Setter Property="FontWeight" Value="Medium"/></Trigger>
              </ControlTemplate.Triggers></ControlTemplate></Setter.Value></Setter>
          </Style></ListBox.ItemContainerStyle>
          <ListBoxItem Content="Overview"/><ListBoxItem Content="Privacy"/><ListBoxItem Content="Performance"/><ListBoxItem Content="Desktop"/><ListBoxItem Content="Updates and disk"/><ListBoxItem Content="Protection"/><ListBoxItem Content="Apps"/><ListBoxItem Content="Undo"/>
        </ListBox>
      </DockPanel>
      <DockPanel Grid.Column="1" Margin="20,30,24,20">
        <StackPanel x:Name="PanelHead" DockPanel.Dock="Top" HorizontalAlignment="Left" Margin="0,0,0,20">
          <TextBlock x:Name="PanelTitle" FontSize="36" FontWeight="Medium" TextWrapping="Wrap" AutomationProperties.HeadingLevel="Level1"/>
          <TextBlock x:Name="PanelLede" FontSize="15.5" Foreground="@ink2@" TextWrapping="Wrap" Margin="2,6,0,0"/>
        </StackPanel>
        <Border x:Name="RestartNote" DockPanel.Dock="Bottom" Background="@surface@" BorderBrush="@edge@" BorderThickness="1" CornerRadius="18" Padding="20,10,10,10" Margin="0,10,12,0" Visibility="Collapsed">
          <DockPanel><Button x:Name="RestartBtn" DockPanel.Dock="Right" Content="Restart&#x2026;" Margin="16,0,0,0"/>
          <TextBlock x:Name="RestartText" VerticalAlignment="Center" TextWrapping="Wrap" AutomationProperties.LiveSetting="Polite"/></DockPanel>
        </Border>
        <ScrollViewer x:Name="PanelScroll" VerticalScrollBarVisibility="Auto" Focusable="False"><StackPanel x:Name="PanelBody" Margin="0,0,12,0">
          <StackPanel x:Name="Over">
            <UniformGrid x:Name="Tiles" Columns="3" Margin="0,0,-12,0">
              <Border Style="{StaticResource Card}" Margin="0,0,12,12"><StackPanel><TextBlock Foreground="@ink2@" Text="Memory in use"/><TextBlock x:Name="MemNow" Style="{StaticResource Big}"/><TextBlock x:Name="MemWas" Style="{StaticResource Note}"/></StackPanel></Border>
              <Border Style="{StaticResource Card}" Margin="0,0,12,12"><StackPanel><TextBlock Foreground="@ink2@" Text="Processes"/><TextBlock x:Name="ProcNow" Style="{StaticResource Big}"/><TextBlock x:Name="ProcWas" Style="{StaticResource Note}"/></StackPanel></Border>
              <Border Style="{StaticResource Card}" Margin="0,0,12,12"><StackPanel><TextBlock Foreground="@ink2@" Text="Services running"/><TextBlock x:Name="SvcNow" Style="{StaticResource Big}"/><TextBlock x:Name="SvcWas" Style="{StaticResource Note}"/></StackPanel></Border>
            </UniformGrid>
            <Border Style="{StaticResource Card}"><StackPanel>
              <DockPanel><TextBlock x:Name="GraphMax" DockPanel.Dock="Right" Style="{StaticResource Note}"/><TextBlock Style="{StaticResource H}" Text="Memory, last two minutes"/></DockPanel>
              <Grid x:Name="Graph" Height="110" Margin="0,8,0,0" ClipToBounds="True"><Polygon x:Name="GraphFill" Fill="@ink@" Opacity="0.08"/><Polyline x:Name="GraphLine" Stroke="@ink@" StrokeThickness="2" StrokeLineJoin="Round"/></Grid>
            </StackPanel></Border>
            <Border Style="{StaticResource Card}"><DockPanel><Button x:Name="OverUndo" DockPanel.Dock="Right" VerticalAlignment="Center" Content="Undo everything&#x2026;" Margin="16,0,0,0"/>
              <StackPanel VerticalAlignment="Center"><TextBlock x:Name="OverCount" Style="{StaticResource H}"/><TextBlock x:Name="OverSince" Style="{StaticResource Note}"/></StackPanel></DockPanel></Border>
          </StackPanel>
          <StackPanel x:Name="PgPrivacy"/><StackPanel x:Name="PgPerformance"/><StackPanel x:Name="PgDesktop"/><StackPanel x:Name="PgUpdates"/><StackPanel x:Name="PgProtection"/><StackPanel x:Name="PgApps"/>
          <StackPanel x:Name="PgUndo">
            <Border Style="{StaticResource Card}"><StackPanel>
              <TextBlock x:Name="UndoWhat" TextWrapping="Wrap" LineHeight="23"/>
              <ProgressBar x:Name="UndoBar" Margin="0,18,0,0" Visibility="Collapsed" AutomationProperties.Name="Progress"/>
              <TextBlock x:Name="UndoNow" Style="{StaticResource Note}" FontSize="14" Margin="0,10,0,0" Visibility="Collapsed" AutomationProperties.LiveSetting="Polite"/>
              <TextBlock x:Name="UndoProblems" Style="{StaticResource Warn}" Margin="0,12,0,0" Visibility="Collapsed"/>
              <WrapPanel Margin="0,20,0,0"><Button x:Name="UndoGo" Style="{StaticResource Accent}" Content="Undo everything"/></WrapPanel>
            </StackPanel></Border>
            <Border x:Name="UndoAppsCard" Style="{StaticResource Card}" Padding="24,14"><StackPanel x:Name="UndoApps"/></Border>
          </StackPanel>
        </StackPanel></ScrollViewer>
      </DockPanel>
    </Grid>
  </Grid>
</Window>
'@
[QuantOSUi.Sys]::OwnTaskbarButton('QuantOS.App')   # our icon in the taskbar, not PowerShell's
$win = New-UiWindow $xaml
$win.Height = [Math]::Min($win.Height, [Windows.SystemParameters]::WorkArea.Height); $win.Width = [Math]::Min($win.Width, [Windows.SystemParameters]::WorkArea.Width)
$ui = @{}
[regex]::Matches($xaml, 'x:Name="(\w+)"') | ForEach-Object { $n = $_.Groups[1].Value; $c = $win.FindName($n); if ($c) { $ui[$n] = $c } }
foreach ($n in 'StartLogo', 'StartHead', 'StartWarn', 'StartCards', 'StartLegal', 'SlimHead', 'SlimFoot', 'SlimList', 'SlimRun', 'PanelLogo', 'PanelLegal', 'Nav', 'PanelHead', 'PanelBody', 'RestartNote') { $win.Tag.Quiet.Add($ui[$n]) }
function Show-If($c, [bool]$on) { $c.Visibility = if ($on) { 'Visible' } else { 'Collapsed' } }
function New-Text($text, $size, $colour, $weight, $margin) {
  New-Object Windows.Controls.TextBlock -Property @{ Text = $text; FontSize = (Get-UiSize $size); Foreground = (Get-UiBrush $colour); FontWeight = $weight; Margin = $margin; TextWrapping = 'Wrap' }
}
function New-Card($child, $pad = '24,4') { New-Object Windows.Controls.Border -Property @{ Style = $win.FindResource('Card'); Padding = $pad; Child = $child } }
function New-Line { New-Object Windows.Controls.Border -Property @{ Height = 1; Background = (Get-UiBrush 'line') } }
function New-Button($text, [bool]$accent) { $b = New-Object Windows.Controls.Button -Property @{ Content = $text; Margin = '0'; HorizontalAlignment = 'Left' }; if ($accent) { $b.Style = $win.FindResource('Accent') }; $b }
function Open-Store($family) { Start-Process explorer.exe "ms-windows-store://pdp/?PFN=$family" }
function Ask-Restart { if (Show-UiQuestion $win 'Restart now?' 'All open apps will close. Save your work first.' 'Restart' 'Not now') { & "$env:windir\System32\shutdown.exe" /r /t 2 } }

# ---------- work happens on a second thread, one job at a time, so the window never freezes ----------
$sync = [hashtable]::Synchronized(@{ Done = 0; Total = 1; Text = '' })
$script:jobs = New-Object System.Collections.Generic.Queue[object]; $script:job = $null; $script:rs = $null
$pump = New-Object Windows.Threading.DispatcherTimer -Property @{ Interval = [TimeSpan]::FromMilliseconds(60) }
function Open-Worker {
  $script:rs = [runspacefactory]::CreateRunspace(); $script:rs.ApartmentState = 'STA'; $script:rs.Open()
  foreach ($v in @{ QuantUser = $QuantUser; EngineDir = $EngineDir; sync = $sync }.GetEnumerator()) { $script:rs.SessionStateProxy.SetVariable($v.Key, $v.Value) }
  $p = [powershell]::Create(); $p.Runspace = $script:rs
  # the engine reads results of sc.exe and friends itself, so one failing command must not stop it
  [void]$p.AddScript('param($f) $ErrorActionPreference = "Continue"; $ProgressPreference = "SilentlyContinue"; . $f; $Report = { param($d, $t, $x) $sync.Done = $d; $sync.Total = $t; $sync.Text = $x }').AddArgument((Join-Path $here 'engine.ps1'))
  [void]$p.Invoke(); $p.Dispose()
}
# $code runs on the worker with $arg as its parameters; $then runs in the window with (result, error, $state)
function Start-Work([string]$code, [hashtable]$arg, [scriptblock]$then, $state) {
  $script:jobs.Enqueue(@{ Code = $code; Arg = $arg; Then = $then; State = $state }); $pump.Start(); $win.Tag.SetBoost(0.8)
}
$script:onTick = $null
$pump.Add_Tick({
  if ($script:onTick) { & $script:onTick }
  if ($script:job) {
    if (-not $script:job.Handle.IsCompleted) { return }
    $j = $script:job; $script:job = $null; $out = $null; $err = $null
    try { $out = $j.Ps.EndInvoke($j.Handle) } catch { $err = $_.Exception.GetBaseException().Message }
    $j.Ps.Dispose()
    & $j.Then $out $err $j.State
  }
  if ($script:jobs.Count) {
    if (-not $script:rs) { Open-Worker }
    $j = $script:jobs.Dequeue(); $j.Ps = [powershell]::Create(); $j.Ps.Runspace = $script:rs
    [void]$j.Ps.AddScript($j.Code); foreach ($k in $j.Arg.Keys) { [void]$j.Ps.AddParameter($k, $j.Arg[$k]) }
    $j.Handle = $j.Ps.BeginInvoke(); $script:job = $j
  } elseif (-not $script:job) { $pump.Stop(); $win.Tag.SetBoost(0) }
})
$win.Add_Closing({
  if ($script:job -or $script:jobs.Count) {
    $_.Cancel = $true   # stopping halfway would leave a setting half changed
    [void](Show-UiQuestion $win 'Still working' 'QuantOS is in the middle of a change. Close it when that has finished.' 'OK' 'Wait')
  }
})

# ---------- start ----------
function Start-Elevated([string]$mode) {
  $exe = @($env:QUANTOS_EXE, (Join-Path $here 'QuantOSPanel.exe')) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
  if (-not $exe) { throw 'QuantOS-Beta.exe was not found' }
  try { Start-Process $exe "--$mode" -Verb RunAs -ErrorAction Stop; $win.Close() } catch {}   # "No" at the Windows prompt: stay here
}
function Show-Start {
  $ui.StartCards.Children.Clear()
  $slim = @('Slim this PC', 'Removes the apps you choose and turns off ads, tracking and background services. Makes a restore point first.', "See what changes$dots", { Start-Elevated 'slim' }, $true)
  $cards = @(
    if ($script:slimmed) { , @('QuantOS Panel', 'Live numbers, a switch for every setting QuantOS can change, and undo for all of it.', 'Open the Panel', { Start-Elevated 'panel' }, $true) } else { , $slim }
    , @('Try the file manager', 'Copies folders full of small files much faster than File Explorer. It opens once and installs nothing.', 'Try it', { Start-Process (Join-Path $tools 'quantos.exe') "--open `"$env:USERPROFILE`"" }, $false)
    , @('Make a slim ISO', 'For a clean install: turns the Windows 11 ISO you downloaded from Microsoft into a lighter one. Changes nothing on this PC.', "Open the builder$dots", { Start-Elevated 'builder' }, $false)
  )
  foreach ($c in $cards) {
    $d = New-Object Windows.Controls.DockPanel
    $b = New-Button $c[2] $c[4]; $b.Margin = '0,18,0,0'; $b.Add_Click($c[3]); [Windows.Controls.DockPanel]::SetDock($b, 'Bottom')
    $h = New-Text $c[0] 18 'ink' 'SemiBold' '0,0,0,6'; [Windows.Controls.DockPanel]::SetDock($h, 'Top')
    $t = New-Text $c[1] 13 'muted' 'Normal' '0'; $t.LineHeight = Get-UiSize 19
    foreach ($x in $b, $h, $t) { [void]$d.Children.Add($x) }
    $card = New-Card $d '24,20'; $card.Margin = '0,0,12,12'; [void]$ui.StartCards.Children.Add($card)
  }
}

# ---------- slim ----------
$script:appBoxes = @{}; $script:setBoxes = @{}
$groupNames = [ordered]@{ Privacy = 'Privacy'; Performance = 'Performance'; Desktop = 'Desktop'; Updates = 'Updates and disk'; Protection = 'Protection' }
# For settings that need a clear yes. True means go ahead.
function Confirm-Tweak($t) {
  if ($t.Id -ne 'NoDefender') { return $true }
  if ((Get-Defender).Tamper) {
    if (Show-UiQuestion $win 'Turn off Tamper Protection first' "Windows lets only you do this, not an app.`n`nIn Windows Security, under Virus & threat protection settings, turn Tamper Protection off. Then come back and flip this switch again." 'Open Windows Security' 'Cancel') { Start-Process explorer.exe 'windowsdefender://threatsettings' }
    return $false
  }
  Show-UiQuestion $win 'Turn off virus protection?' "Nothing will check your files, downloads and apps for viruses. Only do this on a test PC, never on one with passwords or files you care about.`n`nYou can turn it back on here at any time." 'Turn it off' 'Keep it on'
}
function Build-Slim {
  $ui.SlimTitle.Text = 'Choose what changes'
  $ui.SlimLede.Text = 'Ticked items are our suggestion. Your files and your other apps stay as they are.'
  $s = New-Object Windows.Controls.StackPanel
  [void]$s.Children.Add((New-Text 'Apps to remove' 16 'ink' 'SemiBold' '0,0,0,4'))
  [void]$s.Children.Add((New-Text "For every account on this PC, with the data they keep here. You can get them back from the Microsoft Store, without that data. Apps you've opened before are not ticked." 13 'muted' 'Normal' '0,0,0,10'))
  $g = New-Object Windows.Controls.Primitives.UniformGrid -Property @{ Columns = $(if ($script:uiText -gt 1.4) { 1 } else { 3 }) }
  $script:slimGrid = $g
  foreach ($a in @(Get-PresentApps)) {
    $cb = New-Object Windows.Controls.CheckBox -Property @{ IsChecked = $a.Default; Content = (New-Text $(if ($a.Used) { "$($a.Name) (you've used it)" } else { $a.Name }) 14.5 'ink' 'Normal' '0') }
    $script:appBoxes[$a.Id] = $cb; [void]$g.Children.Add($cb)
  }
  if ($g.Children.Count) { [void]$s.Children.Add($g) } else { [void]$s.Children.Add((New-Text 'None of the apps QuantOS removes are on this PC.' 14.5 'ink2' 'Normal' '0,4,0,4')) }
  [void]$ui.SlimList.Children.Add((New-Card $s '24,18'))
  foreach ($grp in $groupNames.Keys) {
    $s = New-Object Windows.Controls.StackPanel
    [void]$s.Children.Add((New-Text $groupNames[$grp] 16 'ink' 'SemiBold' '0,0,0,4'))
    foreach ($t in $Tweaks | Where-Object { $_.Group -eq $grp }) {
      $st = Get-TweakState $t; if ($st -eq 'none') { continue }
      $txt = New-Object Windows.Controls.StackPanel
      [void]$txt.Children.Add((New-Text $t.Name 14.5 'ink' 'Medium' '0'))
      [void]$txt.Children.Add((New-Text $(if ($st -eq 'on') { 'Already set on this PC.' } else { $t.Info }) 13 'muted' 'Normal' '0,3,0,0'))
      $cb = New-Object Windows.Controls.CheckBox -Property @{ Content = $txt; Style = $win.FindResource('Switch'); IsChecked = ($st -eq 'on' -or $t.Default); IsEnabled = ($st -ne 'on') }
      [Windows.Automation.AutomationProperties]::SetName($cb, $t.Name)
      if ($st -ne 'on') { $script:setBoxes[$t.Id] = $cb }
      if ($t.Ask) { $cb.Tag = $t; $cb.Add_Checked({ if (-not (Confirm-Tweak $this.Tag)) { $this.IsChecked = $false } }) }
      if ($s.Children.Count -gt 1) { [void]$s.Children.Add((New-Line)) }
      [void]$s.Children.Add($cb)
    }
    if ($s.Children.Count -gt 1) { [void]$ui.SlimList.Children.Add((New-Card $s '24,18,24,10')) }
  }
  $why = Get-Blocker
  if ($why) { $ui.SlimTitle.Text = "QuantOS can't slim this PC"; $ui.SlimLede.Text = $why; $ui.SlimOk.IsEnabled = $false }
}
function Start-Slim([bool]$skipRestore) {
  Show-If $ui.SlimChoose $false; Show-If $ui.SlimFoot $false; Show-If $ui.SlimRun $true
  $ui.SlimTitle.Text = 'Slimming this PC'; $ui.SlimLede.Text = 'This takes a few minutes. Keep the PC on.'
  $a = @($script:appBoxes.Keys | Where-Object { $script:appBoxes[$_].IsChecked }); $i = @($Tweaks | ForEach-Object { $_.Id } | Where-Object { $script:setBoxes[$_] -and $script:setBoxes[$_].IsChecked })
  $sync.Done = 0; $sync.Total = $a.Count + $i.Count + 1; $sync.Text = "Getting ready$dots"
  $script:onTick = { $ui.SlimBar.Maximum = [Math]::Max(1, $sync.Total); $ui.SlimBar.Value = $sync.Done; $ui.SlimNow.Text = $sync.Text }
  Start-Work 'param($a, $i, $v, $skip) Invoke-Slim $a $i $v $skip $Report' @{ a = [string[]]$a; i = [string[]]$i; v = $Version; skip = $skipRestore } {
    param($out, $err, $s)
    $script:onTick = $null; $r = if ($out) { $out[$out.Count - 1] }
    if ($r -and $r.Restore) {
      $go = Show-UiQuestion $win 'No restore point' "Windows could not make a restore point: $($r.Restore)`n`nNothing has changed yet. QuantOS can still undo its own settings without one." 'Go on without it' 'Stop'
      if ($go) { Start-Slim $true } else { $win.Close() }
      return
    }
    $script:slimmed = Test-Path $BackupFile
    Show-If $ui.SlimRun $false; Show-If $ui.SlimEnd $true
    if ($err) { $ui.SlimTitle.Text = 'QuantOS stopped early'; $ui.SlimLede.Text = 'What was done so far can be undone from the Panel.'; $bad = @($err) }
    else { $ui.SlimTitle.Text = 'Done. Restart to finish'; $ui.SlimLede.Text = 'Most of the memory savings appear after a restart.'; $bad = @($r.Problems) }
    $ui.SlimResult.Text = "$(if (-not $err) { "Removed $($s.Apps) app$(if ($s.Apps -ne 1) { 's' }) and changed $($s.Sets) setting$(if ($s.Sets -ne 1) { 's' }). " })QuantOS Panel (beta) is now in Start: switch anything on or off there, or undo everything."
    foreach ($i in $s.Ids) { $n = (Get-Tweak $i).Needs; if ($n) { $script:needs[$i] = $n } }; Update-Restart
    if ($bad.Count) { $ui.SlimProblems.Text = "These didn't work:`n" + (($bad | Select-Object -First 12) -join "`n"); Show-If $ui.SlimProblems $true }
    $win.Tag.Refresh(); [void]$ui.SlimRestart.Focus()
  } @{ Apps = $a.Count; Sets = $i.Count; Ids = $i }
}

# ---------- panel ----------
$script:rows = New-Object System.Collections.Generic.List[object]
$script:needs = @{}
$heads = @(
  @('Overview', 'How this PC is doing right now.'), @('Privacy', 'What Windows collects, and what it shows you.'),
  @('Performance', 'What runs when you are not using it.'), @('Desktop', 'How Windows looks and opens things.'),
  @('Updates and disk', 'The recommended choice is the safe one: leave updates automatic.'), @('Protection', 'The recommended choice is the safe one: leave this off.'), @('Apps', 'Remove built-in apps, or get them back.'),
  @('Undo', 'Put this PC back to how it was before QuantOS.'))
$pgs = 'Over', 'PgPrivacy', 'PgPerformance', 'PgDesktop', 'PgUpdates', 'PgProtection', 'PgApps', 'PgUndo'
function Set-Msg($m, [string]$text, [string]$colour) { $m.Text = $text; $m.Foreground = Get-UiBrush $colour; Show-If $m ([bool]$text) }
function Update-Restart {
  $n = @($script:needs.Values)
  Show-If $ui.RestartNote ([bool]$n.Count)
  $ui.RestartText.Text = if ($n -contains 'restart') { 'Some changes finish after a restart.' } else { 'Some changes finish when you sign out or restart.' }
}
function Update-Count {
  $on = @($script:rows | Where-Object { $_.State -eq 'on' }).Count
  $ui.OverCount.Text = "$on of $($script:rows.Count) settings on"
}
function Set-Box($r, [bool]$on) { $r.Quiet = $true; $r.Box.IsChecked = $on; $r.Quiet = $false }   # shows a state without acting on it
function Set-RowState($r, $state) {
  $r.State = $state; Set-Box $r ($state -eq 'on')
  if ($state -eq 'part') { Set-Msg $r.Msg $(if ($r.T.Part) { $r.T.Part } else { 'Partly on. Switch it on to set all of it.' }) 'muted' } else { Set-Msg $r.Msg '' 'muted' }
}
function New-TweakRow($t) {
  $txt = New-Object Windows.Controls.StackPanel; $m = New-Text '' 13 'muted' 'Medium' '0,6,0,0'
  [Windows.Automation.AutomationProperties]::SetLiveSetting($m, 'Polite')
  foreach ($x in (New-Text $t.Name 14.5 'ink' 'Medium' '0'), (New-Text $t.Info 13 'muted' 'Normal' '0,3,0,0'), $m) { [void]$txt.Children.Add($x) }
  $cb = New-Object Windows.Controls.CheckBox -Property @{ Content = $txt; Style = $win.FindResource('Switch'); MinHeight = 60 }
  [Windows.Automation.AutomationProperties]::SetName($cb, $t.Name); [Windows.Automation.AutomationProperties]::SetHelpText($cb, $t.Info)
  $r = @{ T = $t; Box = $cb; Msg = $m; State = ''; Quiet = $false; Busy = $false }; $cb.Tag = $r
  # not Click: screen readers flip the switch without one
  $flip = {
    $r = $this.Tag; $on = [bool]$this.IsChecked
    if ($r.Quiet) { return }
    if ($r.Busy) { Set-Box $r (-not $on); return }   # one change at a time for each setting
    if ($on -and $r.T.Ask -and -not (Confirm-Tweak $r.T)) { Set-Box $r $false; return }
    $r.Busy = $true
    Set-Msg $r.Msg $(if ($r.T.Slow) { "Working on it$dots You can keep using the Panel." } else { "Applying$dots" }) 'muted'
    Start-Work 'param($id, $on) $t = Get-Tweak $id; $bad = @(Set-Tweak $t $on); @{ Bad = $bad; State = (Get-TweakState $t) }' @{ id = $r.T.Id; on = $on } {
      param($out, $err, $s)
      $r = $s.Row; $r.Busy = $false; $res = if ($out) { $out[$out.Count - 1] }
      if ($res) { Set-RowState $r $res.State } else { Set-Box $r (-not $s.On) }
      $bad = @(if ($err) { $err } elseif ($res) { $res.Bad })
      if ($bad.Count) { Set-Msg $r.Msg "Windows didn't allow all of this: $($bad[0])" 'amber' }
      elseif (-not $s.On -and $r.T.After) { Set-Msg $r.Msg $r.T.After 'muted' }
      if ($r.T.Needs) { if ($script:needs.ContainsKey($r.T.Id)) { $script:needs.Remove($r.T.Id) } else { $script:needs[$r.T.Id] = $r.T.Needs }; Update-Restart }
      $script:slimmed = Test-Path $BackupFile; Update-Count; Update-Undo
    } @{ Row = $r; On = $on }
  }
  $cb.Add_Checked($flip); $cb.Add_Unchecked($flip)
  $r
}
function New-AppRow($name, $note, $btn, $click, $tag) {
  $d = New-Object Windows.Controls.DockPanel -Property @{ Margin = '0,10' }
  $b = New-Button $btn $false; $b.Tag = $tag; $b.Margin = '16,0,0,0'; $b.Add_Click($click); [Windows.Controls.DockPanel]::SetDock($b, 'Right')
  [Windows.Automation.AutomationProperties]::SetName($b, "${btn}: $name")
  $s = New-Object Windows.Controls.StackPanel -Property @{ VerticalAlignment = 'Center' }
  [void]$s.Children.Add((New-Text $name 14.5 'ink' 'Medium' '0')); if ($note) { [void]$s.Children.Add((New-Text $note 13 'muted' 'Normal' '0,2,0,0')) }
  [void]$d.Children.Add($b); [void]$d.Children.Add($s); $d
}
function Add-List($host_, $title, $items) {
  $s = New-Object Windows.Controls.StackPanel; [void]$s.Children.Add((New-Text $title 16 'ink' 'SemiBold' '0,4,0,4'))
  $first = $true; foreach ($i in $items) { if (-not $first) { [void]$s.Children.Add((New-Line)) }; $first = $false; [void]$s.Children.Add($i) }
  [void]$host_.Children.Add((New-Card $s '24,14'))
}
$getBack = { Open-Store $this.Tag }
$removeApp = {
  $a = $this.Tag
  if (-not (Show-UiQuestion $win "Remove $($a.Name)?" "It goes for every account on this PC, with the data it keeps here. You can get the app back from the Microsoft Store, but not that data." 'Remove' 'Keep it')) { return }
  $this.IsEnabled = $false; $this.Content = "Removing$dots"
  Start-Work 'param($id) ,@(Remove-App $id)' @{ id = $a.Id } { param($out, $err, $a) Update-Apps; $x = @($out | ForEach-Object { $_ }) + @($err) | Where-Object { $_ }; if ($x) { [void](Show-UiQuestion $win "$($a.Name) is still here" "$($x[0]) Windows may need it, or it may be open." 'OK' 'Close') } } $a
}
function Update-Apps {
  $ui.PgApps.Children.Clear()
  $have = @(Get-PresentApps); $gone = if (Test-Path $BackupFile) { @((Read-Backup).Apps.GetEnumerator() | Where-Object { $_.Key -notin $have.Id } | ForEach-Object Value | Sort-Object { $_.Name }) } else { @() }
  if ($gone.Count) { Add-List $ui.PgApps 'Removed by QuantOS' @($gone | ForEach-Object { New-AppRow $_.Name '' 'Get it back' $getBack $_.Family }) }
  if ($have.Count) { Add-List $ui.PgApps 'On this PC' @($have | Sort-Object { $_.Name } | ForEach-Object { New-AppRow $_.Name $(if ($_.Used) { "You've used this app." } else { '' }) 'Remove' $removeApp $_ }) }
  Update-Undo
}
function Update-Undo {
  if ($script:undone) { return }
  $b = if (Test-Path $BackupFile) { Read-Backup }
  $n = if ($b) { @(Get-Changed).Count } else { 0 }
  $ui.UndoGo.IsEnabled = [bool]$b
  $ui.UndoWhat.Text = if ($b) { "QuantOS has changed $n setting$(if ($n -ne 1) { 's' }) here. Undo puts each one back to the value it had before, unless you have changed it yourself since, and takes QuantOS off this PC.`n`nRemoved apps don't come back by themselves: get the ones you miss from the Microsoft Store." } else { 'Nothing to undo: QuantOS has not changed this PC.' }
  $ui.UndoApps.Children.Clear(); $apps = if ($b) { @($b.Apps.Values | Sort-Object { $_.Name }) } else { @() }
  Show-If $ui.UndoAppsCard ([bool]$apps.Count)
  if ($apps.Count) {
    [void]$ui.UndoApps.Children.Add((New-Text 'Removed apps' 16 'ink' 'SemiBold' '0,4,0,4'))
    $first = $true; foreach ($a in $apps) { if (-not $first) { [void]$ui.UndoApps.Children.Add((New-Line)) }; $first = $false; [void]$ui.UndoApps.Children.Add((New-AppRow $a.Name '' 'Get it back' $getBack $a.Family)) }
  }
  Show-If $ui.OverUndo ([bool]$b)
  $ui.OverSince.Text = if ($b) { "On this PC since $(([datetime]$b.Created).ToString('d MMMM yyyy')). Every change can be undone." } else { 'QuantOS has not changed this PC yet.' }
}
$script:undone = $false
$ui.UndoGo.Add_Click({
  if ($script:undone) {   # a longer wait: closing this window is what removes the files
    if (Show-UiQuestion $win 'Restart now?' 'All open apps will close. Save your work first.' 'Restart' 'Not now') { & "$env:windir\System32\shutdown.exe" /r /t 10; $win.Close() }
    return
  }
  if (-not (Show-UiQuestion $win 'Undo everything?' 'Your settings go back to how they were before QuantOS, and QuantOS Panel leaves this PC.' 'Undo everything' 'Cancel')) { return }
  $ui.UndoGo.IsEnabled = $false; $ui.Nav.IsEnabled = $false; foreach ($c in $ui.UndoBar, $ui.UndoNow) { Show-If $c $true }; Show-If $ui.UndoProblems $false
  $sync.Done = 0; $sync.Text = ''
  $script:onTick = { $ui.UndoBar.Maximum = [Math]::Max(1, $sync.Total); $ui.UndoBar.Value = $sync.Done; $ui.UndoNow.Text = $sync.Text }
  Start-Work 'Invoke-Undo $Report' @{} {
    param($out, $err, $s)
    $script:onTick = $null; Show-If $ui.UndoBar $false; Show-If $ui.UndoNow $false; $ui.UndoGo.IsEnabled = $true
    $bad = @(if ($err) { $err } elseif ($out) { $out[$out.Count - 1].Problems })
    if ($bad.Count) {
      $ui.Nav.IsEnabled = $true; $ui.UndoProblems.Text = "Some of it could not be put back. Restart and try again:`n" + (($bad | Select-Object -First 12) -join "`n"); Show-If $ui.UndoProblems $true
      foreach ($r in $script:rows) { Set-RowState $r (Get-TweakState $r.T) }; return
    }
    $script:undone = $true; $script:exitCode = 77
    $ui.PanelTitle.Text = 'Everything is back'; $ui.PanelLede.Text = 'Restart to finish.'
    $ui.UndoWhat.Text = 'Your settings are what they were before QuantOS. Its files go away when you close this window or restart.' + $(if ($out) { $out[$out.Count - 1].After | ForEach-Object { "`n`n$_" } }); $ui.UndoGo.Content = "Restart$dots"
    Show-If $ui.RestartNote $false; $win.Tag.Refresh()
  }
})

# live numbers
$script:mem = New-Object System.Collections.Generic.List[double]
$live = New-Object Windows.Threading.DispatcherTimer -Property @{ Interval = [TimeSpan]::FromSeconds(2) }
function Update-Live {
  if (-not $ui.Over.IsVisible -and -not $Snapshot) { return }
  $s = Get-Stats
  $inv = [Globalization.CultureInfo]::CurrentCulture
  $ui.MemNow.Text = $s.UsedGB.ToString('0.00', $inv) + ' GB'; $ui.ProcNow.Text = "$($s.Processes)"; $ui.SvcNow.Text = "$($s.Services)"
  $script:mem.Add($s.UsedGB); while ($script:mem.Count -gt 61) { $script:mem.RemoveAt(0) }
  $ui.GraphMax.Text = "of $($s.TotalGB.ToString('0.#', $inv)) GB"
  $w = $ui.Graph.ActualWidth; $h = $ui.Graph.ActualHeight
  if ($w -gt 0 -and $script:mem.Count -gt 1) {
    $pts = New-Object Windows.Media.PointCollection; $x0 = 61 - $script:mem.Count
    for ($i = 0; $i -lt $script:mem.Count; $i++) { $pts.Add((New-Object Windows.Point (($x0 + $i) * $w / 60), ($h - 2 - ($h - 4) * $script:mem[$i] / $s.TotalGB))) }
    $ui.GraphLine.Points = $pts; $f = $pts.Clone(); $f.Add((New-Object Windows.Point $w, $h)); $f.Add((New-Object Windows.Point ($x0 * $w / 60), $h)); $ui.GraphFill.Points = $f
  }
}
$live.Add_Tick({ Update-Live })
function Build-Panel {
  $win.Title = 'QuantOS Panel (beta)'
  foreach ($grp in $groupNames.Keys) {
    $s = New-Object Windows.Controls.StackPanel
    foreach ($t in $Tweaks | Where-Object { $_.Group -eq $grp }) {
      $st = Get-TweakState $t; if ($st -eq 'none') { continue }
      $r = New-TweakRow $t; Set-RowState $r $st; $script:rows.Add($r)
      if ($s.Children.Count) { [void]$s.Children.Add((New-Line)) }; [void]$s.Children.Add($r.Box)
    }
    if (-not $s.Children.Count) { [void]$s.Children.Add((New-Text $(if ($grp -eq 'Protection') { "Microsoft Defender isn't on this PC, so there is nothing to switch." } else { 'Nothing here applies to this PC.' }) 14.5 'ink2' 'Normal' '0,14')) }
    [void]$ui["Pg$grp"].Children.Add((New-Card $s '24,6'))
  }
  $b = if (Test-Path $BackupFile) { Read-Backup }
  if ($b -and $b.Before) { $ui.MemWas.Text = "$($b.Before.UsedGB) GB just before QuantOS"; $ui.ProcWas.Text = "$($b.Before.Processes) just before QuantOS"; $ui.SvcWas.Text = "$($b.Before.Services) just before QuantOS" }
  Update-Count; Update-Apps
}
function Show-PanelPage([int]$i) {
  for ($k = 0; $k -lt $pgs.Count; $k++) { Show-If $ui[$pgs[$k]] ($k -eq $i) }
  $ui.PanelTitle.Text = $heads[$i][0]; $ui.PanelLede.Text = $heads[$i][1]; $ui.PanelScroll.ScrollToTop()
  if ($i -eq 0) { Update-Live }
  $win.Tag.Refresh()
}
function Show-View([string]$v) {
  Show-If $ui.StartView ($v -eq 'start'); Show-If $ui.SlimView ($v -eq 'slim'); Show-If $ui.PanelView ($v -eq 'panel' -or $v -eq 'undo')
  if ($v -eq 'start') { Show-Start }
  elseif ($v -eq 'slim') { Build-Slim }
  else { if (-not $script:rows.Count) { Build-Panel }; $ui.Nav.SelectedIndex = if ($v -eq 'undo') { $pgs.Count - 1 } else { 0 }; $live.Start() }
  $win.Tag.Refresh()
}
$ui.Nav.Add_SelectionChanged({ if ($ui.Nav.SelectedIndex -ge 0) { Show-PanelPage $ui.Nav.SelectedIndex } })
$ui.OverUndo.Add_Click({ $ui.Nav.SelectedIndex = $pgs.Count - 1 })
$ui.RestartBtn.Add_Click({ Ask-Restart }); $ui.SlimRestart.Add_Click({ Ask-Restart })
$ui.SlimPanel.Add_Click({ $ui.SlimList.Children.Clear(); Show-View 'panel' })
$ui.SlimOk.Add_Checked({ $ui.SlimGo.IsEnabled = $true }); $ui.SlimOk.Add_Unchecked({ $ui.SlimGo.IsEnabled = $false })
$ui.SlimCancel.Add_Click({ $win.Close() })
$ui.SlimGo.Add_Click({ Start-Slim $false })
# narrow window or large text: cards stack and the page list makes room
$win.Add_SizeChanged({
  $k = [Math]::Min($script:uiText, 1.6); $w = $win.ActualWidth
  $ui.StartCards.Columns = if ($w -lt 820 * $k) { 1 } else { 3 }
  $ui.Tiles.Columns = if ($w -lt 900 * $k) { 1 } else { 3 }
  if ($script:slimGrid) { $script:slimGrid.Columns = if ($w -lt 620 * $k) { 1 } elseif ($w -lt 960 * $k) { 2 } else { 3 } }
  $sideW = 244.0 * [Math]::Min($script:uiText, 1.5); if ($w -lt $sideW + 420) { $sideW = 0.7 * $sideW }
  $ui.SideCol.Width = New-Object Windows.GridLength $sideW
  $win.Tag.Refresh()
})

if ($Snapshot) {
  $win.WindowStartupLocation = 'Manual'; $win.Left = -5000; $win.Top = 0; $win.ShowInTaskbar = $false; $win.ShowActivated = $false
  function Save-Shot($name) {
    $win.UpdateLayout(); $win.Dispatcher.Invoke([action] {}, 'ApplicationIdle')
    $bmp = New-Object Windows.Media.Imaging.RenderTargetBitmap ([int]$win.Content.ActualWidth), ([int]$win.Content.ActualHeight), 96, 96, ([Windows.Media.PixelFormats]::Pbgra32); $bmp.Render($win.Content)
    $enc = New-Object Windows.Media.Imaging.PngBitmapEncoder; $enc.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bmp)); $fs = [IO.File]::Create((Join-Path $Snapshot "$name.png")); $enc.Save($fs); $fs.Close()
  }
  $win.Add_ContentRendered({
    try {
      Show-View 'start'; Save-Shot '1-start'
      Show-View 'slim'; Save-Shot '2-slim'
      Show-View 'panel'; 1..40 | ForEach-Object { $script:mem.Add(3 + [Math]::Sin($_ / 4) / 3) }; $win.UpdateLayout(); Update-Live; Save-Shot '3-overview'
      foreach ($k in 1..($pgs.Count - 1)) { $ui.Nav.SelectedIndex = $k; Save-Shot "$($k + 3)-$($pgs[$k])" }
    } catch { [Console]::Error.WriteLine("$_ $($_.ScriptStackTrace)") }
    $live.Stop(); $win.Close()
  })
  [void]$win.ShowDialog(); exit 0
}
if ($Page -eq 'start') { Show-View 'start' }
else {
  Show-If $ui.SlimView $true; Show-If $ui.SlimFoot $false
  $ui.SlimTitle.Text = "Looking at this PC$dots"; $ui.SlimLede.Text = 'Checking which apps and settings it has. Nothing changes yet.'
  $script:opened = $false
  $win.Add_ContentRendered({
    if ($script:opened) { return }; $script:opened = $true
    $win.Cursor = [Windows.Input.Cursors]::Wait; $win.Dispatcher.Invoke([action] {}, 'ApplicationIdle')
    Show-View $Page; Show-If $ui.SlimFoot ($Page -eq 'slim'); $win.Cursor = $null
  })
}
[void]$win.ShowDialog()
$live.Stop(); if ($script:rs) { $script:rs.Close() }
exit $script:exitCode
