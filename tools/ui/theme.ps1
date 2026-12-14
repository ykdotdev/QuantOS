# theme.ps1 - the QuantOS look, shared by QuantOS Builder and the first sign-in screen.
# Black and white, Geist, pill buttons, and a slow wave of text characters behind the window.
# Colours follow the Windows light/dark setting. Amber is only used for warnings.
# Dot-source it, then: $win = New-UiWindow $xaml. In the XAML, @name@ is a colour below.
Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase

$script:uiDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$fontUri = (New-Object Uri ((Join-Path $script:uiDir 'fonts') + '\')).AbsoluteUri
$light = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' -ErrorAction SilentlyContinue).AppsUseLightTheme -ne 0
if ($env:QUANTOS_THEME) { $light = $env:QUANTOS_THEME -eq 'light' }   # for screenshots and tests
$script:uiLight = $light
$script:ui_ = if ($light) {
  @{ canvas = '#F2F2F1'; surface = '#FFFFFF'; sunken = '#E6E6E5'; field = '#FFFFFF'; edge = '#8A8A8A'; line = '#DCDCDA'
     ink = '#0A0A0A'; ink2 = '#3D3D3D'; muted = '#636363'; on = '#FFFFFF'; amber = '#7A4F0E'; amberwash = '#F7EEDD' }
} else {
  @{ canvas = '#000000'; surface = '#111111'; sunken = '#1E1E1E'; field = '#0A0A0A'; edge = '#6A6A6A'; line = '#262626'
     ink = '#F5F5F5'; ink2 = '#C4C4C4'; muted = '#8E8E8E'; on = '#000000'; amber = '#E3B66A'; amberwash = '#1C1810' }
}
# High contrast: use the person's own colours and leave the wave out
$script:uiContrast = [Windows.SystemParameters]::HighContrast -or $env:QUANTOS_THEME -eq 'contrast'
if ($script:uiContrast) {
  $sc = [Windows.SystemColors]
  $bg = "$($sc::WindowColor)"; $fg = "$($sc::WindowTextColor)"
  if ($env:QUANTOS_THEME -eq 'contrast') { $bg = '#FF000000'; $fg = '#FFFFFFFF' }
  $bg = '#' + $bg.Substring(3); $fg = '#' + $fg.Substring(3)
  foreach ($k in 'canvas', 'surface', 'sunken', 'field', 'on', 'amberwash') { $script:ui_[$k] = $bg }
  foreach ($k in 'edge', 'line', 'ink', 'ink2', 'muted', 'amber') { $script:ui_[$k] = $fg }
}
# Text size from Windows Settings > Accessibility (100 to 225 %). Headings grow less than body text.
$script:uiText = 1.0
$tsf = (Get-ItemProperty 'HKCU:\Software\Microsoft\Accessibility' -ErrorAction SilentlyContinue).TextScaleFactor
if ($env:QUANTOS_TEXT) { $tsf = $env:QUANTOS_TEXT }
if ($tsf) { $script:uiText = [Math]::Max(1.0, [Math]::Min(2.25, [double]$tsf / 100)) }
function Get-UiSize([double]$n) { [Math]::Round($n * $(if ($n -gt 24) { 1 + ($script:uiText - 1) * 0.35 } else { $script:uiText }), 1) }
$script:ui_.font = "${fontUri}#Geist, Segoe UI Variable Text, Segoe UI"
$script:ui_.mono = "${fontUri}#Geist Mono, Cascadia Mono, Consolas"

if (-not ('QuantOSUi.WaveField' -as [type])) {
  $dll = Join-Path $script:uiDir 'wave.dll'
  if (Test-Path $dll) { Add-Type -Path $dll }
  else { Add-Type -TypeDefinition ([IO.File]::ReadAllText((Join-Path $script:uiDir 'wave.cs'))) -ReferencedAssemblies PresentationFramework, PresentationCore, WindowsBase, System.Xaml }
}

$script:uiStyles = @'
    <Style x:Key="Focus"><Setter Property="Control.Template"><Setter.Value><ControlTemplate>
      <Rectangle Margin="-4" StrokeThickness="2" Stroke="@ink@" RadiusX="14" RadiusY="14"/></ControlTemplate></Setter.Value></Setter></Style>
    <Style x:Key="FocusPill"><Setter Property="Control.Template"><Setter.Value><ControlTemplate>
      <Rectangle Margin="-4" StrokeThickness="2" Stroke="@ink@" RadiusX="24" RadiusY="24"/></ControlTemplate></Setter.Value></Setter></Style>
    <Style TargetType="Button">
      <Setter Property="FocusVisualStyle" Value="{StaticResource FocusPill}"/>
      <Setter Property="MinHeight" Value="40"/><Setter Property="Padding" Value="20,0"/><Setter Property="Margin" Value="0,0,8,0"/>
      <Setter Property="Background" Value="@surface@"/><Setter Property="Foreground" Value="@ink@"/><Setter Property="BorderBrush" Value="@edge@"/>
      <Setter Property="FontWeight" Value="Medium"/><Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template"><Setter.Value>
        <ControlTemplate TargetType="Button">
          <Border x:Name="b" Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}" BorderThickness="1" CornerRadius="20" Padding="{TemplateBinding Padding}" RenderTransformOrigin="0.5,0.5">
            <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center" RecognizesAccessKey="True"/>
          </Border>
          <ControlTemplate.Triggers>
            <Trigger Property="IsMouseOver" Value="True"><Setter TargetName="b" Property="BorderBrush" Value="@ink@"/></Trigger>
            <Trigger Property="IsPressed" Value="True"><Setter TargetName="b" Property="RenderTransform"><Setter.Value><ScaleTransform ScaleX="0.97" ScaleY="0.97"/></Setter.Value></Setter></Trigger>
            <Trigger Property="IsEnabled" Value="False"><Setter TargetName="b" Property="Opacity" Value="0.4"/></Trigger>
          </ControlTemplate.Triggers>
        </ControlTemplate>
      </Setter.Value></Setter>
    </Style>
    <Style x:Key="Accent" TargetType="Button" BasedOn="{StaticResource {x:Type Button}}">
      <Setter Property="Background" Value="@ink@"/><Setter Property="BorderBrush" Value="@ink@"/><Setter Property="Foreground" Value="@on@"/>
      <Style.Triggers><Trigger Property="IsMouseOver" Value="True"><Setter Property="Background" Value="@ink2@"/></Trigger></Style.Triggers>
    </Style>
    <Style TargetType="CheckBox">
      <Setter Property="FocusVisualStyle" Value="{StaticResource Focus}"/><Setter Property="Foreground" Value="@ink@"/>
      <Setter Property="Margin" Value="4,0,12,0"/><Setter Property="MinHeight" Value="34"/><Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template"><Setter.Value>
        <ControlTemplate TargetType="CheckBox">
          <Grid Background="Transparent"><Grid.ColumnDefinitions><ColumnDefinition Width="Auto"/><ColumnDefinition/></Grid.ColumnDefinitions>
            <Border x:Name="box" Width="20" Height="20" CornerRadius="6" BorderThickness="1.5" BorderBrush="@edge@" Background="@field@" VerticalAlignment="Center">
              <Path x:Name="tick" Data="M4,8.8 L7.2,12 L13,5.6" Stroke="@on@" StrokeThickness="2" StrokeStartLineCap="Round" StrokeEndLineCap="Round" StrokeLineJoin="Round" Visibility="Hidden"/>
            </Border>
            <ContentPresenter Grid.Column="1" Margin="12,0,0,0" VerticalAlignment="Center"/>
          </Grid>
          <ControlTemplate.Triggers>
            <Trigger Property="IsChecked" Value="True"><Setter TargetName="box" Property="Background" Value="@ink@"/><Setter TargetName="box" Property="BorderBrush" Value="@ink@"/><Setter TargetName="tick" Property="Visibility" Value="Visible"/></Trigger>
            <Trigger Property="IsMouseOver" Value="True"><Setter TargetName="box" Property="BorderBrush" Value="@ink@"/></Trigger>
            <Trigger Property="IsEnabled" Value="False"><Setter Property="Opacity" Value="0.4"/></Trigger>
          </ControlTemplate.Triggers>
        </ControlTemplate>
      </Setter.Value></Setter>
    </Style>
    <Style x:Key="Switch" TargetType="CheckBox">
      <Setter Property="FocusVisualStyle" Value="{StaticResource Focus}"/><Setter Property="Foreground" Value="@ink@"/>
      <Setter Property="MinHeight" Value="44"/><Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template"><Setter.Value>
        <ControlTemplate TargetType="CheckBox">
          <Grid Background="Transparent"><Grid.ColumnDefinitions><ColumnDefinition/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
            <ContentPresenter Margin="0,8,28,8" VerticalAlignment="Center"/>
            <Border x:Name="track" Grid.Column="1" Width="44" Height="26" CornerRadius="13" BorderThickness="1.5" BorderBrush="@edge@" Background="@field@" VerticalAlignment="Center">
              <Ellipse x:Name="knob" Width="16" Height="16" Fill="@muted@" HorizontalAlignment="Left" Margin="3.5,0"/>
            </Border>
          </Grid>
          <ControlTemplate.Triggers>
            <Trigger Property="IsChecked" Value="True"><Setter TargetName="track" Property="Background" Value="@ink@"/><Setter TargetName="track" Property="BorderBrush" Value="@ink@"/><Setter TargetName="knob" Property="Fill" Value="@on@"/><Setter TargetName="knob" Property="HorizontalAlignment" Value="Right"/></Trigger>
            <Trigger Property="IsMouseOver" Value="True"><Setter TargetName="track" Property="BorderBrush" Value="@ink@"/></Trigger>
            <Trigger Property="IsEnabled" Value="False"><Setter Property="Opacity" Value="0.4"/></Trigger>
          </ControlTemplate.Triggers>
        </ControlTemplate>
      </Setter.Value></Setter>
    </Style>
    <Style TargetType="RadioButton">
      <Setter Property="FocusVisualStyle" Value="{StaticResource Focus}"/><Setter Property="Foreground" Value="@ink@"/>
      <Setter Property="MinHeight" Value="36"/><Setter Property="Margin" Value="2,0"/><Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template"><Setter.Value>
        <ControlTemplate TargetType="RadioButton">
          <Grid Background="Transparent"><Grid.ColumnDefinitions><ColumnDefinition Width="Auto"/><ColumnDefinition/></Grid.ColumnDefinitions>
            <Border x:Name="ring" Width="20" Height="20" CornerRadius="10" BorderThickness="1.5" BorderBrush="@edge@" Background="@field@" VerticalAlignment="Center"><Ellipse x:Name="dot" Width="8" Height="8" Fill="@on@" Visibility="Hidden"/></Border>
            <ContentPresenter Grid.Column="1" Margin="12,0,0,0" VerticalAlignment="Center"/>
          </Grid>
          <ControlTemplate.Triggers>
            <Trigger Property="IsChecked" Value="True"><Setter TargetName="ring" Property="Background" Value="@ink@"/><Setter TargetName="ring" Property="BorderBrush" Value="@ink@"/><Setter TargetName="dot" Property="Visibility" Value="Visible"/></Trigger>
            <Trigger Property="IsMouseOver" Value="True"><Setter TargetName="ring" Property="BorderBrush" Value="@ink@"/></Trigger>
            <Trigger Property="IsEnabled" Value="False"><Setter Property="Opacity" Value="0.4"/></Trigger>
          </ControlTemplate.Triggers>
        </ControlTemplate>
      </Setter.Value></Setter>
    </Style>
    <Style TargetType="TextBox">
      <Setter Property="MinHeight" Value="44"/><Setter Property="Padding" Value="12,0"/><Setter Property="Foreground" Value="@ink@"/><Setter Property="CaretBrush" Value="@ink@"/><Setter Property="SelectionBrush" Value="@muted@"/>
      <Setter Property="Background" Value="@field@"/><Setter Property="BorderBrush" Value="@edge@"/><Setter Property="VerticalContentAlignment" Value="Center"/>
      <Setter Property="Template"><Setter.Value>
        <ControlTemplate TargetType="TextBox">
          <Border x:Name="b" Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}" BorderThickness="1" CornerRadius="12"><ScrollViewer x:Name="PART_ContentHost" VerticalAlignment="{TemplateBinding VerticalContentAlignment}"/></Border>
          <ControlTemplate.Triggers><Trigger Property="IsKeyboardFocused" Value="True"><Setter TargetName="b" Property="BorderBrush" Value="@ink@"/><Setter TargetName="b" Property="BorderThickness" Value="2"/></Trigger></ControlTemplate.Triggers>
        </ControlTemplate>
      </Setter.Value></Setter>
    </Style>
    <Style TargetType="PasswordBox">
      <Setter Property="MinHeight" Value="48"/><Setter Property="Padding" Value="14,0"/><Setter Property="Foreground" Value="@ink@"/><Setter Property="CaretBrush" Value="@ink@"/><Setter Property="SelectionBrush" Value="@muted@"/>
      <Setter Property="Background" Value="@field@"/><Setter Property="BorderBrush" Value="@edge@"/><Setter Property="VerticalContentAlignment" Value="Center"/>
      <Setter Property="Template"><Setter.Value>
        <ControlTemplate TargetType="PasswordBox">
          <Border x:Name="b" Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}" BorderThickness="1" CornerRadius="14"><ScrollViewer x:Name="PART_ContentHost" VerticalAlignment="Center"/></Border>
          <ControlTemplate.Triggers><Trigger Property="IsKeyboardFocused" Value="True"><Setter TargetName="b" Property="BorderBrush" Value="@ink@"/><Setter TargetName="b" Property="BorderThickness" Value="2"/></Trigger></ControlTemplate.Triggers>
        </ControlTemplate>
      </Setter.Value></Setter>
    </Style>
    <Style TargetType="ComboBoxItem">
      <Setter Property="Foreground" Value="@ink@"/>
      <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ComboBoxItem">
        <Border x:Name="b" CornerRadius="8" Padding="12,9" Background="Transparent"><ContentPresenter/></Border>
        <ControlTemplate.Triggers><Trigger Property="IsHighlighted" Value="True"><Setter TargetName="b" Property="Background" Value="@sunken@"/></Trigger><Trigger Property="IsSelected" Value="True"><Setter Property="FontWeight" Value="SemiBold"/></Trigger></ControlTemplate.Triggers>
      </ControlTemplate></Setter.Value></Setter>
    </Style>
    <Style TargetType="ComboBox">
      <Setter Property="FocusVisualStyle" Value="{StaticResource Focus}"/><Setter Property="MinHeight" Value="44"/><Setter Property="Foreground" Value="@ink@"/><Setter Property="MaxDropDownHeight" Value="320"/>
      <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ComboBox"><Grid>
        <ToggleButton x:Name="tb" Focusable="False" ClickMode="Press" Cursor="Hand" IsChecked="{Binding IsDropDownOpen, Mode=TwoWay, RelativeSource={RelativeSource TemplatedParent}}">
          <ToggleButton.Template><ControlTemplate TargetType="ToggleButton">
            <Border x:Name="b" Background="@field@" BorderBrush="@edge@" BorderThickness="1" CornerRadius="12"><Path Data="M0,0 L5,5 L10,0" Stroke="@ink@" StrokeThickness="1.6" HorizontalAlignment="Right" VerticalAlignment="Center" Margin="0,0,16,0"/></Border>
            <ControlTemplate.Triggers><Trigger Property="IsMouseOver" Value="True"><Setter TargetName="b" Property="BorderBrush" Value="@ink@"/></Trigger></ControlTemplate.Triggers>
          </ControlTemplate></ToggleButton.Template>
        </ToggleButton>
        <ContentPresenter Margin="14,0,40,0" VerticalAlignment="Center" IsHitTestVisible="False" Content="{TemplateBinding SelectionBoxItem}"/>
        <Popup x:Name="PART_Popup" AllowsTransparency="True" Placement="Bottom" VerticalOffset="6" IsOpen="{TemplateBinding IsDropDownOpen}" Focusable="False">
          <Border Background="@surface@" BorderBrush="@edge@" BorderThickness="1" CornerRadius="14" Padding="6" MinWidth="{TemplateBinding ActualWidth}" MaxHeight="{TemplateBinding MaxDropDownHeight}"><ScrollViewer VerticalScrollBarVisibility="Auto"><ItemsPresenter/></ScrollViewer></Border>
        </Popup>
      </Grid></ControlTemplate></Setter.Value></Setter>
    </Style>
    <Style x:Key="Seg" TargetType="RadioButton">
      <Setter Property="FocusVisualStyle" Value="{StaticResource FocusPill}"/><Setter Property="Foreground" Value="@ink2@"/>
      <Setter Property="MinHeight" Value="34"/><Setter Property="Padding" Value="16,0"/><Setter Property="Cursor" Value="Hand"/><Setter Property="FontWeight" Value="Medium"/>
      <Setter Property="Template"><Setter.Value>
        <ControlTemplate TargetType="RadioButton">
          <Border x:Name="b" CornerRadius="17" Background="Transparent" BorderThickness="1" BorderBrush="Transparent" Padding="{TemplateBinding Padding}"><ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/></Border>
          <ControlTemplate.Triggers>
            <Trigger Property="IsMouseOver" Value="True"><Setter TargetName="b" Property="BorderBrush" Value="@edge@"/></Trigger>
            <Trigger Property="IsChecked" Value="True"><Setter TargetName="b" Property="Background" Value="@ink@"/><Setter Property="Foreground" Value="@on@"/></Trigger>
            <Trigger Property="IsEnabled" Value="False"><Setter Property="Opacity" Value="0.4"/></Trigger>
          </ControlTemplate.Triggers>
        </ControlTemplate>
      </Setter.Value></Setter>
    </Style>
    <Style x:Key="Thumb" TargetType="Thumb"><Setter Property="Template"><Setter.Value><ControlTemplate TargetType="Thumb"><Border Background="@edge@" CornerRadius="3" Margin="3"/></ControlTemplate></Setter.Value></Setter></Style>
    <Style x:Key="Page" TargetType="RepeatButton"><Setter Property="Focusable" Value="False"/><Setter Property="Template"><Setter.Value><ControlTemplate TargetType="RepeatButton"><Border Background="Transparent"/></ControlTemplate></Setter.Value></Setter></Style>
    <Style TargetType="ScrollBar">
      <Setter Property="Width" Value="12"/><Setter Property="MinWidth" Value="12"/>
      <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ScrollBar"><Track x:Name="PART_Track" IsDirectionReversed="True">
        <Track.DecreaseRepeatButton><RepeatButton Command="ScrollBar.PageUpCommand" Style="{StaticResource Page}"/></Track.DecreaseRepeatButton>
        <Track.IncreaseRepeatButton><RepeatButton Command="ScrollBar.PageDownCommand" Style="{StaticResource Page}"/></Track.IncreaseRepeatButton>
        <Track.Thumb><Thumb Style="{StaticResource Thumb}"/></Track.Thumb></Track></ControlTemplate></Setter.Value></Setter>
      <Style.Triggers><Trigger Property="Orientation" Value="Horizontal"><Setter Property="Width" Value="Auto"/><Setter Property="Height" Value="12"/><Setter Property="MinHeight" Value="12"/>
        <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ScrollBar"><Track x:Name="PART_Track">
          <Track.DecreaseRepeatButton><RepeatButton Command="ScrollBar.PageLeftCommand" Style="{StaticResource Page}"/></Track.DecreaseRepeatButton>
          <Track.IncreaseRepeatButton><RepeatButton Command="ScrollBar.PageRightCommand" Style="{StaticResource Page}"/></Track.IncreaseRepeatButton>
          <Track.Thumb><Thumb Style="{StaticResource Thumb}"/></Track.Thumb></Track></ControlTemplate></Setter.Value></Setter></Trigger></Style.Triggers>
    </Style>
    <Style TargetType="ProgressBar"><Setter Property="Height" Value="4"/><Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ProgressBar">
      <Grid><Border x:Name="PART_Track" Background="@line@" CornerRadius="2"/><Border x:Name="PART_Indicator" Background="@ink@" CornerRadius="2" HorizontalAlignment="Left"/></Grid></ControlTemplate></Setter.Value></Setter></Style>
    <Style TargetType="ToolTip"><Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ToolTip">
      <Border Background="@ink@" CornerRadius="8" Padding="10,6"><ContentPresenter TextBlock.Foreground="@on@" TextBlock.FontSize="12"/></Border></ControlTemplate></Setter.Value></Setter></Style>
    <Style x:Key="Card" TargetType="Border"><Setter Property="Background" Value="@surface@"/><Setter Property="CornerRadius" Value="22"/><Setter Property="BorderBrush" Value="@line@"/><Setter Property="BorderThickness" Value="1"/><Setter Property="Padding" Value="24,20"/><Setter Property="Margin" Value="0,0,0,12"/></Style>
    <Style x:Key="H" TargetType="TextBlock"><Setter Property="FontSize" Value="16"/><Setter Property="FontWeight" Value="SemiBold"/><Setter Property="Foreground" Value="@ink@"/><Setter Property="Margin" Value="0,0,0,6"/></Style>
    <Style x:Key="Note" TargetType="TextBlock"><Setter Property="Foreground" Value="@muted@"/><Setter Property="TextWrapping" Value="Wrap"/><Setter Property="FontSize" Value="13"/><Setter Property="LineHeight" Value="19"/></Style>
    <Style x:Key="Warn" TargetType="TextBlock" BasedOn="{StaticResource Note}"><Setter Property="Foreground" Value="@amber@"/></Style>
