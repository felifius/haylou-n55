# Instala o Haylou N55: app da bandeja (inicia com o Windows) + widget da Game Bar.
$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$dest = Join-Path $env:LOCALAPPDATA "Programs\HaylouN55"
$pkgName = "HaylouN55.GameBarWidget"

Write-Host "== Haylou N55 ==" -ForegroundColor Cyan
Write-Host "Este instalador vai:"
Write-Host " - copiar o app para $dest e coloca-lo para iniciar com o Windows"
Write-Host " - tirar a marca de arquivo baixado da copia instalada e criar o atalho Haylou N55 no Menu Iniciar"
Write-Host " - registrar o link haylou-n55: (usado pelo widget para abrir o app)"
Write-Host " - instalar o widget da Game Bar e confiar no certificado dele (pede administrador)"
Write-Host " - liberar o widget a falar com o app em 127.0.0.1 (pede administrador)"
Write-Host "Nada e enviado para a internet. Para desfazer tudo: desinstalar.bat (tambem fica em $dest)."
Write-Host ""

# 1) app da bandeja
Write-Host "1/4 Copiando o app para $dest"
Get-Process haylou-n55 -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item (Join-Path $here "haylou-n55.exe"), (Join-Path $here "n55.exe"), (Join-Path $here "desinstalar.bat"), (Join-Path $here "desinstalar.ps1") $dest -Force
# o zip vem da internet e o Windows marca cada arquivo; sem tirar a marca ele pergunta "deseja executar?" toda vez
Get-ChildItem $dest -File | Unblock-File
# atalho no Menu Iniciar: abre sempre a copia instalada
$lnk = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath("Programs")) "Haylou N55.lnk"))
$lnk.TargetPath = Join-Path $dest "haylou-n55.exe"
$lnk.WorkingDirectory = $dest
$lnk.Save()

# 2) certificado + liberação de rede local (precisa de administrador, abre uma janela pedindo permissão)
Write-Host "2/4 Confiando no certificado do widget (vai pedir permissão de administrador)"
$cer = Join-Path $here "widget\HaylouN55Dev.cer"
$admin = @"
Import-Certificate -FilePath '$cer' -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
"@
# .exe assinado com o certificado do próprio usuário (assinatura.cer): o Windows passa a reconhecer a assinatura
$sig = Join-Path $here "assinatura.cer"
if (Test-Path $sig) {
    $admin += "; Import-Certificate -FilePath '$sig' -CertStoreLocation Cert:\LocalMachine\Root | Out-Null"
    $admin += "; Import-Certificate -FilePath '$sig' -CertStoreLocation Cert:\LocalMachine\TrustedPublisher | Out-Null"
}
Start-Process powershell -Verb RunAs -Wait -ArgumentList "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", $admin

# 3) widget
Write-Host "3/4 Instalando o widget da Game Bar"
Get-ChildItem (Join-Path $here "widget\deps") -Include *.appx, *.msix -Recurse -ErrorAction SilentlyContinue | ForEach-Object {
    # se já estiver instalada (ou em uso), tudo bem: o Windows já tem essa dependência
    try { Add-AppxPackage -Path $_.FullName -ErrorAction Stop } catch { }
}
$pkg = Get-ChildItem (Join-Path $here "widget") -Include *.msix, *.appx | Select-Object -First 1
if (-not $pkg) { $pkg = Get-ChildItem (Join-Path $here "widget") -Filter *.msix | Select-Object -First 1 }
try {
    Add-AppxPackage -Path $pkg.FullName -ForceApplicationShutdown -ForceUpdateFromAnyVersion -ErrorAction Stop
} catch {
    # mesma versão com conteúdo diferente (0x80073CFB): remove a antiga e instala de novo
    Write-Host "   removendo a versão anterior do widget e instalando de novo"
    Get-AppxPackage $pkgName | Remove-AppxPackage
    Add-AppxPackage -Path $pkg.FullName -ForceApplicationShutdown
}
$pfn = (Get-AppxPackage $pkgName).PackageFamilyName
Write-Host "   instalado: $pfn"

# libera o widget a falar com o app por 127.0.0.1 (plano B se o named pipe falhar)
$loop = "CheckNetIsolation.exe LoopbackExempt -a -n=$pfn"
Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList "-NoProfile", "-Command", $loop

# 4) inicia o app (ele mesmo se coloca para iniciar com o Windows)
Write-Host "4/4 Iniciando o app"
Start-Process (Join-Path $dest "haylou-n55.exe") -ArgumentList "--background"

Write-Host ""
Write-Host "Pronto!" -ForegroundColor Green
Write-Host " - O icone do fone fica no canto direito da barra de tarefas (talvez na setinha ^)."
Write-Host " - Para abrir o painel: clique no icone ou procure Haylou N55 no Menu Iniciar."
Write-Host " - Ao conectar o fone aparece um popup no canto."
Write-Host " - Aperte Win+G, abra o menu Widgets e escolha 'Haylou N55'. Clique no alfinete para fixar."
