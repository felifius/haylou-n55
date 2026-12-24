# Desinstala o Haylou N55: app da bandeja, widget da Game Bar e tudo que o instalar.bat mudou no Windows.
$ErrorActionPreference = "Continue"
$dest = Join-Path $env:LOCALAPPDATA "Programs\HaylouN55"
$pkgName = "HaylouN55.GameBarWidget"

Write-Host "== Desinstalar Haylou N55 ==" -ForegroundColor Cyan

Write-Host "1/5 Fechando o app"
Get-Process haylou-n55, n55 -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500

Write-Host "2/5 Tirando do inicio do Windows e removendo o link haylou-n55:"
Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "HaylouN55" -ErrorAction SilentlyContinue
Remove-Item -Path "HKCU:\Software\Classes\haylou-n55" -Recurse -ErrorAction SilentlyContinue

Write-Host "3/5 Removendo o widget da Game Bar"
$pfn = (Get-AppxPackage $pkgName).PackageFamilyName
Get-AppxPackage $pkgName | Remove-AppxPackage -ErrorAction SilentlyContinue

Write-Host "4/5 Removendo o certificado do widget e a liberacao de rede local (vai pedir permissao de administrador)"
$admin = "Get-ChildItem Cert:\LocalMachine\TrustedPeople, Cert:\LocalMachine\Root, Cert:\LocalMachine\TrustedPublisher | Where-Object { `$_.Subject -eq 'CN=HaylouN55Dev' } | Remove-Item"
if ($pfn) { $admin += "; CheckNetIsolation.exe LoopbackExempt -d -n=$pfn" }
Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList "-NoProfile", "-Command", $admin

Write-Host "5/5 Apagando os arquivos do app"
Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item (Join-Path ([Environment]::GetFolderPath("Programs")) "Haylou N55.lnk") -ErrorAction SilentlyContinue

$cfg = Join-Path $env:APPDATA "haylou-n55"
if (Test-Path $cfg) {
    $r = Read-Host "Apagar tambem as configuracoes e perfis de EQ ($cfg)? (s/n)"
    if ($r -match "^[sS]") { Remove-Item $cfg -Recurse -Force }
}
Write-Host ""
Write-Host "Pronto, o Haylou N55 foi removido." -ForegroundColor Green
