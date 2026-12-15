<#
.SYNOPSIS
  Packs and signs an Xbox build (the spike or the game) as an .appx, with its certificate and the
  UWP C runtime package.

.DESCRIPTION
  Makes a package layout (exe, the manifest as AppxManifest.xml, Assets, and any -Extra files or folders beside the
  exe), packs it with MakeAppx, signs it with SignTool, and puts next to it:
    - the .cer of the signing certificate,
    - Dependencies\x64\Microsoft.VCLibs.x64.14.00.appx (the UWP C runtime the exe needs).

  The certificate is a self-signed test certificate whose subject equals the manifest's Publisher.
  If the SIGNING_PFX_BASE64 and SIGNING_PFX_PASSWORD environment variables are set (for example
  from repository secrets), that certificate is used instead, so every build has the same one.
  Otherwise a new one is made each build; Xbox Dev Mode installs either.

.EXAMPLE
  ./xbox/tools/package.ps1 -Exe xbox/spike/target/x86_64-uwp-windows-msvc/release/xbox-spike.exe -Version 0.1.7.0 -OutDir dist

.EXAMPLE
  ./xbox/tools/package.ps1 -Exe horizon/target/x86_64-uwp-windows-msvc/fast/horizon-client.exe -Manifest AppxManifest.game.xml -ExeName horizon-client.exe -Name HorizonPort -Version 0.2.5.0 -OutDir dist -Extra (Get-ChildItem dxc/dxc-dist).FullName
#>
param(
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [string] $Version,
  [Parameter(Mandatory)] [string] $OutDir,
  [string] $Publisher = 'CN=UnofficialHorizonXboxPort',
  [string] $Name = 'HorizonPortSpike',
  # The manifest template in xbox/, and the exe's name in the package (as the manifest says).
  [string] $Manifest = 'AppxManifest.xml',
  [string] $ExeName = 'xbox-spike.exe',
  # Files that go beside the exe, such as dxcompiler.dll and its licence and notices.
  [string[]] $Extra = @()
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$xbox = Split-Path -Parent $PSScriptRoot

# Windows SDK tools: the newest SDK version that has makeappx.
$kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
$sdkBin = Get-ChildItem $kits -Directory | Where-Object { Test-Path (Join-Path $_.FullName 'x64\makeappx.exe') } |
  Sort-Object { [version]$_.Name } | Select-Object -Last 1 | ForEach-Object { Join-Path $_.FullName 'x64' }
if (-not $sdkBin) { throw "makeappx.exe not found under $kits" }
$makeappx = Join-Path $sdkBin 'makeappx.exe'
$signtool = Join-Path $sdkBin 'signtool.exe'
Write-Output "SDK tools: $sdkBin"

# The UWP C runtime framework package, and its version for the manifest's dependency.
$vclibs = Join-Path ${env:ProgramFiles(x86)} 'Microsoft SDKs\Windows Kits\10\ExtensionSDKs\Microsoft.VCLibs\14.0\Appx\Retail\x64\Microsoft.VCLibs.x64.14.00.appx'
if (-not (Test-Path $vclibs)) { throw "UWP C runtime package not found: $vclibs" }
$zip = [System.IO.Compression.ZipFile]::OpenRead($vclibs)
try {
  $entry = $zip.Entries | Where-Object FullName -eq 'AppxManifest.xml'
  $reader = New-Object System.IO.StreamReader($entry.Open())
  [xml]$vcManifest = $reader.ReadToEnd()
  $reader.Close()
} finally { $zip.Dispose() }
$vclibsVersion = $vcManifest.Package.Identity.Version
Write-Output "Microsoft.VCLibs.140.00 version: $vclibsVersion"

# Layout.
$layout = Join-Path $OutDir 'layout'
Remove-Item -Recurse -Force $layout -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force (Join-Path $layout 'Assets') | Out-Null
Copy-Item $Exe (Join-Path $layout $ExeName)
Copy-Item (Join-Path $xbox 'Assets\*.png') (Join-Path $layout 'Assets')
foreach ($file in $Extra) {
  # A folder goes in whole (the native mods' horizon-native-mods\).
  if (-not (Test-Path $file)) { throw "extra file not found: $file" }
  Copy-Item -Recurse $file $layout
  Write-Output "Beside the exe: $(Split-Path -Leaf $file)"
}
$manifest = Get-Content -Raw (Join-Path $xbox $Manifest)
$manifest = $manifest.Replace('@PUBLISHER@', $Publisher).Replace('@VERSION@', $Version).Replace('@VCLIBS_VERSION@', $vclibsVersion)
Set-Content -Path (Join-Path $layout 'AppxManifest.xml') -Value $manifest -Encoding utf8

# Pack.
$appx = Join-Path $OutDir "${Name}_${Version}_x64.appx"
& $makeappx pack /o /h SHA256 /d $layout /p $appx
if ($LASTEXITCODE -ne 0) { throw "makeappx failed ($LASTEXITCODE)" }

# Certificate.
$pfx = Join-Path ([System.IO.Path]::GetTempPath()) 'xbox-port-signing.pfx'
if ($env:SIGNING_PFX_BASE64 -and $env:SIGNING_PFX_PASSWORD) {
  Write-Output 'Signing with the certificate from SIGNING_PFX_BASE64'
  [IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:SIGNING_PFX_BASE64))
  $password = $env:SIGNING_PFX_PASSWORD
  $cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($pfx, $password)
} else {
  Write-Output 'Signing with a new self-signed test certificate'
  $password = [guid]::NewGuid().ToString()
  $cert = New-SelfSignedCertificate -Type Custom -Subject $Publisher -KeyUsage DigitalSignature `
    -FriendlyName 'Unofficial Horizon Xbox port test signing' -CertStoreLocation 'Cert:\CurrentUser\My' `
    -NotAfter (Get-Date).AddYears(2) `
    -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
  Export-PfxCertificate -Cert $cert -FilePath $pfx -Password (ConvertTo-SecureString $password -AsPlainText -Force) | Out-Null
}
if ($cert.Subject -ne $Publisher) { throw "certificate subject '$($cert.Subject)' does not match Publisher '$Publisher'" }
$cer = Join-Path $OutDir "${Name}_${Version}_x64.cer"
[IO.File]::WriteAllBytes($cer, $cert.Export([System.Security.Cryptography.X509Certificates.X509ContentType]::Cert))

# Sign (the /fd hash must match makeappx's /h).
& $signtool sign /fd SHA256 /f $pfx /p $password $appx
if ($LASTEXITCODE -ne 0) { throw "signtool failed ($LASTEXITCODE)" }
Remove-Item $pfx -Force

# The runtime dependency, where Visual Studio would put it.
$deps = Join-Path $OutDir 'Dependencies\x64'
New-Item -ItemType Directory -Force $deps | Out-Null
Copy-Item $vclibs $deps

Remove-Item -Recurse -Force $layout
Write-Output "Package: $appx"
Get-ChildItem -Recurse $OutDir | ForEach-Object { Write-Output "  $($_.FullName) $($_.Length)" }
