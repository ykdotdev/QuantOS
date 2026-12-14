# QuantOS-Builder.ps1 - the builder window. Start it with Build.cmd (it needs administrator rights).
# Choose an ISO and what to change, then Build: it saves your choices to a settings file and runs
# build.ps1 with it, showing the progress here.
param([switch]$NoElevationCheck, [string]$Snapshot)   # -Snapshot <folder>: save each page as PNG and exit (for docs/tests)
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase, System.Windows.Forms

function Show-Error($msg) { [System.Windows.MessageBox]::Show($msg, 'QuantOS Builder', 'OK', 'Error') | Out-Null }

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin -and -not $NoElevationCheck) { Show-Error 'Please start QuantOS Builder from QuantOS-Beta.exe or with Build.cmd: it needs administrator rights.'; exit 1 }

try { . (Join-Path $here 'tools\ui\theme.ps1') } catch { Show-Error "Could not load the window style (tools\ui):`n$_"; exit 1 }
[QuantOSUi.Sys]::OwnTaskbarButton('QuantOS.Builder')   # our icon in the taskbar, not PowerShell's
$catalog = Import-PowerShellDataFile (Join-Path $here 'catalog.psd1')
$oscdimg = @(
  "${env:ProgramFiles(x86)}\Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\amd64\Oscdimg\oscdimg.exe",
  "${env:ProgramFiles}\Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\amd64\Oscdimg\oscdimg.exe",
  (Join-Path $here 'oscdimg.exe')) | Where-Object { Test-Path $_ } | Select-Object -First 1
$haveExe = [bool](@((Join-Path $here 'quantos.exe'), (Join-Path $here 'filemanager\target\release\quantos.exe')) | Where-Object { Test-Path $_ })

$xaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="QuantOS Builder (beta)" Width="1080" Height="780" MinWidth="880" MinHeight="580"
        WindowStartupLocation="CenterScreen" Background="@canvas@" Foreground="@ink@" FontFamily="@font@" FontSize="14.5" UseLayoutRounding="True">
  <Window.Resources>
