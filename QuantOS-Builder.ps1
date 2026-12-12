# QuantOS-Builder.ps1 - the builder window. Start it with Build.cmd (it needs administrator rights).
# Choose an ISO and what to change, then Build: it saves your choices to a settings file and runs
# build.ps1 with it, showing the progress here.
param([switch]$NoElevationCheck, [string]$Snapshot)   # -Snapshot <folder>: save each page as PNG and exit (for docs/tests)
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase, System.Windows.Forms

function Show-Error($msg) { [System.Windows.MessageBox]::Show($msg, 'QuantOS Builder', 'OK', 'Error') | Out-Null }

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin -and -not $NoElevationCheck) { Show-Error 'Please start QuantOS Builder with Build.cmd: it needs administrator rights.'; exit 1 }

$catalog = Import-PowerShellDataFile (Join-Path $here 'catalog.psd1')
$oscdimg = @(
  "${env:ProgramFiles(x86)}\Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\amd64\Oscdimg\oscdimg.exe",
  "${env:ProgramFiles}\Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\amd64\Oscdimg\oscdimg.exe",
  (Join-Path $here 'oscdimg.exe')) | Where-Object { Test-Path $_ } | Select-Object -First 1
$haveExe = [bool](@((Join-Path $here 'quantos.exe'), (Join-Path $here 'filemanager\target\release\quantos.exe')) | Where-Object { Test-Path $_ })

