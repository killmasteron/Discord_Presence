# ZIP portable: PresenceForge.exe + data/ (la carpeta activa el modo portable, D-019).
#
#   powershell -ExecutionPolicy Bypass -File tools\package.ps1 [-Exe ruta] [-Arch x64] [-Out carpeta]

param(
  [string]$Exe = (Join-Path $PSScriptRoot '..\target\release\presenceforge.exe'),
  [string]$Arch = 'x64',
  [string]$Out = (Join-Path $PSScriptRoot '..\target')
)
$ErrorActionPreference = 'Stop'

$Exe = (Resolve-Path $Exe).Path
$stage = Join-Path $Out "portable-$Arch\PresenceForge"
$zip = Join-Path $Out "PresenceForge-$Arch.zip"
Remove-Item -Recurse -Force (Split-Path $stage) -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force (Join-Path $stage 'data') | Out-Null
Copy-Item $Exe (Join-Path $stage 'PresenceForge.exe')

# Un ZIP no guarda carpetas vacías: el LEEME mantiene `data/` y explica para qué sirve.
@'
PresenceForge guarda aquí su configuración, sus presets y sus registros porque esta
carpeta está junto a PresenceForge.exe (modo portable).

- Para llevarte la app a otro equipo, copia la carpeta PresenceForge entera.
- Para desinstalarla, cierra la app (también desde la bandeja) y borra la carpeta.
- Si borras solo esta carpeta "data", la app pasa a guardar en %APPDATA%\PresenceForge.

PresenceForge saves its settings, presets and logs here because this folder sits next to
PresenceForge.exe (portable mode). Delete the whole PresenceForge folder to uninstall.
'@ | Set-Content -Encoding utf8 (Join-Path $stage 'data\LEEME.txt')

Remove-Item -Force $zip -ErrorAction SilentlyContinue
Compress-Archive -Path $stage -DestinationPath $zip
$size = (Get-Item $zip).Length / 1MB
"{0} ({1:N2} MB)" -f $zip, $size