<!--styles-->
  </Window.Resources>
  <Grid Background="@canvas@">
    <Border x:Name="Wave"/>
    <Grid>
    <Grid.ColumnDefinitions><ColumnDefinition x:Name="SideCol" Width="252"/><ColumnDefinition/></Grid.ColumnDefinitions>
    <Grid.RowDefinitions><RowDefinition Height="Auto"/><RowDefinition/><RowDefinition Height="Auto"/></Grid.RowDefinitions>

    <DockPanel x:Name="Side" Grid.RowSpan="3" Margin="20,20,12,20">
      <StackPanel x:Name="Logo" HorizontalAlignment="Left" DockPanel.Dock="Top" Orientation="Horizontal" Margin="10,0,0,26">
        <!--mark 32-->
        <TextBlock Text="QuantOS" FontSize="19" FontWeight="SemiBold" VerticalAlignment="Center" Margin="12,0,0,0"/>
      </StackPanel>
      <TextBlock x:Name="Legal" HorizontalAlignment="Left" DockPanel.Dock="Bottom" Margin="12,12,6,0" Style="{StaticResource Note}" FontSize="12" LineHeight="17" Text="Beta: try the ISO in a virtual machine or on a spare PC, not your main one.&#x0a;&#x0a;Not affiliated with Microsoft. You need a valid licence for the Windows edition you install."/>
      <ListBox x:Name="Nav" BorderThickness="0" Background="Transparent" Foreground="@ink2@" ScrollViewer.HorizontalScrollBarVisibility="Disabled" AutomationProperties.Name="Steps">
        <ListBox.Template><ControlTemplate TargetType="ListBox"><ScrollViewer Focusable="False" VerticalScrollBarVisibility="Auto"><ItemsPresenter/></ScrollViewer></ControlTemplate></ListBox.Template>
        <ListBox.ItemContainerStyle>
          <Style TargetType="ListBoxItem">
            <Setter Property="FocusVisualStyle" Value="{StaticResource FocusPill}"/>
            <Setter Property="Padding" Value="14,0"/><Setter Property="Margin" Value="4,2"/><Setter Property="MinHeight" Value="38"/><Setter Property="Cursor" Value="Hand"/>
            <Setter Property="Template">
              <Setter.Value>
                <ControlTemplate TargetType="ListBoxItem">
                  <Border x:Name="b" CornerRadius="19" Padding="{TemplateBinding Padding}" Background="Transparent"><ContentPresenter VerticalAlignment="Center" Margin="0,6"><ContentPresenter.Resources><Style TargetType="TextBlock"><Setter Property="TextWrapping" Value="Wrap"/></Style></ContentPresenter.Resources></ContentPresenter></Border>
                  <ControlTemplate.Triggers>
                    <Trigger Property="IsMouseOver" Value="True"><Setter TargetName="b" Property="Background" Value="@sunken@"/></Trigger>
                    <Trigger Property="IsSelected" Value="True"><Setter TargetName="b" Property="Background" Value="@ink@"/><Setter Property="Foreground" Value="@on@"/><Setter Property="FontWeight" Value="Medium"/></Trigger>
                    <Trigger Property="IsEnabled" Value="False"><Setter TargetName="b" Property="Opacity" Value="0.5"/></Trigger>
                  </ControlTemplate.Triggers>
                </ControlTemplate>
              </Setter.Value>
            </Setter>
          </Style>
        </ListBox.ItemContainerStyle>
        <ListBoxItem Content="Windows image"/>
        <ListBoxItem Content="Apps"/>
        <ListBoxItem Content="Components"/>
        <ListBoxItem Content="Privacy"/>
        <ListBoxItem Content="Performance and desktop"/>
        <ListBoxItem Content="Security and updates"/>
        <ListBoxItem Content="Setup and extras"/>
        <ListBoxItem Content="Build"/>
      </ListBox>
    </DockPanel>

    <StackPanel Grid.Column="1" Margin="20,34,36,20">
      <TextBlock x:Name="Heading" HorizontalAlignment="Left" FontSize="40" FontWeight="Medium" TextWrapping="Wrap" AutomationProperties.HeadingLevel="Level1"/>
      <TextBlock x:Name="Lede" FontSize="15.5" Foreground="@ink2@" TextWrapping="Wrap" MaxWidth="620" HorizontalAlignment="Left" Margin="2,8,0,0"/>
    </StackPanel>

    <Grid Grid.Row="1" Grid.Column="1" Margin="20,0,24,0">
      <!-- 0: image -->
      <ScrollViewer x:Name="Page0" VerticalScrollBarVisibility="Auto">
        <StackPanel Margin="0,0,12,0">
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="Official Windows 11 ISO"/>
              <TextBlock Style="{StaticResource Note}" Text="Download it from microsoft.com/software-download/windows11 (64-bit). The original is never changed." Margin="0,0,0,12"/>
              <DockPanel>
                <Button x:Name="BrowseIso" DockPanel.Dock="Right" Content="Choose ISO&#x2026;" Margin="10,0,0,0"/>
                <TextBox x:Name="IsoPath" IsReadOnly="True" AutomationProperties.Name="Windows 11 ISO"/>
              </DockPanel>
            </StackPanel>
          </Border>
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="Edition"/>
              <TextBlock Style="{StaticResource Note}" Text="Pick the edition your PC is licensed for. Most laptops come with Home." Margin="0,0,0,12"/>
              <ComboBox x:Name="Edition" AutomationProperties.Name="Edition"/>
              <TextBlock x:Name="EditionInfo" Style="{StaticResource Note}" Margin="2,8,0,0" Text="The editions appear once you choose an ISO."/>
            </StackPanel>
          </Border>
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="Save the new ISO as"/>
              <DockPanel Margin="0,6,0,0">
                <Button x:Name="BrowseOut" DockPanel.Dock="Right" Content="Change&#x2026;" Margin="10,0,0,0"/>
                <TextBox x:Name="OutPath" AutomationProperties.Name="Save the new ISO as"/>
              </DockPanel>
            </StackPanel>
          </Border>
          <Border x:Name="AdkCard" Style="{StaticResource Card}" Background="@amberwash@" BorderBrush="@amber@">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="One more thing to install"/>
              <TextBlock Style="{StaticResource Note}" Foreground="@ink2@">Writing the ISO needs Microsoft's free oscdimg tool. Install the Windows ADK and tick only "Deployment Tools", then reopen the builder.</TextBlock>
              <Button x:Name="AdkLink" Content="Open the ADK download page" HorizontalAlignment="Left" Margin="0,14,0,0"/>
            </StackPanel>
          </Border>
        </StackPanel>
      </ScrollViewer>

      <!-- 1: apps -->
      <DockPanel x:Name="Page1" Visibility="Collapsed" Margin="0,0,12,0">
        <StackPanel DockPanel.Dock="Top" Orientation="Horizontal" Margin="0,0,0,12">
          <Button x:Name="AppsDefault" Content="Recommended"/><Button x:Name="AppsAll" Content="Tick all"/><Button x:Name="AppsNone" Content="Untick all"/>
        </StackPanel>
        <Border Style="{StaticResource Card}" Padding="24,14,10,14"><ScrollViewer VerticalScrollBarVisibility="Auto"><UniformGrid x:Name="AppsGrid" Columns="2" VerticalAlignment="Top"/></ScrollViewer></Border>
      </DockPanel>

      <!-- 2: components -->
      <DockPanel x:Name="Page2" Visibility="Collapsed" Margin="0,0,12,0">
        <StackPanel DockPanel.Dock="Top" Orientation="Horizontal" Margin="0,0,0,12">
          <Button x:Name="CompDefault" Content="Recommended"/><Button x:Name="CompNone" Content="Untick all"/>
        </StackPanel>
        <Border Style="{StaticResource Card}" Padding="24,14,10,14"><ScrollViewer VerticalScrollBarVisibility="Auto"><UniformGrid x:Name="CompGrid" Columns="2" VerticalAlignment="Top"/></ScrollViewer></Border>
      </DockPanel>

      <!-- 3: privacy -->
      <ScrollViewer x:Name="Page3" Visibility="Collapsed" VerticalScrollBarVisibility="Auto">
        <StackPanel Margin="0,0,12,0">
          <Border Style="{StaticResource Card}" Padding="24,10"><StackPanel x:Name="PrivacyPanel"/></Border>
        </StackPanel>
      </ScrollViewer>

      <!-- 4: performance and desktop -->
      <ScrollViewer x:Name="Page4" Visibility="Collapsed" VerticalScrollBarVisibility="Auto">
        <StackPanel Margin="0,0,12,0">
          <Border Style="{StaticResource Card}" Padding="24,18,24,10"><StackPanel><TextBlock Style="{StaticResource H}" Text="Performance"/><StackPanel x:Name="PerfPanel"/></StackPanel></Border>
          <Border Style="{StaticResource Card}" Padding="24,18,24,10"><StackPanel><TextBlock Style="{StaticResource H}" Text="Desktop"/><StackPanel x:Name="DesktopPanel"/></StackPanel></Border>
          <Border Style="{StaticResource Card}" Padding="24,18,24,10"><StackPanel><TextBlock Style="{StaticResource H}" Text="Disk space"/><StackPanel x:Name="ImagePanel"/></StackPanel></Border>
        </StackPanel>
      </ScrollViewer>

      <!-- 5: security and updates -->
      <ScrollViewer x:Name="Page5" Visibility="Collapsed" VerticalScrollBarVisibility="Auto">
        <StackPanel Margin="0,0,12,0">
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="Windows Defender antivirus"/>
              <RadioButton x:Name="DefKeep" GroupName="def" Content="Keep it on (recommended)" IsChecked="True"/>
              <RadioButton x:Name="DefOff" GroupName="def" Content="Turn it off"/>
              <TextBlock x:Name="DefNote" Style="{StaticResource Note}" Margin="34,2,0,0" Text="Off leaves the PC with no antivirus at all. It saves memory and speeds up work with many files. QuantOS Settings (in Start) can switch it back on later."/>
            </StackPanel>
          </Border>
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="Windows Update"/>
              <RadioButton x:Name="UpdAuto" GroupName="upd" Content="Automatic (recommended)" IsChecked="True"/>
              <RadioButton x:Name="UpdManual" GroupName="upd" Content="Manual: only when I click Check for updates"/>
              <TextBlock Style="{StaticResource Note}" Margin="34,2,0,0" Text="With manual updates, security fixes stop arriving unless you check yourself. You can switch later in QuantOS Settings."/>
            </StackPanel>
          </Border>
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="Search"/>
              <RadioButton x:Name="SrchFull" GroupName="srch" Content="Full search (recommended)" IsChecked="True"/>
              <RadioButton x:Name="SrchNoIdx" GroupName="srch" Content="No background indexing: Start still finds apps, file search is slower"/>
              <RadioButton x:Name="SrchOff" GroupName="srch" Content="No search in Start or the taskbar"/>
            </StackPanel>
          </Border>
        </StackPanel>
      </ScrollViewer>

      <!-- 6: setup and extras -->
      <ScrollViewer x:Name="Page6" Visibility="Collapsed" VerticalScrollBarVisibility="Auto">
        <StackPanel Margin="0,0,12,0">
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="Your account name"/>
              <TextBlock Style="{StaticResource Note}" Margin="0,0,0,12" Text="Setup creates this local account (no Microsoft account needed). You choose its password at the first sign-in."/>
              <TextBox x:Name="UserName" Width="280" HorizontalAlignment="Left" Text="User" AutomationProperties.Name="Account name"/>
              <TextBlock x:Name="UserErr" Style="{StaticResource Warn}" Margin="2,8,0,0" Visibility="Collapsed" AutomationProperties.LiveSetting="Polite" Text="Use letters, digits, dots, hyphens or underscores: up to 20 characters, starting with a letter or digit."/>
            </StackPanel>
          </Border>
          <Border Style="{StaticResource Card}" Padding="24,12">
            <CheckBox x:Name="HwBypass" Style="{StaticResource Switch}" IsChecked="True" AutomationProperties.Name="Install on older PCs">
              <StackPanel><TextBlock Style="{StaticResource H}" Margin="0,0,0,3" Text="Install on older PCs"/>
              <TextBlock Style="{StaticResource Note}" Text="Skips the TPM 2.0, Secure Boot and processor checks. Microsoft doesn't support Windows 11 on such PCs and may not offer them feature updates."/></StackPanel>
            </CheckBox>
          </Border>
          <Border Style="{StaticResource Card}" Padding="24,12">
            <CheckBox x:Name="FileMgr" Style="{StaticResource Switch}" AutomationProperties.Name="QuantOS file manager (beta)">
              <StackPanel><TextBlock Style="{StaticResource H}" Margin="0,0,0,3" Text="QuantOS file manager (beta)"/>
              <TextBlock x:Name="FileMgrNote" Style="{StaticResource Note}" Text="Opens folders, drives and Win+E in place of File Explorer, and copies folders full of small files up to 18x faster. Menus and Properties are Windows' own. Turn it off any time with files-off.cmd."/></StackPanel>
            </CheckBox>
          </Border>
        </StackPanel>
      </ScrollViewer>

      <!-- 7: build -->
      <ScrollViewer x:Name="Page7" Visibility="Collapsed" VerticalScrollBarVisibility="Auto"><StackPanel Margin="0,0,12,0">
        <Border Style="{StaticResource Card}">
            <StackPanel>
              <Grid x:Name="Summary"><Grid.ColumnDefinitions><ColumnDefinition Width="Auto"/><ColumnDefinition/></Grid.ColumnDefinitions></Grid>
              <ProgressBar x:Name="Progress" Margin="0,18,0,0" Maximum="9" Visibility="Collapsed" AutomationProperties.Name="Build progress"/>
              <TextBlock x:Name="Status" Style="{StaticResource Note}" FontSize="14" Margin="0,8,0,0" AutomationProperties.LiveSetting="Polite" Text="Takes 20&#x2013;40 minutes. Keep the PC awake."/>
              <TextBlock x:Name="Problems" Style="{StaticResource Warn}" FontSize="14" Margin="0,12,0,0" Visibility="Collapsed" AutomationProperties.LiveSetting="Polite"/>
              <WrapPanel x:Name="CfgButtons" Margin="0,16,0,0">
                <Button x:Name="SaveCfg" Content="Save settings&#x2026;"/>
                <Button x:Name="LoadCfg" Content="Load settings&#x2026;"/>
              </WrapPanel>
            </StackPanel>
        </Border>
        <Border x:Name="LogCard" Style="{StaticResource Card}" Padding="8,10" Height="300" Visibility="Collapsed">
          <TextBox x:Name="Log" IsReadOnly="True" Background="Transparent" BorderBrush="Transparent" FontFamily="@mono@" FontSize="12" Foreground="@ink2@" VerticalContentAlignment="Top" VerticalScrollBarVisibility="Auto" HorizontalScrollBarVisibility="Auto" TextWrapping="NoWrap" AutomationProperties.Name="Build log"/>
        </Border>
      </StackPanel></ScrollViewer>
    </Grid>

    <StackPanel x:Name="Footer" Grid.Row="2" Grid.Column="1" Orientation="Horizontal" HorizontalAlignment="Right" Margin="0,8,36,20">
      <Button x:Name="BackBtn" Content="Back"/>
      <Button x:Name="NextBtn" Style="{StaticResource Accent}" Content="Next  &#x2192;" AutomationProperties.Name="Next" Margin="0"/>
      <Button x:Name="BuildBtn" Style="{StaticResource Accent}" Content="Build ISO" Margin="0" Visibility="Collapsed"/>
      <Button x:Name="CancelBtn" Content="Stop build" Margin="0" Visibility="Collapsed"/>
      <Button x:Name="OpenOut" Style="{StaticResource Accent}" Content="Open folder" Margin="0" Visibility="Collapsed"/>
    </StackPanel>
    </Grid>
  </Grid>