[xml]$xaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="QuantOS Builder" Width="1000" Height="720" MinWidth="820" MinHeight="560"
        WindowStartupLocation="CenterScreen" Background="#F3F3F3" FontFamily="Segoe UI Variable Text, Segoe UI" FontSize="14">
  <Window.Resources>
    <Style TargetType="Button">
      <Setter Property="Padding" Value="16,6"/>
      <Setter Property="Margin" Value="0,0,8,0"/>
      <Setter Property="Background" Value="White"/>
      <Setter Property="BorderBrush" Value="#D0D0D0"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="Button">
            <Border x:Name="b" Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}" BorderThickness="1" CornerRadius="5" Padding="{TemplateBinding Padding}">
              <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True"><Setter TargetName="b" Property="Opacity" Value="0.85"/></Trigger>
              <Trigger Property="IsEnabled" Value="False"><Setter TargetName="b" Property="Opacity" Value="0.45"/></Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>
    <Style x:Key="Accent" TargetType="Button" BasedOn="{StaticResource {x:Type Button}}">
      <Setter Property="Background" Value="#0067C0"/>
      <Setter Property="BorderBrush" Value="#005BA8"/>
      <Setter Property="Foreground" Value="White"/>
    </Style>
    <Style TargetType="CheckBox"><Setter Property="Margin" Value="0,5,12,5"/><Setter Property="VerticalContentAlignment" Value="Center"/></Style>
    <Style TargetType="RadioButton"><Setter Property="Margin" Value="0,5,0,2"/></Style>
    <Style TargetType="TextBox"><Setter Property="Padding" Value="6,4"/><Setter Property="BorderBrush" Value="#C8C8C8"/></Style>
    <Style x:Key="Card" TargetType="Border">
      <Setter Property="Background" Value="White"/><Setter Property="CornerRadius" Value="8"/>
      <Setter Property="BorderBrush" Value="#E5E5E5"/><Setter Property="BorderThickness" Value="1"/>
      <Setter Property="Padding" Value="18,14"/><Setter Property="Margin" Value="0,0,0,12"/>
    </Style>
    <Style x:Key="H" TargetType="TextBlock"><Setter Property="FontSize" Value="15"/><Setter Property="FontWeight" Value="SemiBold"/><Setter Property="Margin" Value="0,0,0,6"/></Style>
    <Style x:Key="Note" TargetType="TextBlock"><Setter Property="Foreground" Value="#5C5C5C"/><Setter Property="TextWrapping" Value="Wrap"/><Setter Property="FontSize" Value="12.5"/></Style>
  </Window.Resources>
  <Grid>
    <Grid.ColumnDefinitions><ColumnDefinition Width="230"/><ColumnDefinition/></Grid.ColumnDefinitions>
    <Grid.RowDefinitions><RowDefinition/><RowDefinition Height="Auto"/></Grid.RowDefinitions>

    <StackPanel Grid.RowSpan="2" Margin="12,16,4,12">
      <TextBlock Text="QuantOS Builder" FontSize="20" FontWeight="SemiBold" Margin="10,0,0,2"/>
      <TextBlock Text="A lighter Windows 11 from your own ISO" Foreground="#5C5C5C" FontSize="12" Margin="10,0,0,16" TextWrapping="Wrap"/>
      <ListBox x:Name="Nav" BorderThickness="0" Background="Transparent" FontSize="14">
        <ListBox.ItemContainerStyle>
          <Style TargetType="ListBoxItem">
            <Setter Property="Padding" Value="10,8"/><Setter Property="Margin" Value="0,1"/>
            <Setter Property="Template">
              <Setter.Value>
                <ControlTemplate TargetType="ListBoxItem">
                  <Border x:Name="b" CornerRadius="5" Padding="{TemplateBinding Padding}" Background="Transparent"><ContentPresenter/></Border>
                  <ControlTemplate.Triggers>
                    <Trigger Property="IsSelected" Value="True"><Setter TargetName="b" Property="Background" Value="#E6E6E6"/></Trigger>
                    <Trigger Property="IsMouseOver" Value="True"><Setter TargetName="b" Property="Background" Value="#EDEDED"/></Trigger>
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
      <TextBlock Margin="10,20,6,0" Style="{StaticResource Note}" Text="Not affiliated with Microsoft. You need a valid licence for the Windows edition you install."/>
    </StackPanel>

    <Grid Grid.Column="1" Margin="8,16,20,0">
      <!-- 0: image -->
      <ScrollViewer x:Name="Page0" VerticalScrollBarVisibility="Auto">
        <StackPanel>
          <TextBlock Text="Windows image" FontSize="24" FontWeight="SemiBold" Margin="0,0,0,12"/>
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="Official Windows 11 ISO"/>
              <TextBlock Style="{StaticResource Note}" Text="Download it from microsoft.com/software-download/windows11 (64-bit). The original is never changed." Margin="0,0,0,8"/>
              <DockPanel>
                <Button x:Name="BrowseIso" DockPanel.Dock="Right" Content="Browse..." Margin="8,0,0,0"/>
                <TextBox x:Name="IsoPath" IsReadOnly="True"/>
              </DockPanel>
            </StackPanel>
          </Border>
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="Edition"/>
              <TextBlock Style="{StaticResource Note}" Text="Pick the edition your PC is licensed for. Most laptops come with Home." Margin="0,0,0,8"/>
              <ComboBox x:Name="Edition" Padding="6,4"/>
              <TextBlock x:Name="EditionInfo" Style="{StaticResource Note}" Margin="0,6,0,0"/>
            </StackPanel>
          </Border>
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="Save the new ISO as"/>
              <DockPanel>
                <Button x:Name="BrowseOut" DockPanel.Dock="Right" Content="Change..." Margin="8,0,0,0"/>
                <TextBox x:Name="OutPath"/>
              </DockPanel>
            </StackPanel>
          </Border>
          <Border x:Name="AdkCard" Style="{StaticResource Card}" Background="#FFF4CE" BorderBrush="#F2D88C">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="One more thing to install"/>
              <TextBlock Style="{StaticResource Note}" Foreground="#3B3B3B">Writing the ISO needs Microsoft's free oscdimg tool. Install the Windows ADK and tick only "Deployment Tools", then reopen the builder.</TextBlock>
              <Button x:Name="AdkLink" Content="Open the ADK download page" HorizontalAlignment="Left" Margin="0,10,0,0"/>
            </StackPanel>
          </Border>
        </StackPanel>
      </ScrollViewer>

      <!-- 1: apps -->
      <DockPanel x:Name="Page1" Visibility="Collapsed">
        <StackPanel DockPanel.Dock="Top">
          <TextBlock Text="Apps" FontSize="24" FontWeight="SemiBold"/>
          <TextBlock Style="{StaticResource Note}" Margin="0,4,0,10" Text="Ticked apps are removed from the ISO. Most can be reinstalled later from the Microsoft Store."/>
          <StackPanel Orientation="Horizontal" Margin="0,0,0,10">
            <Button x:Name="AppsDefault" Content="Recommended"/><Button x:Name="AppsAll" Content="Tick all"/><Button x:Name="AppsNone" Content="Untick all"/>
          </StackPanel>
        </StackPanel>
        <Border Style="{StaticResource Card}"><ScrollViewer VerticalScrollBarVisibility="Auto"><UniformGrid x:Name="AppsGrid" Columns="2"/></ScrollViewer></Border>
      </DockPanel>

      <!-- 2: components -->
      <DockPanel x:Name="Page2" Visibility="Collapsed">
        <StackPanel DockPanel.Dock="Top">
          <TextBlock Text="Components" FontSize="24" FontWeight="SemiBold"/>
          <TextBlock Style="{StaticResource Note}" Margin="0,4,0,10" Text="Optional Windows parts. Ticked ones are removed; most can be added back in Settings > System > Optional features."/>
          <StackPanel Orientation="Horizontal" Margin="0,0,0,10">
            <Button x:Name="CompDefault" Content="Recommended"/><Button x:Name="CompNone" Content="Untick all"/>
          </StackPanel>
        </StackPanel>
        <Border Style="{StaticResource Card}"><ScrollViewer VerticalScrollBarVisibility="Auto"><UniformGrid x:Name="CompGrid" Columns="2"/></ScrollViewer></Border>
      </DockPanel>

      <!-- 3: privacy -->
      <ScrollViewer x:Name="Page3" Visibility="Collapsed" VerticalScrollBarVisibility="Auto">
        <StackPanel>
          <TextBlock Text="Privacy" FontSize="24" FontWeight="SemiBold" Margin="0,0,0,12"/>
          <Border Style="{StaticResource Card}"><StackPanel x:Name="PrivacyPanel"/></Border>
        </StackPanel>
      </ScrollViewer>

      <!-- 4: performance and desktop -->
      <ScrollViewer x:Name="Page4" Visibility="Collapsed" VerticalScrollBarVisibility="Auto">
        <StackPanel>
          <TextBlock Text="Performance and desktop" FontSize="24" FontWeight="SemiBold" Margin="0,0,0,12"/>
          <Border Style="{StaticResource Card}"><StackPanel><TextBlock Style="{StaticResource H}" Text="Performance"/><StackPanel x:Name="PerfPanel"/></StackPanel></Border>
          <Border Style="{StaticResource Card}"><StackPanel><TextBlock Style="{StaticResource H}" Text="Desktop"/><StackPanel x:Name="DesktopPanel"/></StackPanel></Border>
          <Border Style="{StaticResource Card}"><StackPanel><TextBlock Style="{StaticResource H}" Text="Disk space"/><StackPanel x:Name="ImagePanel"/></StackPanel></Border>
        </StackPanel>
      </ScrollViewer>

      <!-- 5: security and updates -->
      <ScrollViewer x:Name="Page5" Visibility="Collapsed" VerticalScrollBarVisibility="Auto">
        <StackPanel>
          <TextBlock Text="Security and updates" FontSize="24" FontWeight="SemiBold" Margin="0,0,0,12"/>
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="Windows Defender antivirus"/>
              <RadioButton x:Name="DefKeep" GroupName="def" Content="Keep it on (recommended)" IsChecked="True"/>
              <RadioButton x:Name="DefOff" GroupName="def" Content="Turn it off"/>
              <TextBlock Style="{StaticResource Note}" Foreground="#A4262C" Margin="24,2,0,0" Text="Off means NO antivirus at all. QuantOS Settings (in Start) can switch it back on later. Saves memory and speeds up file-heavy work. Only for people who know what they run."/>
            </StackPanel>
          </Border>
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="Windows Update"/>
              <RadioButton x:Name="UpdAuto" GroupName="upd" Content="Automatic (recommended)" IsChecked="True"/>
              <RadioButton x:Name="UpdManual" GroupName="upd" Content="Manual: only when I click Check for updates"/>
              <TextBlock Style="{StaticResource Note}" Margin="24,2,0,0" Text="With manual updates, security fixes stop arriving unless you check yourself. You can switch later with the tools in C:\Program Files\QuantOS\Tools."/>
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
        <StackPanel>
          <TextBlock Text="Setup and extras" FontSize="24" FontWeight="SemiBold" Margin="0,0,0,12"/>
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="Your account"/>
              <TextBlock Style="{StaticResource Note}" Margin="0,0,0,8" Text="Setup creates this local account (no Microsoft account needed). You choose its password at the first sign-in."/>
              <TextBox x:Name="UserName" Width="260" HorizontalAlignment="Left" Text="User"/>
            </StackPanel>
          </Border>
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="Older PCs"/>
              <CheckBox x:Name="HwBypass" IsChecked="True" Content="Install on PCs without TPM 2.0, Secure Boot or a supported CPU"/>
              <TextBlock Style="{StaticResource Note}" Margin="24,0,0,0" Text="Microsoft doesn't support Windows 11 on such PCs and may not offer them feature updates."/>
            </StackPanel>
          </Border>
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock Style="{StaticResource H}" Text="QuantOS file manager (beta)"/>
              <CheckBox x:Name="FileMgr" Content="Open folders, drives and Win+E in the QuantOS file manager"/>
              <TextBlock x:Name="FileMgrNote" Style="{StaticResource Note}" Margin="24,0,0,0" Text="About 10x faster than File Explorer and about 4 MB of RAM when idle. Copying, menus and Properties are Windows' own. Turn it off any time with files-off.cmd."/>
            </StackPanel>
          </Border>
        </StackPanel>
      </ScrollViewer>

      <!-- 7: build -->
      <DockPanel x:Name="Page7" Visibility="Collapsed">
        <StackPanel DockPanel.Dock="Top">
          <TextBlock Text="Build" FontSize="24" FontWeight="SemiBold" Margin="0,0,0,12"/>
          <Border Style="{StaticResource Card}">
            <StackPanel>
              <TextBlock x:Name="Summary" TextWrapping="Wrap" LineHeight="22"/>
              <StackPanel Orientation="Horizontal" Margin="0,14,0,0">
                <Button x:Name="BuildBtn" Style="{StaticResource Accent}" Content="Build ISO"/>
                <Button x:Name="CancelBtn" Content="Cancel build" IsEnabled="False"/>
                <Button x:Name="OpenOut" Content="Open folder" Visibility="Collapsed"/>
                <Button x:Name="SaveCfg" Content="Save settings..."/>
                <Button x:Name="LoadCfg" Content="Load settings..."/>
              </StackPanel>
              <ProgressBar x:Name="Progress" Height="6" Margin="0,14,0,0" Maximum="9" Foreground="#0067C0" Background="#E6E6E6" BorderThickness="0"/>
              <TextBlock x:Name="Status" Style="{StaticResource Note}" Margin="0,6,0,0" Text="Takes 20-40 minutes. Keep the PC awake."/>
            </StackPanel>
          </Border>
        </StackPanel>
        <Border Style="{StaticResource Card}" Padding="2">
          <TextBox x:Name="Log" IsReadOnly="True" BorderThickness="0" FontFamily="Cascadia Mono, Consolas" FontSize="12" VerticalScrollBarVisibility="Auto" HorizontalScrollBarVisibility="Auto" TextWrapping="NoWrap"/>
        </Border>
      </DockPanel>
    </Grid>

    <StackPanel Grid.Row="1" Grid.Column="1" Orientation="Horizontal" HorizontalAlignment="Right" Margin="0,8,20,16">
      <Button x:Name="BackBtn" Content="Back"/>
      <Button x:Name="NextBtn" Style="{StaticResource Accent}" Content="Next" Margin="0"/>
    </StackPanel>
  </Grid>
