# set-password.ps1 - asks you to set a password for this account. QuantOS shows it once, at the first
# desktop, because setup creates the account without one. Run it again any time from this folder.
Add-Type -AssemblyName PresentationFramework
[xml]$x = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Title="QuantOS" Width="420" SizeToContent="Height"
        WindowStartupLocation="CenterScreen" ResizeMode="NoResize" Topmost="True" FontFamily="Segoe UI Variable Text, Segoe UI" FontSize="14">
  <StackPanel Margin="24">
    <TextBlock Text="Set a password for this PC" FontSize="20" FontWeight="SemiBold" Margin="0,0,0,8"/>
    <TextBlock TextWrapping="Wrap" Foreground="#5C5C5C" Margin="0,0,0,14">Your account has no password yet, so anyone can open this PC and your files. Choose one you will remember.</TextBlock>
    <TextBlock Text="Password"/>
    <PasswordBox Name="P1" Padding="6,4" Margin="0,4,0,10"/>
    <TextBlock Text="Type it again"/>
    <PasswordBox Name="P2" Padding="6,4" Margin="0,4,0,6"/>
    <TextBlock Name="Msg" Foreground="#A4262C" TextWrapping="Wrap" Margin="0,0,0,10"/>
    <StackPanel Orientation="Horizontal" HorizontalAlignment="Right">
      <Button Name="Later" Content="Not now" Padding="16,6" Margin="0,0,8,0"/>
      <Button Name="Ok" Content="Set password" Padding="16,6" IsDefault="True" Background="#0067C0" Foreground="White"/>
    </StackPanel>
  </StackPanel>
</Window>
'@
$w = [Windows.Markup.XamlReader]::Load((New-Object System.Xml.XmlNodeReader $x))
$p1 = $w.FindName('P1'); $p2 = $w.FindName('P2'); $msg = $w.FindName('Msg')
$w.FindName('Later').Add_Click({ $w.Close() })
$w.FindName('Ok').Add_Click({
  if ($p1.Password.Length -lt 4) { $msg.Text = 'Use at least 4 characters.'; return }
  if ($p1.Password -ne $p2.Password) { $msg.Text = "The two passwords don't match."; return }
  try {
    # ADSI keeps the password off any command line
    $u = [ADSI]"WinNT://./$env:USERNAME,user"
    $u.SetPassword($p1.Password)
    $u.UserFlags.Value = $u.UserFlags.Value -band (-bnot 0x20)   # clear "password not required"
    $u.SetInfo()
    [System.Windows.MessageBox]::Show('Password set. Use it the next time you sign in.', 'QuantOS') | Out-Null
    $w.Close()
  } catch { $msg.Text = "Windows didn't accept it: $($_.Exception.InnerException.Message)" }
})
$w.Add_ContentRendered({ $p1.Focus() | Out-Null })
[void]$w.ShowDialog()