</Window>
'@

try {
  $win = New-UiWindow $xaml
  $win.Height = [Math]::Min($win.Height, [Windows.SystemParameters]::WorkArea.Height); $win.Width = [Math]::Min($win.Width, [Windows.SystemParameters]::WorkArea.Width)
  $win.Height = [Math]::Min($win.Height, [Windows.SystemParameters]::WorkArea.Height)
} catch { Show-Error "Could not open the builder window:`n$_"; exit 1 }
$ui = @{}
[regex]::Matches($xaml, 'x:Name="(\w+)"') | ForEach-Object { $n = $_.Groups[1].Value; $c = $win.FindName($n); if ($c) { $ui[$n] = $c } }
foreach ($n in 'Logo', 'Nav', 'Legal', 'Heading', 'Lede', 'Footer') { $win.Tag.Quiet.Add($ui[$n]) }
foreach ($k in 0..7) { $c = $ui["Page$k"]; $win.Tag.Quiet.Add($(if ($c -is [System.Windows.Controls.ScrollViewer]) { $c.Content } else { $c })) }
$win.TaskbarItemInfo = New-Object System.Windows.Shell.TaskbarItemInfo
# large text: wider step list, one column of checkboxes. The step list makes room when the window is too narrow.
$sideWidth = 252 * [Math]::Min($script:uiText, 1.4)
if ($script:uiText -gt 1.4) { $ui.AppsGrid.Columns = 1; $ui.CompGrid.Columns = 1 }
$win.Add_SizeChanged({
  $show = $win.ActualWidth -ge $sideWidth + 560 * [Math]::Min($script:uiText, 1.4)
  $ui.Side.Visibility = if ($show) { 'Visible' } else { 'Collapsed' }
  $ui.SideCol.Width = New-Object System.Windows.GridLength $(if ($show) { $sideWidth } else { 16 })
  $win.Tag.Refresh()
})