'@
# the QuantOS mark: a ring with a wave leaving it
$script:uiMark = '<Viewbox Width="{0}" Height="{0}"><Grid Width="32" Height="32"><Border CornerRadius="9" Background="@ink@"/><Path Data="M16,7.5 A8.5,8.5 0 1 0 24.5,16 A8.5,8.5 0 0 0 16,7.5 M12.5,16.5 C14.5,13.5 16.5,13.5 18,16.5 S22,21 25,23.5" Stroke="@on@" StrokeThickness="2.6" StrokeStartLineCap="Round" StrokeEndLineCap="Round"/></Grid></Viewbox>'

function Expand-Ui([string]$x) {
  $x = [regex]::Replace($x, '<!--mark (\d+)-->', { param($m) $script:uiMark -f $m.Groups[1].Value })
  $x = $x.Replace('<!--styles-->', $script:uiStyles)
  $x = [regex]::Replace($x, '((?:FontSize|LineHeight)(?:" Value)?=")([\d.]+)"', { param($m) $m.Groups[1].Value + (Get-UiSize ([double]$m.Groups[2].Value)).ToString([Globalization.CultureInfo]::InvariantCulture) + '"' })
  foreach ($k in $script:ui_.Keys) { $x = $x.Replace("@$k@", $script:ui_[$k]) }
  $x
}
function Get-UiBrush([string]$name) { (New-Object Windows.Media.BrushConverter).ConvertFromString($script:ui_[$name]) }

