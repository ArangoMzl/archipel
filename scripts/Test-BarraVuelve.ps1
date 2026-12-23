# Comprueba con el ejecutable real que la barra de tareas vuelve al salir, tras un fallo
# y con «Finalizar tarea». Oculta la barra unos segundos por caso; tarda menos de un minuto.
# Usa carpetas de configuración propias en %TEMP% y no toca las del usuario.
#   powershell -ExecutionPolicy Bypass -File scripts/Test-BarraVuelve.ps1 [-Exe ruta] [-Vidrio]
param([string]$Exe = (Join-Path $PSScriptRoot '..\target\release\archipel.exe'), [switch]$Vidrio)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
if (Get-Process archipel -ErrorAction SilentlyContinue) { throw 'Archipel ya está abierto: ciérralo antes de probar.' }
$raiz = Join-Path $env:TEMP 'archipel-prueba-barra'
$env:APPDATA = "$raiz\Roaming"; $env:LOCALAPPDATA = "$raiz\Local"
New-Item -ItemType Directory -Force "$env:APPDATA\Archipel", "$env:APPDATA\Muelle", $env:LOCALAPPDATA | Out-Null
[IO.File]::WriteAllText("$env:APPDATA\Archipel\config.json", ('{"version":1,"aiUsage":false,"weather":false,"mascot":false,"menuBarLocalMusic":false,"glassRefraction":' + "$Vidrio".ToLower() + '}'))
$ajena = "$env:APPDATA\Muelle\config.json"; [IO.File]::WriteAllText($ajena, '{"iconSize":33}')
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class B {
  [StructLayout(LayoutKind.Sequential)] public struct AB { public int cb; public IntPtr h; public uint m, e; public int l,t,r,b; public IntPtr p; }
  [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(uint m, ref AB d);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int i);
  [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint a, bool i, int p);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [DllImport("kernel32.dll")] static extern IntPtr CreateRemoteThread(IntPtr p, IntPtr a, UIntPtr s, IntPtr f, IntPtr x, uint c, IntPtr id);
  public static string Barra() { var d = new AB(); d.cb = Marshal.SizeOf(d); long a = (long)SHAppBarMessage(4, ref d);
    var h = FindWindow("Shell_TrayWnd", null); int x = GetWindowLong(h, -20);
    return "autoocultar=" + ((a & 1) != 0) + " oculta=" + ((x & 0x20) != 0 && (x & 0x80000) != 0) + " visible=" + IsWindowVisible(h); }
  // Un hilo que salta a la dirección 0: el proceso cae con un acceso inválido (0xC0000005).
  public static bool Fallo(int pid) { var p = OpenProcess(0x43A, false, pid); if (p == IntPtr.Zero) return false;
    var t = CreateRemoteThread(p, IntPtr.Zero, UIntPtr.Zero, IntPtr.Zero, IntPtr.Zero, 0, IntPtr.Zero); CloseHandle(p); return t != IntPtr.Zero; }
}
'@
$antes = [B]::Barra(); "antes: $antes"
if ($antes -match 'oculta=True') { throw 'La barra ya estaba oculta.' }
$casos = [ordered]@{
  'salir'            = { param($dock) & $Exe --quit | Out-Null }
  'fallo'            = { param($dock) if (-not [B]::Fallo($dock.Id)) { throw 'No se pudo provocar el fallo.' } }
  'finalizar tarea'  = { param($dock) taskkill /PID $dock.Id /T /F | Out-Null }
}
$malos = 0
try {
  foreach ($caso in $casos.Keys) {
    $dock = Start-Process $Exe -PassThru; $null = $dock.Handle
    $r = [Diagnostics.Stopwatch]::StartNew()
    while ([B]::Barra() -notmatch 'oculta=True' -and $r.ElapsedMilliseconds -lt 10000) { Start-Sleep -Milliseconds 50 }
    if ([B]::Barra() -notmatch 'oculta=True') { throw "${caso}: el dock no llegó a ocultar la barra." }
    Start-Sleep -Seconds 3
    $r.Restart(); & $casos[$caso] $dock
    while (([B]::Barra() -ne $antes -or -not $dock.HasExited) -and $r.ElapsedMilliseconds -lt 15000) { Start-Sleep -Milliseconds 50 }
    $ms = $r.ElapsedMilliseconds; Start-Sleep -Seconds 2
    $ahora = [B]::Barra(); $bien = $ahora -eq $antes -and $dock.HasExited
    $codigo = if ($dock.HasExited) { '0x{0:X8}' -f $dock.ExitCode } else { 'sigue abierto' }
    if (-not $bien) { $malos++ }
    '{0}: {1} en {2} ms, código {3} ({4})' -f $caso, $(if ($bien) { 'VUELVE' } else { 'NO VUELVE' }), $ms, $codigo, $ahora
    $r.Restart(); while ((Get-Process archipel -ErrorAction SilentlyContinue) -and $r.ElapsedMilliseconds -lt 6000) { Start-Sleep -Milliseconds 100 }
    if (Get-Process archipel -ErrorAction SilentlyContinue) { "  quedan procesos: $((Get-CimInstance Win32_Process -Filter "Name='archipel.exe'").CommandLine -join ' | ')"; & $Exe --quit | Out-Null; Start-Sleep -Seconds 2 }
  }
  if ([IO.File]::ReadAllText($ajena) -ne '{"iconSize":33}' -or (Get-ChildItem "$env:APPDATA\Muelle").Count -ne 1 -or (Test-Path "$env:LOCALAPPDATA\Muelle")) { $malos++; 'configuración de Muelle: MODIFICADA' } else { 'configuración de Muelle: intacta' }
} finally {
  if (Get-Process archipel -ErrorAction SilentlyContinue) { & $Exe --quit | Out-Null; Start-Sleep -Seconds 2 }
  if ([B]::Barra() -match 'oculta=True') { & $Exe --restore | Out-Null; Start-Sleep -Seconds 2 }
  "al final: $([B]::Barra())"
}
if ($malos) { exit 1 }