# ---------- checkboxes from the catalog ----------
$appBoxes = @{}; $compBoxes = @{}; $tweakBoxes = @{}
foreach ($a in $catalog.Apps) {
  $cb = New-Object System.Windows.Controls.CheckBox -Property @{ Content = $a.Name; IsChecked = [bool]$a.Default; ToolTip = $a.Id }
  $ui.AppsGrid.Children.Add($cb) | Out-Null; $appBoxes[$a.Id] = $cb
}
foreach ($c in $catalog.Components) {
  $cb = New-Object System.Windows.Controls.CheckBox -Property @{ Content = $c.Name; IsChecked = [bool]$c.Default; ToolTip = $c.Id }
  $ui.CompGrid.Children.Add($cb) | Out-Null; $compBoxes[$c.Id] = $cb
}
$panelFor = @{ Privacy = $ui.PrivacyPanel; Performance = $ui.PerfPanel; Desktop = $ui.DesktopPanel; Image = $ui.ImagePanel }
foreach ($t in $catalog.Tweaks) {
  # one row per setting: name and explanation on the left, switch on the right
  $text = New-Object System.Windows.Controls.StackPanel
  $text.Children.Add((New-Object System.Windows.Controls.TextBlock -Property @{ Text = $t.Name; FontWeight = 'Medium'; TextWrapping = 'Wrap' })) | Out-Null
  if ($t.Info) {
    $text.Children.Add((New-Object System.Windows.Controls.TextBlock -Property @{ Text = $t.Info; Style = $win.FindResource('Note'); Margin = '0,3,0,0' })) | Out-Null
  }
  $cb = New-Object System.Windows.Controls.CheckBox -Property @{ Content = $text; IsChecked = [bool]$t.Default; Style = $win.FindResource('Switch') }
  [System.Windows.Automation.AutomationProperties]::SetName($cb, $t.Name)
  $panel = $panelFor[$t.Group]
  if ($panel.Children.Count) { $panel.Children.Add((New-Object System.Windows.Controls.Border -Property @{ Height = 1; Background = (Get-UiBrush 'line') })) | Out-Null }
  $panel.Children.Add($cb) | Out-Null
  $tweakBoxes[$t.Id] = $cb
}
$ui.AppsDefault.Add_Click({ foreach ($a in $catalog.Apps) { $appBoxes[$a.Id].IsChecked = [bool]$a.Default } })
$ui.AppsAll.Add_Click({ foreach ($a in $catalog.Apps) { $appBoxes[$a.Id].IsChecked = $true } })
$ui.AppsNone.Add_Click({ foreach ($a in $catalog.Apps) { $appBoxes[$a.Id].IsChecked = $false } })
$ui.CompDefault.Add_Click({ foreach ($c in $catalog.Components) { $compBoxes[$c.Id].IsChecked = [bool]$c.Default } })
$ui.CompNone.Add_Click({ foreach ($c in $catalog.Components) { $compBoxes[$c.Id].IsChecked = $false } })
if (-not $haveExe) { $ui.FileMgr.IsEnabled = $false; $ui.FileMgrNote.Text = 'Not available: quantos.exe is missing (it comes in the release zip).' }
if ($oscdimg) { $ui.AdkCard.Visibility = 'Collapsed' }
$ui.AdkLink.Add_Click({ Start-Process 'https://learn.microsoft.com/windows-hardware/get-started/adk-install' })

