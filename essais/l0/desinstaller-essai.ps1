# YTD — lot 0 : retire tout ce que installer-essai.ps1 a écrit (clés HKCU et manifestes).
# Le dossier %LOCALAPPDATA%\YTD-essais (journal, cookies chiffrés d'essai) est supprimé à part, sur accord.
$cles = @(
  'HKCU:\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\com.ytd.essai_brave',
  'HKCU:\Software\Google\Chrome\NativeMessagingHosts\com.ytd.essai_google',
  'HKCU:\Software\Classes\AppUserModelId\YTD.Essai'
)
foreach ($c in $cles) {
  if (Test-Path $c) { Remove-Item -Path $c -Force; Write-Output "retiré : $c" }
}
$dossier = Join-Path $env:LOCALAPPDATA 'YTD-essais'
foreach ($n in 'com.ytd.essai_brave.json', 'com.ytd.essai_google.json') {
  $f = Join-Path $dossier $n
  if (Test-Path $f) { Remove-Item $f -Force; Write-Output "retiré : $f" }
}
# Copies en clair d'un essai de cookies interrompu (ne devraient jamais exister)
Get-ChildItem -Path $dossier -Filter 'copie-essai-*.txt' -ErrorAction SilentlyContinue |
  ForEach-Object { Remove-Item $_.FullName -Force; Write-Output "retiré : $($_.FullName)" }