</Window>
'@

try {
  $win = [Windows.Markup.XamlReader]::Load((New-Object System.Xml.XmlNodeReader $xaml))
} catch { Show-Error "Could not open the builder window:`n$_"; exit 1 }
$ui = @{}
$xaml.SelectNodes('//*[@*[local-name()="Name"]]') | ForEach-Object { $n = $_.GetAttribute('Name', 'http://schemas.microsoft.com/winfx/2006/xaml'); $ui[$n] = $win.FindName($n) }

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
  $cb = New-Object System.Windows.Controls.CheckBox -Property @{ Content = $t.Name; IsChecked = [bool]$t.Default; FontWeight = 'SemiBold' }
  $panelFor[$t.Group].Children.Add($cb) | Out-Null
  if ($t.Info) {
    $tb = New-Object System.Windows.Controls.TextBlock -Property @{ Text = $t.Info; TextWrapping = 'Wrap'; Margin = '24,0,0,8'; FontSize = 12.5 }
    $tb.Foreground = [System.Windows.Media.Brushes]::DimGray
    $panelFor[$t.Group].Children.Add($tb) | Out-Null
  }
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
function Show-Page([int]$i) {
  for ($k = 0; $k -lt $pages.Count; $k++) { $pages[$k].Visibility = if ($k -eq $i) { 'Visible' } else { 'Collapsed' } }
  $ui.BackBtn.IsEnabled = $i -gt 0
  $ui.NextBtn.Visibility = if ($i -lt 7) { 'Visible' } else { 'Collapsed' }
  if ($i -eq 7) { Update-Summary }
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

function Update-Summary {
  $s = Get-Settings
  $on = @($catalog.Tweaks | Where-Object { $s.Tweaks[$_.Id] } | ForEach-Object Name)
  $lines = @(
    "ISO:  $(if ($s.Iso) { $s.Iso } else { '(not chosen yet: see Windows image)' })",
    "Edition:  $(if ($s.Edition) { $s.Edition } else { '(not chosen)' })      Account:  $($s.UserName)",
    "Removing $($s.Apps.Count) apps and $($s.Components.Count) components; $($on.Count) of $($catalog.Tweaks.Count) settings on.",
    "Defender: $(if ($s.Defender -eq 'Off') { 'OFF (no antivirus)' } else { 'on' })     Updates: $($s.Updates.ToLower())     Search: $(@{Full='full';NoIndexer='no indexing';Off='off'}[$s.Search])     File manager: $(if ($s.FileManager) { 'yes' } else { 'no' })",
    "Saved as:  $($s.Output)"
  )
  $ui.Summary.Text = $lines -join "`n"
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
    if ($m.Count) { $last = $m[$m.Count - 1]; $ui.Progress.Value = [int]$last.Groups[1].Value - 0.5; $ui.Status.Text = "Step $($last.Groups[1].Value) of $($last.Groups[2].Value): $($last.Groups[3].Value)" }
  }
  if ($script:proc -and $script:proc.HasExited) {
    $timer.Stop()
    $t = Read-Log
    if ($t -match '\[DONE\]') {
      $ui.Progress.Value = 9; $ui.Status.Text = "Done: $($ui.OutPath.Text)"; $ui.OpenOut.Visibility = 'Visible'
      [System.Windows.MessageBox]::Show("Your ISO is ready:`n$($ui.OutPath.Text)`n`nWrite it to a USB stick with Rufus, or boot it in a VM.", 'QuantOS Builder', 'OK', 'Information') | Out-Null
    } else {
      $err = [regex]::Match($t, '\[FAILED\] ([^\r\n]+)').Groups[1].Value
      $ui.Status.Text = if ($script:cancelled) { 'Cancelled. The next build cleans up automatically.' } elseif ($err) { "Failed: $err" } else { 'The build stopped. See the log above.' }
    }
    $ui.BuildBtn.IsEnabled = $true; $ui.CancelBtn.IsEnabled = $false; $ui.Nav.IsEnabled = $true; $ui.LoadCfg.IsEnabled = $true
  }
})