# ---------- pages ----------
$pages = 0..7 | ForEach-Object { $ui["Page$_"] }
$headings = @(
  @('Start with your ISO', 'A lighter Windows 11, made from your own official copy.'),
  @('Choose which apps go', 'Ticked apps are removed from the ISO. Most can be reinstalled later from the Microsoft Store.'),
  @('Choose which parts go', 'Ticked Windows components are removed. Most can be added back in Settings > System > Optional features.'),
  @('Keep your data yours', 'What Windows collects, and what it shows you.'),
  @('Make it light', 'Less running in the background, a quieter desktop, more free space.'),
  @('Stay protected', 'The recommended choices are the safe ones.'),
  @('Make it yours', 'Your account, older PCs and extras.'),
  @('Build your ISO', 'Check your choices, then build.'))
for ($k = 0; $k -lt 8; $k++) { [System.Windows.Automation.AutomationProperties]::SetName($pages[$k], $headings[$k][0]) }
$script:building = $false; $script:done = $false
# what the heading and the bottom buttons show for this page and state
function Update-Actions {
  $i = $ui.Nav.SelectedIndex
  $h = $headings[$i]
  if ($script:building) {
    if ($i -eq 7) { $h = @('Building your ISO', "This takes 20$([char]0x2013)40 minutes. You can use the PC, but keep it awake.") } else { $h = @($h[0], 'Locked while your ISO is being built.') }
  } elseif ($script:done -and $i -eq 7) { $h = @('Your ISO is ready', 'Write it to a USB stick with Rufus, or start it in a virtual machine.') }
  $ui.Heading.Text = $h[0]; $ui.Lede.Text = $h[1]
  for ($k = 0; $k -lt 7; $k++) { $pages[$k].IsEnabled = -not $script:building }
  $show = { param($b, $on) $b.Visibility = if ($on) { 'Visible' } else { 'Collapsed' } }
  & $show $ui.BackBtn ($i -gt 0)
  & $show $ui.NextBtn ($i -lt 7)
  & $show $ui.BuildBtn ($i -eq 7 -and -not $script:building -and -not $script:done)
  & $show $ui.CancelBtn ($i -eq 7 -and $script:building)
  & $show $ui.OpenOut ($i -eq 7 -and $script:done)
  & $show $ui.CfgButtons (-not $script:building)
  & $show $ui.Summary (-not $script:building)
  & $show $ui.Progress $script:building
  $win.Tag.Refresh()
}
function Show-Page([int]$i) {
  for ($k = 0; $k -lt $pages.Count; $k++) { $pages[$k].Visibility = if ($k -eq $i) { 'Visible' } else { 'Collapsed' } }
  if ($i -ne 7) { $script:done = $false }
  Update-Actions
  if ($i -eq 7 -and -not $script:building) { Update-Summary }
}
$ui.Nav.Add_SelectionChanged({ if ($ui.Nav.SelectedIndex -ge 0) { Show-Page $ui.Nav.SelectedIndex } })
$ui.NextBtn.Add_Click({ $ui.Nav.SelectedIndex = [Math]::Min(7, $ui.Nav.SelectedIndex + 1) })
$ui.BackBtn.Add_Click({ $ui.Nav.SelectedIndex = [Math]::Max(0, $ui.Nav.SelectedIndex - 1) })

# ---------- ISO and editions ----------
function Read-Editions([string]$iso) {
  $ui.Edition.Items.Clear()
  $ui.EditionInfo.Text = 'Reading the ISO...'
  $win.Cursor = 'Wait'
  [System.Windows.Forms.Application]::DoEvents()
  try {
    $vol = Mount-DiskImage -ImagePath $iso -PassThru | Get-Volume
    $wim = "$($vol.DriveLetter):\sources\install.wim"
    if (-not (Test-Path $wim)) { $wim = "$($vol.DriveLetter):\sources\install.esd" }
    if (-not (Test-Path $wim)) { throw 'This ISO has no Windows image in it (sources\install.wim). Is it a Windows 11 installation ISO?' }
    $imgs = @(Get-WindowsImage -ImagePath $wim)
    foreach ($i in $imgs) { $ui.Edition.Items.Add($i.ImageName) | Out-Null }
    $pick = @($imgs.ImageName) | Where-Object { $_ -eq 'Windows 11 Home' } | Select-Object -First 1
    $ui.Edition.SelectedItem = if ($pick) { $pick } else { $imgs[0].ImageName }
    $v = (Get-WindowsImage -ImagePath $wim -Index $imgs[0].ImageIndex)
    $ui.EditionInfo.Text = "$($imgs.Count) editions, build $($v.Version)"
  } catch {
    $ui.EditionInfo.Text = "Could not read the ISO: $_"
  } finally {
    Dismount-DiskImage -ImagePath $iso -ErrorAction SilentlyContinue | Out-Null
    $win.Cursor = $null
  }
}
function Set-Iso([string]$p) {
  $ui.IsoPath.Text = $p
  $ui.OutPath.Text = Join-Path (Split-Path $p) (([IO.Path]::GetFileNameWithoutExtension($p)) + '-slim.iso')
  Read-Editions $p
}
$ui.BrowseIso.Add_Click({
  $d = New-Object Microsoft.Win32.OpenFileDialog -Property @{ Filter = 'ISO images (*.iso)|*.iso'; Title = 'Choose the official Windows 11 ISO'; InitialDirectory = (Join-Path $env:USERPROFILE 'Downloads') }
  if ($d.ShowDialog($win)) { Set-Iso $d.FileName }
})
$ui.BrowseOut.Add_Click({
  $d = New-Object Microsoft.Win32.SaveFileDialog -Property @{ Filter = 'ISO images (*.iso)|*.iso'; FileName = [IO.Path]::GetFileName($ui.OutPath.Text) }
  if ($ui.OutPath.Text) { $d.InitialDirectory = Split-Path $ui.OutPath.Text }
  if ($d.ShowDialog($win)) { $ui.OutPath.Text = $d.FileName }
})

