# Builds dxcompiler.dll, the DirectX Shader Compiler (DXC), from Microsoft's open-source code for
# the Xbox port, instead of shipping Microsoft's release binary (docs/xbox/STATUS.md, "DXC without
# Microsoft's indemnity"). The source is under the University of Illinois/NCSA licence; the
# release binaries are under Microsoft's licence terms, which make a distributor indemnify
# Microsoft. Since DXC 1.8.2505 the compiler signs shaders with its own validator, whose hash is
# in the source, so this build's shaders are signed as the release's are.
#
# Needs Windows with Visual Studio's C++ tools (its CMake and Ninja are used), Git and Python 3.
# Writes dxcompiler.dll, DXC's licence and notices, and a note on where it came from to $OutDir,
# then checks that a shader it compiles carries a signature.
#
#   ./xbox/tools/build_dxc.ps1 -Tag v1.9.2609 -OutDir dxc-dist
param(
  [Parameter(Mandatory)] [string] $Tag,
  [Parameter(Mandatory)] [string] $OutDir,
  [string] $WorkDir = 'dxc-work'
)
$ErrorActionPreference = 'Stop'

function Invoke-Checked {
  param([string] $What, [scriptblock] $Command)
  & $Command
  if ($LASTEXITCODE -ne 0) { throw "$What failed (exit $LASTEXITCODE)" }
}

# Visual Studio's x64 build environment (cl, link, cmake, ninja) for this PowerShell session.
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { throw 'no Visual Studio with the C++ x64 tools' }
cmd /c "`"$vs\VC\Auxiliary\Build\vcvars64.bat`" >nul && set" | ForEach-Object {
  if ($_ -match '^([^=]+)=(.*)$') { Set-Item -Path "env:$($matches[1])" -Value $matches[2] }
}
Write-Output "Visual Studio: $vs"
Invoke-Checked 'cmake --version' { cmake --version }
Invoke-Checked 'ninja --version' { ninja --version }

New-Item -ItemType Directory -Force $WorkDir | Out-Null
$src = Join-Path $WorkDir 'src'
$build = Join-Path $WorkDir 'build'
if (-not (Test-Path $src)) {
  Invoke-Checked 'git clone' {
    git clone --depth 1 --branch $Tag --recurse-submodules --shallow-submodules `
      https://github.com/microsoft/DirectXShaderCompiler.git $src
  }
}
$commit = (git -C $src rev-parse HEAD).Trim()
Write-Output "DXC $Tag at $commit"

# Microsoft's own Windows options (utils/hct/hctbuild.cmd, through the predefined cache), with
# the tests and SPIR-V output left out, and the C runtime linked in (/MT): the console has no
# desktop vcruntime140.dll (phase 0), and the release DLL imports only system DLLs too.
Invoke-Checked 'cmake configure' {
  cmake -S $src -B $build -G Ninja `
    -C (Join-Path $src 'cmake/caches/PredefinedParams.cmake') `
    -DCMAKE_BUILD_TYPE=Release `
    -DLLVM_USE_CRT_RELEASE=MT `
    -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded `
    -DHLSL_INCLUDE_TESTS=OFF `
    -DLLVM_INCLUDE_TESTS=OFF `
    -DCLANG_INCLUDE_TESTS=OFF `
    -DENABLE_SPIRV_CODEGEN=OFF `
    -DSPIRV_BUILD_TESTS=OFF `
    -DHLSL_BUILD_DXILCONV=OFF `
    -DHLSL_OFFICIAL_BUILD=OFF
}
Invoke-Checked 'build dxcompiler and dxc' { cmake --build $build --target dxcompiler dxc }

$dll = Join-Path $build 'bin/dxcompiler.dll'
$exe = Join-Path $build 'bin/dxc.exe'
if (-not (Test-Path $dll)) { throw "no $dll" }

# A shader compiled by this build must carry a signature (the validator's hash): an unsigned one
# has 16 zero bytes after the container's "DXBC" tag, and DirectX 12 refuses it.
$probe = Join-Path $WorkDir 'probe.hlsl'
$blob = Join-Path $WorkDir 'probe.cso'
'float4 main(float4 p : POSITION) : SV_Position { return p; }' | Out-File -Encoding ascii $probe
Invoke-Checked 'compile the probe shader' { & $exe -nologo -T vs_6_0 -E main $probe -Fo $blob }
$bytes = [System.IO.File]::ReadAllBytes((Resolve-Path $blob))
$tagText = [System.Text.Encoding]::ASCII.GetString($bytes, 0, 4)
$hash = $bytes[4..19]
if ($tagText -ne 'DXBC') { throw "the probe shader is not a DXIL container ($tagText)" }
if (-not ($hash | Where-Object { $_ -ne 0 })) { throw 'the probe shader is unsigned (zero hash)' }
Write-Output ("Probe shader signed: {0}" -f (($hash | ForEach-Object { $_.ToString('x2') }) -join ''))

New-Item -ItemType Directory -Force $OutDir | Out-Null
Copy-Item $dll $OutDir
Copy-Item (Join-Path $src 'LICENSE.TXT') (Join-Path $OutDir 'DXC-LICENSE.txt')
Copy-Item (Join-Path $src 'ThirdPartyNotices.txt') (Join-Path $OutDir 'DXC-ThirdPartyNotices.txt')
$size = (Get-Item (Join-Path $OutDir 'dxcompiler.dll')).Length
$sha = (Get-FileHash (Join-Path $OutDir 'dxcompiler.dll') -Algorithm SHA256).Hash.ToLower()
@"
dxcompiler.dll in this folder is the DirectX Shader Compiler (DXC), built for this unofficial,
personal Xbox port from Microsoft's open-source code, unmodified:
https://github.com/microsoft/DirectXShaderCompiler, tag $Tag, commit $commit.
It is not Microsoft's release binary. Its source is under the University of Illinois/NCSA Open
Source License, with the third-party notices DXC itself lists: DXC-LICENSE.txt and
DXC-ThirdPartyNotices.txt. Keep these files with the DLL.

The game uses it to compile its DirectX 12 shaders. Without it, the game uses FXC, part of
Windows; so does the line WGPU_DX12_COMPILER=fxc in LocalState's environment.txt.

$size bytes, SHA-256 $sha
"@ | Out-File -Encoding utf8 (Join-Path $OutDir 'DXC-NOTICE.txt')
Get-ChildItem $OutDir | Select-Object Name, Length | Format-Table -AutoSize