$ui.BuildBtn.Add_Click({
  $s = Get-Settings
  $problems = @()
  if (-not $s.Iso) { $problems += 'Choose your Windows 11 ISO (Windows image page).' }
  if (-not $s.Edition) { $problems += 'Choose an edition (Windows image page).' }
  if (-not $s.Output) { $problems += 'Choose where to save the new ISO.' }
  elseif (-not (Test-Path (Split-Path $s.Output))) { $problems += "The folder for the new ISO doesn't exist." }
  if ($s.Output -and $s.Iso -and $s.Output -eq $s.Iso) { $problems += "The new ISO can't replace the original." }
  if ($s.UserName -notmatch '^[A-Za-z0-9][A-Za-z0-9._-]{0,19}$' -or $s.UserName -in 'Administrator', 'Guest') { $problems += 'Account name: letters, digits, . _ - only, up to 20 characters (Setup and extras page).' }
  if (-not $oscdimg) { $problems += 'Install the Windows ADK Deployment Tools first (Windows image page).' }
  if ((Get-PSDrive ($env:SystemDrive.TrimEnd(':'))).Free -lt 20GB) { $problems += "Free up space: the build needs about 20 GB on $env:SystemDrive." }
  if ($problems) { Show-Error ("Before building:`n`n- " + ($problems -join "`n- ")); return }
  if ($s.Defender -eq 'Off') {
    $r = [System.Windows.MessageBox]::Show("You chose to turn Windows Defender off.`n`nPCs installed from this ISO will have NO antivirus until you switch it back on in QuantOS Settings (in Start).`n`nBuild anyway?", 'QuantOS Builder', 'YesNo', 'Warning', 'No')
    if ($r -ne 'Yes') { return }
  }
  if ($s.Apps -contains 'Microsoft.WindowsStore') {
    $r = [System.Windows.MessageBox]::Show("You chose to remove the Microsoft Store. You won't be able to install or reinstall Store apps.`n`nBuild anyway?", 'QuantOS Builder', 'YesNo', 'Warning', 'No')
    if ($r -ne 'Yes') { return }
  }
  $dir = Join-Path $env:LOCALAPPDATA 'QuantOSBuilder'
  New-Item -ItemType Directory -Force $dir | Out-Null
  $cfgFile = Join-Path $dir 'last-settings.json'
  $s | ConvertTo-Json -Depth 4 | Set-Content $cfgFile -Encoding UTF8
  $script:logFile = Join-Path $dir 'build-output.txt'
  Remove-Item $script:logFile -ErrorAction SilentlyContinue
  $script:lastLen = -1; $script:cancelled = $false
  $cmd = "& '$((Join-Path $here 'build.ps1').Replace("'", "''"))' -Config '$($cfgFile.Replace("'", "''"))' *> '$($script:logFile.Replace("'", "''"))'"
  $script:proc = Start-Process powershell -WindowStyle Hidden -PassThru -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-Command', $cmd
  $ui.Log.Text = ''; $ui.Progress.Value = 0; $ui.Status.Text = 'Starting...'; $ui.OpenOut.Visibility = 'Collapsed'
  $ui.BuildBtn.IsEnabled = $false; $ui.CancelBtn.IsEnabled = $true; $ui.Nav.IsEnabled = $false; $ui.LoadCfg.IsEnabled = $false
  $timer.Start()
})
$ui.CancelBtn.Add_Click({
  if (-not $script:proc -or $script:proc.HasExited) { return }
  $r = [System.Windows.MessageBox]::Show('Stop the build? Nothing is written; the next build cleans up the half-done work.', 'QuantOS Builder', 'YesNo', 'Question', 'No')
  if ($r -eq 'Yes') { $script:cancelled = $true; & taskkill.exe /T /F /PID $script:proc.Id | Out-Null }
})
$ui.OpenOut.Add_Click({ Start-Process explorer.exe "/select,`"$($ui.OutPath.Text)`"" })
$win.Add_Closing({
  param($sender, $e)
  if ($script:proc -and -not $script:proc.HasExited) {
    $r = [System.Windows.MessageBox]::Show('A build is running. Stop it and close?', 'QuantOS Builder', 'YesNo', 'Warning', 'No')
    if ($r -ne 'Yes') { $e.Cancel = $true; return }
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