# ---------- settings <-> window ----------
function Get-Settings {
  $tw = [ordered]@{}
  foreach ($t in $catalog.Tweaks) { $tw[$t.Id] = [bool]$tweakBoxes[$t.Id].IsChecked }
  [ordered]@{
    Iso = $ui.IsoPath.Text; Edition = [string]$ui.Edition.SelectedItem; Output = $ui.OutPath.Text
    UserName = $ui.UserName.Text.Trim()
    Defender = if ($ui.DefOff.IsChecked) { 'Off' } else { 'Keep' }
    Updates = if ($ui.UpdManual.IsChecked) { 'Manual' } else { 'Auto' }
    Search = if ($ui.SrchOff.IsChecked) { 'Off' } elseif ($ui.SrchNoIdx.IsChecked) { 'NoIndexer' } else { 'Full' }
    FileManager = [bool]$ui.FileMgr.IsChecked
    HardwareBypass = [bool]$ui.HwBypass.IsChecked
    Apps = @($catalog.Apps | Where-Object { $appBoxes[$_.Id].IsChecked } | ForEach-Object Id)
    Components = @($catalog.Components | Where-Object { $compBoxes[$_.Id].IsChecked } | ForEach-Object Id)
    Tweaks = $tw
  }
}
function Set-Settings($j) {
  if ($j.Iso -and (Test-Path $j.Iso)) { Set-Iso $j.Iso; if ($j.Edition) { $ui.Edition.SelectedItem = $j.Edition } }
  if ($j.Output) { $ui.OutPath.Text = $j.Output }
  if ($j.UserName) { $ui.UserName.Text = $j.UserName }
  $ui.DefOff.IsChecked = $j.Defender -eq 'Off'; $ui.DefKeep.IsChecked = $j.Defender -ne 'Off'
  $ui.UpdManual.IsChecked = $j.Updates -eq 'Manual'; $ui.UpdAuto.IsChecked = $j.Updates -ne 'Manual'
  $ui.SrchOff.IsChecked = $j.Search -eq 'Off'; $ui.SrchNoIdx.IsChecked = $j.Search -eq 'NoIndexer'; $ui.SrchFull.IsChecked = $j.Search -notin 'Off', 'NoIndexer'
  if ($haveExe) { $ui.FileMgr.IsChecked = [bool]$j.FileManager }
  if ($null -ne $j.HardwareBypass) { $ui.HwBypass.IsChecked = [bool]$j.HardwareBypass }
  if ($null -ne $j.Apps) { foreach ($k in $appBoxes.Keys) { $appBoxes[$k].IsChecked = @($j.Apps) -contains $k } }
  if ($null -ne $j.Components) { foreach ($k in $compBoxes.Keys) { $compBoxes[$k].IsChecked = @($j.Components) -contains $k } }
  if ($j.Tweaks) { foreach ($p in $j.Tweaks.PSObject.Properties) { if ($tweakBoxes[$p.Name]) { $tweakBoxes[$p.Name].IsChecked = [bool]$p.Value } } }
}
$ui.SaveCfg.Add_Click({
  $d = New-Object Microsoft.Win32.SaveFileDialog -Property @{ Filter = 'QuantOS settings (*.json)|*.json'; FileName = 'quantos-settings.json' }
  if ($d.ShowDialog($win)) { Get-Settings | ConvertTo-Json -Depth 4 | Set-Content $d.FileName -Encoding UTF8 }
})
$ui.LoadCfg.Add_Click({
  $d = New-Object Microsoft.Win32.OpenFileDialog -Property @{ Filter = 'QuantOS settings (*.json)|*.json' }
  if ($d.ShowDialog($win)) { try { Set-Settings (Get-Content $d.FileName -Raw | ConvertFrom-Json); Update-Summary } catch { Show-Error "Could not load the settings: $_" } }
})

