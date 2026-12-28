# YTD — lot 0 : déclare le programme d'essai auprès de Brave (native messaging) et de Windows (notifications).
# Tout est écrit pour l'utilisateur courant seulement (HKCU). `desinstaller-essai.ps1` retire tout.
#  - com.ytd.essai_brave  : déclaré SEULEMENT sous la clé Brave  (essai ①)
#  - com.ytd.essai_google : déclaré SEULEMENT sous la clé Chrome (essai ①)
#  - YTD.Essai            : identité d'application pour les notifications (essai ⑧)
param([Parameter(Mandatory = $true)][string]$IdExtension)

$ErrorActionPreference = 'Stop'
if ($IdExtension -notmatch '^[a-p]{32}$') { throw "Identifiant d'extension invalide : $IdExtension" }
$dossier = Join-Path $env:LOCALAPPDATA 'YTD-essais'
$exe = Join-Path $dossier 'ytd-essai.exe'
if (-not (Test-Path $exe)) { throw "Programme d'essai absent : $exe" }

$hotes = @{
  'com.ytd.essai_brave'  = 'HKCU:\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts'
  'com.ytd.essai_google' = 'HKCU:\Software\Google\Chrome\NativeMessagingHosts'
}
foreach ($nom in $hotes.Keys) {
  $manifeste = Join-Path $dossier "$nom.json"
  [ordered]@{
    name            = $nom
    description     = "YTD essai L0 ($nom)"
    path            = $exe
    type            = 'stdio'
    allowed_origins = @("chrome-extension://$IdExtension/")
  } | ConvertTo-Json | ForEach-Object {
    # UTF-8 SANS marque d'ordre (BOM) : Set-Content -Encoding UTF8 de PowerShell 5 en ajoute une.
    [IO.File]::WriteAllText($manifeste, $_, (New-Object Text.UTF8Encoding($false)))
  }
  $cle = Join-Path $hotes[$nom] $nom
  New-Item -Path $cle -Force | Out-Null
  Set-Item -Path $cle -Value $manifeste
  Write-Output "déclaré : $cle -> $manifeste"
}

$aumid = 'HKCU:\Software\Classes\AppUserModelId\YTD.Essai'
New-Item -Path $aumid -Force | Out-Null
New-ItemProperty -Path $aumid -Name DisplayName -Value 'YouTube Downloader (essai)' -PropertyType String -Force | Out-Null
Write-Output "déclaré : $aumid"