# Loads a window: styles, colours, matching title bar. A Border named "Wave" gets the moving field (returned in $win.Tag).
function New-UiWindow([string]$xaml) {
  $w = [Windows.Markup.XamlReader]::Parse((Expand-Ui $xaml))
  $waveHost = $w.FindName('Wave')
  if ($waveHost) {
    if ($script:uiContrast) { $waveHost.Visibility = 'Collapsed' }
    $f = New-Object QuantOSUi.WaveField (New-Object Windows.Media.FontFamily $script:ui_.mono), (Get-UiBrush 'ink')
    $f.Opacity = if ($script:uiLight) { 0.2 } else { 0.26 }
    $waveHost.Child = $f; $w.Tag = $f
  }
  # our own icon in the title bar and taskbar instead of PowerShell's
  $m = [Windows.Markup.XamlReader]::Parse((Expand-Ui '<!--mark 64-->').Replace('<Viewbox ', '<Viewbox xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" '))
  $m.Measure((New-Object Windows.Size 64, 64)); $m.Arrange((New-Object Windows.Rect 0, 0, 64, 64)); $m.UpdateLayout()
  $bmp = New-Object Windows.Media.Imaging.RenderTargetBitmap 64, 64, 96, 96, ([Windows.Media.PixelFormats]::Pbgra32)
  $bmp.Render($m); $w.Icon = $bmp
  $w.Add_SourceInitialized({
    param($s, $e)
    $c = $script:ui_.canvas
    $bgr = [Convert]::ToInt32($c.Substring(5, 2) + $c.Substring(3, 2) + $c.Substring(1, 2), 16)
    try { [QuantOSUi.Dwm]::Style((New-Object Windows.Interop.WindowInteropHelper $s).Handle, (-not $script:uiLight), $bgr) } catch {}
  })
  $w
}