$userRule = '^[A-Za-z0-9][A-Za-z0-9._-]{0,19}$'
function Test-UserName([string]$n) { $n -match $userRule -and $n -notin 'Administrator', 'Guest' }
$ui.UserName.Add_TextChanged({ $ui.UserErr.Visibility = if (Test-UserName $ui.UserName.Text.Trim()) { 'Collapsed' } else { 'Visible' } })
$setDefNote = { $ui.DefNote.Foreground = Get-UiBrush $(if ($ui.DefOff.IsChecked) { 'amber' } else { 'muted' }) }
$ui.DefOff.Add_Checked($setDefNote); $ui.DefOff.Add_Unchecked($setDefNote)
# everything that stops a build, shown on the Build page before anyone presses the button
function Get-Problems($s) {
  if (-not $s.Iso) { 'Choose your Windows 11 ISO in Windows image.' }
  elseif (-not $s.Edition) { 'Choose an edition in Windows image.' }
  if ($s.Iso -and -not $s.Output) { 'Choose where to save the new ISO in Windows image.' }
  elseif ($s.Output -and -not (Test-Path (Split-Path $s.Output))) { "The folder for the new ISO doesn't exist. Change it in Windows image." }
  if ($s.Output -and $s.Iso -and $s.Output -eq $s.Iso) { "The new ISO can't replace the original. Change its name in Windows image." }
  if (-not (Test-UserName $s.UserName)) { 'Correct the account name in Setup and extras.' }
  if (-not $oscdimg) { 'Install the Windows ADK Deployment Tools. Windows image has the link.' }
  if ((Get-PSDrive ($env:SystemDrive.TrimEnd(':'))).Free -lt 20GB) { "Free up space on $env:SystemDrive. The build needs about 20 GB." }
}
function Update-Summary {
  $s = Get-Settings
  $on = @($catalog.Tweaks | Where-Object { $s.Tweaks[$_.Id] })
  $rows = @(
    @('Windows ISO', $(if ($s.Iso) { $s.Iso } else { 'Not chosen yet' }), (-not $s.Iso)),
    @('Edition', $(if ($s.Edition) { $s.Edition } else { 'Not chosen yet' }), (-not $s.Edition)),
    @('Account', $s.UserName),
    @('Removing', "$($s.Apps.Count) apps and $($s.Components.Count) components"),
    @('Settings', "$($on.Count) of $($catalog.Tweaks.Count) on"),
    @('Defender', $(if ($s.Defender -eq 'Off') { 'Off: no antivirus' } else { 'On' }), ($s.Defender -eq 'Off')),
    @('Updates', $(if ($s.Updates -eq 'Manual') { 'Manual' } else { 'Automatic' })),
    @('Search', @{ Full = 'Full'; NoIndexer = 'No indexing'; Off = 'Off' }[$s.Search]),
    @('File manager', $(if ($s.FileManager) { 'QuantOS file manager (beta)' } else { 'File Explorer' })),
    @('Saved as', $(if ($s.Output) { $s.Output } else { 'Not chosen yet' }), (-not $s.Output)))
  $g = $ui.Summary; $g.Children.Clear(); $g.RowDefinitions.Clear()
  for ($i = 0; $i -lt $rows.Count; $i++) {
    $g.RowDefinitions.Add((New-Object System.Windows.Controls.RowDefinition -Property @{ Height = 'Auto' }))
    for ($c = 0; $c -lt 2; $c++) {
      $tb = New-Object System.Windows.Controls.TextBlock -Property @{ Text = $rows[$i][$c]; Margin = $(if ($c) { '0,3' } else { '0,3,28,3' }); TextTrimming = 'CharacterEllipsis'; ToolTip = $(if ($c) { $rows[$i][1] }) }
      $tb.Foreground = Get-UiBrush $(if (-not $c) { 'muted' } elseif ($rows[$i][2]) { 'amber' } else { 'ink' })
      [System.Windows.Controls.Grid]::SetRow($tb, $i); [System.Windows.Controls.Grid]::SetColumn($tb, $c)
      $g.Children.Add($tb) | Out-Null
    }
  }
  $p = @(Get-Problems $s)
  $ui.Problems.Text = "Before you can build:`n" + (($p | ForEach-Object { "$([char]0x2022) $_" }) -join "`n")
  $ui.Problems.Visibility = if ($p) { 'Visible' } else { 'Collapsed' }
  $ui.BuildBtn.IsEnabled = -not $p
}

# ---------- build ----------
$script:proc = $null; $script:logFile = $null; $script:lastLen = -1
$timer = New-Object System.Windows.Threading.DispatcherTimer -Property @{ Interval = [TimeSpan]::FromMilliseconds(800) }
function Read-Log {
  if (-not (Test-Path $script:logFile)) { return '' }
  try {
    $fs = [IO.File]::Open($script:logFile, 'Open', 'Read', 'ReadWrite')
    $sr = New-Object IO.StreamReader($fs, $true)
    $t = $sr.ReadToEnd(); $sr.Close(); return $t
  } catch { return $null }
}
$timer.Add_Tick({
  $t = Read-Log
  if ($null -ne $t -and $t.Length -ne $script:lastLen) {
    $script:lastLen = $t.Length
    $ui.Log.Text = $t; $ui.Log.ScrollToEnd()
    $m = [regex]::Matches($t, '\[STEP (\d+)/(\d+)\] ([^\r\n]+)')
    if ($m.Count) { $last = $m[$m.Count - 1]; $ui.Progress.Value = [int]$last.Groups[1].Value - 0.5; $win.Tag.SetBoost($ui.Progress.Value / 9); $win.TaskbarItemInfo.ProgressValue = $ui.Progress.Value / 9; $ui.Status.Text = "Step $($last.Groups[1].Value) of $($last.Groups[2].Value): $($last.Groups[3].Value)" }
  }
  if ($script:proc -and $script:proc.HasExited) {
    $timer.Stop(); $win.Tag.SetBoost(0)
    $script:building = $false
    $t = Read-Log
    if ($t -match '\[DONE\]') {
      $script:done = $true; $ui.Progress.Value = 9; $ui.Status.Text = "Saved as $($ui.OutPath.Text)"
      $win.TaskbarItemInfo.ProgressState = 'None'
    } else {
      $err = [regex]::Match($t, '\[FAILED\] ([^\r\n]+)').Groups[1].Value
      $ui.Status.Text = if ($script:cancelled) { 'Build stopped. The next build cleans up by itself.' } elseif ($err) { "The build failed: $err" } else { 'The build ended early. The log below shows the last step.' }
      if (-not $script:cancelled) { $ui.Status.Foreground = Get-UiBrush 'amber'; $win.TaskbarItemInfo.ProgressState = 'Error' } else { $win.TaskbarItemInfo.ProgressState = 'None' }
    }
    if ($ui.Nav.SelectedIndex -eq 7) { Update-Summary }
    Update-Actions
    if ($ui.Nav.SelectedIndex -eq 7) { [void]$(if ($script:done) { $ui.OpenOut } else { $ui.BuildBtn }).Focus() }
  }
})

