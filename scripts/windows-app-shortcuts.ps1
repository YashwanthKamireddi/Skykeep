# Optional per-app Start menu shortcuts and notification identities.
param([string]$App = (Join-Path $env:LOCALAPPDATA "Skykeep"))
$ErrorActionPreference = "Stop"
$exe = Join-Path $App "skykeep.exe"
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw "skykeep.exe was not found in $App" }
$App = (Resolve-Path -LiteralPath $App).ProviderPath
$exe = Join-Path $App "skykeep.exe"
$base = "io.github.yashwanthkamireddi.Skykeep"
$menu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"

if (-not ("Aumid" -as [type])) {
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
[ComImport, Guid("00021401-0000-0000-C000-000000000046")] class CShellLink {}
[ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99")]
interface IPropertyStore {
  int GetCount(out uint c); int GetAt(uint i, out PropertyKey k); int GetValue(ref PropertyKey k, out PropVariant v);
  int SetValue(ref PropertyKey k, ref PropVariant v); int Commit();
}
[StructLayout(LayoutKind.Sequential, Pack = 4)] public struct PropertyKey { public Guid fmtid; public uint pid; }
[StructLayout(LayoutKind.Explicit)] public struct PropVariant { [FieldOffset(0)] public ushort vt; [FieldOffset(8)] public IntPtr p; }
public static class Aumid {
  public static void Set(string lnk, string id) {
    var link = new CShellLink();
    ((IPersistFile)link).Load(lnk, 2);
    var store = (IPropertyStore)link;
    var key = new PropertyKey { fmtid = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), pid = 5 };
    var v = new PropVariant { vt = 31, p = Marshal.StringToCoTaskMemUni(id) };
    if (store.SetValue(ref key, ref v) != 0 || store.Commit() != 0) throw new Exception("AUMID");
    ((IPersistFile)link).Save(lnk, true);
    Marshal.FreeCoTaskMem(v.p);
  }
}
"@
}

$sh = New-Object -ComObject WScript.Shell
function Make($name, $arguments, $icon, $id) {
    $path = Join-Path $menu "$name.lnk"
    $lnk = $sh.CreateShortcut($path)
    $lnk.TargetPath = $exe
    $lnk.Arguments = $arguments
    $lnk.WorkingDirectory = $App
    if ($icon -and (Test-Path -LiteralPath $icon -PathType Leaf)) { $lnk.IconLocation = "$icon,0" }
    $lnk.Save()
    [Aumid]::Set($path, $id)
    "  $name -> $id"
}

Make "Skykeep" "" $null $base
Make "Nueva nota" "--new-note-window" (Join-Path $App "icons\notes.ico") "$base.Notes"
foreach ($a in @(
    @{ Name = "Notas";         Key = "notes";     App = "Notes";     Ico = "notes" },
    @{ Name = "Recordatorios"; Key = "reminders"; App = "Reminders"; Ico = "reminders" },
    @{ Name = "Calendario";    Key = "calendar";  App = "Calendar";  Ico = "calendar" },
    @{ Name = "Contactos";     Key = "contacts";  App = "Contacts";  Ico = "contacts" },
    @{ Name = "Fotos";         Key = "photos";    App = "Photos";    Ico = "photos" },
    @{ Name = "Drive";         Key = "drive";     App = "Drive";     Ico = "drive" }
)) {
    Make $a.Name "--app $($a.Key)" (Join-Path $App "icons\$($a.Ico).ico") "$base.$($a.App)"
}