# A question with two named answers. Returns $true only for the action; Esc, Enter and closing mean no.
function Show-UiQuestion($owner, [string]$title, [string]$text, [string]$action, [string]$cancel) {
  $d = New-UiWindow @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Width="480" SizeToContent="Height" ResizeMode="NoResize" ShowInTaskbar="False" WindowStartupLocation="CenterOwner" Background="@canvas@" Foreground="@ink@" FontFamily="@font@" FontSize="14.5" UseLayoutRounding="True">
  <Window.Resources>
<!--styles-->
  </Window.Resources>
  <StackPanel Margin="28,20,28,28" Background="@canvas@">
    <TextBlock x:Name="T" FontSize="22" FontWeight="Medium" TextWrapping="Wrap" AutomationProperties.HeadingLevel="Level1"/>
    <TextBlock x:Name="B" Foreground="@ink2@" TextWrapping="Wrap" Margin="0,10,0,24"/>
    <WrapPanel HorizontalAlignment="Right"><Button x:Name="Act"/><Button x:Name="No" Style="{StaticResource Accent}" IsCancel="True" IsDefault="True" Margin="0"/></WrapPanel>
  </StackPanel>
</Window>
'@
  $d.Title = $title; $d.FindName('T').Text = $title; $d.FindName('B').Text = $text
  $d.FindName('Act').Content = $action; $d.FindName('No').Content = $cancel
  if ($owner) { $d.Owner = $owner }
  $d.FindName('Act').Add_Click({ [Windows.Window]::GetWindow($this).DialogResult = $true })
  $d.Add_ContentRendered({ [void]$this.FindName('No').Focus() })
  [bool]$d.ShowDialog()
}