$ui.BuildBtn.Add_Click({
  $s = Get-Settings
  if (@(Get-Problems $s).Count) { Update-Summary; return }
  if ($s.Defender -eq 'Off' -and -not (Show-UiQuestion $win 'Build without antivirus?' 'PCs installed from this ISO will have no virus protection until you switch it back on in QuantOS Settings.' 'Build without antivirus' 'Go back')) { return }
  if ($s.Apps -contains 'Microsoft.WindowsStore' -and -not (Show-UiQuestion $win 'Remove the Microsoft Store?' "You won't be able to install or reinstall apps from the Store on PCs installed from this ISO." 'Build without the Store' 'Go back')) { return }
  $dir = Join-Path $env:LOCALAPPDATA 'QuantOSBuilder'
  New-Item -ItemType Directory -Force $dir | Out-Null
  $cfgFile = Join-Path $dir 'last-settings.json'
  $s | ConvertTo-Json -Depth 4 | Set-Content $cfgFile -Encoding UTF8
  $script:logFile = Join-Path $dir 'build-output.txt'
  Remove-Item $script:logFile -ErrorAction SilentlyContinue
  $script:lastLen = -1; $script:cancelled = $false
  $cmd = "& '$((Join-Path $here 'build.ps1').Replace("'", "''"))' -Config '$($cfgFile.Replace("'", "''"))' *> '$($script:logFile.Replace("'", "''"))'"
  $script:proc = Start-Process powershell -WindowStyle Hidden -PassThru -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-Command', $cmd
  $ui.Log.Text = ''; $ui.LogCard.Visibility = 'Visible'; $ui.Progress.Visibility = 'Visible'; $ui.Progress.Value = 0; $win.Tag.SetBoost(0.05)
  $ui.Status.Text = "Starting$([char]0x2026)"; $ui.Status.Foreground = Get-UiBrush 'muted'
  $win.TaskbarItemInfo.ProgressState = 'Normal'; $win.TaskbarItemInfo.ProgressValue = 0
  $script:building = $true; $script:done = $false; Update-Actions; [void]$ui.CancelBtn.Focus()
  $timer.Start()
})
$ui.CancelBtn.Add_Click({
  if (-not $script:proc -or $script:proc.HasExited) { return }
  if ((Show-UiQuestion $win 'Stop this build?' 'No ISO is made. The next build cleans up the unfinished work.' 'Stop build' 'Keep building') -and -not $script:proc.HasExited) {
    $script:cancelled = $true; & taskkill.exe /T /F /PID $script:proc.Id | Out-Null
  }
})
$ui.OpenOut.Add_Click({ Start-Process explorer.exe "/select,`"$($ui.OutPath.Text)`"" })
$win.Add_Closing({
  param($sender, $e)
  if ($script:proc -and -not $script:proc.HasExited) {
    if (-not (Show-UiQuestion $win 'Stop the build and close?' 'Your ISO isn''t finished yet. Closing now stops the build.' 'Stop and close' 'Keep building')) { $e.Cancel = $true; return }
    & taskkill.exe /T /F /PID $script:proc.Id | Out-Null
  }
})

# reopen with the last settings
$last = Join-Path $env:LOCALAPPDATA 'QuantOSBuilder\last-settings.json'
$win.Add_ContentRendered({
  if (-not $Snapshot -and (Test-Path $last)) { try { Set-Settings (Get-Content $last -Raw | ConvertFrom-Json) } catch {} }
  if ($Snapshot) {
    New-Item -ItemType Directory -Force $Snapshot | Out-Null
    for ($i = 0; $i -lt 8; $i++) {
      $ui.Nav.SelectedIndex = $i
      $win.UpdateLayout(); [System.Windows.Forms.Application]::DoEvents()
      $bmp = New-Object System.Windows.Media.Imaging.RenderTargetBitmap ([int]$win.ActualWidth), ([int]$win.ActualHeight), 96, 96, ([System.Windows.Media.PixelFormats]::Pbgra32)
      $bmp.Render($win.Content)
      $enc = New-Object System.Windows.Media.Imaging.PngBitmapEncoder
      $enc.Frames.Add([System.Windows.Media.Imaging.BitmapFrame]::Create($bmp))
      $fs = [IO.File]::Create((Join-Path $Snapshot "page$i.png")); $enc.Save($fs); $fs.Close()
    }
    Get-Settings | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $Snapshot 'settings.json') -Encoding UTF8
    $win.Close()
  }
})
$ui.Nav.SelectedIndex = 0
if ($Snapshot) { $win.WindowStartupLocation = 'Manual'; $win.Left = -3000; $win.ShowInTaskbar = $false }
[void]$win.ShowDialog()
