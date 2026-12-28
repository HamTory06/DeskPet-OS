# Cross-build in a private working directory from a complete source checkout.
# Example: .\builder\Build-Rust.ps1 -Zig 'D:\tools\zig\zig.exe' -WithWindows -WithFixture
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Zig,
    [string]$Work = '',
    [switch]$WithWindows,
    [switch]$WithFixture,
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
$project = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
if(-not $Work){$Work=Join-Path $project 'target\toolchain'}
$workRoot = [IO.Path]::GetFullPath($Work)
$bin = Join-Path $workRoot 'tools'
$null=[IO.Directory]::CreateDirectory($bin)
$zigFile=(Get-Item -LiteralPath $Zig).FullName
if((-not (Test-Path -LiteralPath $zigFile -PathType Leaf)) -or ((& $zigFile version) -ne '0.14.1')) {
    throw 'Expected a regular Zig 0.14.1 executable.'
}
foreach($name in 'rustc.exe','cargo.exe','py.exe') { $null=Get-Command $name -ErrorAction Stop }
$targetLib=rustc.exe --print target-libdir --target aarch64-unknown-linux-gnu
if ($LASTEXITCODE -or -not (Test-Path -LiteralPath $targetLib -PathType Container)) {
    throw 'Install the Rust aarch64-unknown-linux-gnu target.'
}
$cc=Join-Path $bin 'aarch64-linux-gnu-gcc.exe'
$cxx=Join-Path $bin 'aarch64-linux-gnu-g++.exe'
$ar=Join-Path $bin 'aarch64-linux-gnu-ar.exe'
$src=Join-Path $project 'rust\toolchain\zig-link.rs'
rustc.exe --edition 2021 -O $src -o $cc
if ($LASTEXITCODE){throw 'Failed to compile the Zig linker adapter.'}
Copy-Item -LiteralPath $cc -Destination $cxx -Force
Copy-Item -LiteralPath $cc -Destination $ar -Force
$profileRoot=[Environment]::GetFolderPath('UserProfile')
# Longest, most specific matching prefixes go last. This avoids embedding
# usernames and workspace names in Rust diagnostics from clean rebuilds.
$registry=if($env:CARGO_HOME){$env:CARGO_HOME}else{Join-Path $profileRoot '.cargo'}
$output=if($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{Join-Path $workRoot 'target'}
$maps=[ordered]@{}
$maps[$profileRoot]='/build/home'
$maps[$project]='/build/source'
$maps[[IO.Path]::GetFullPath($registry)]='/build/cargo'
$maps[[IO.Path]::GetFullPath($output)]='/build/target'
$flags=@()
$cflags=@()
foreach($pair in ($maps.GetEnumerator() | Sort-Object {$_.Key.Length})){
    foreach($sourcePrefix in @($pair.Key,$pair.Key.Replace('\','/'))){
        $flags+="--remap-path-prefix=$sourcePrefix=$($pair.Value)"
        if($sourcePrefix -notmatch '\s') { $cflags+="-ffile-prefix-map=$sourcePrefix=$($pair.Value)" }
    }
}
$settings=@{
    'DESKPET_ZIG'=$zigFile
    'ZIG_LIB_DIR'=(Join-Path (Split-Path -Parent $zigFile) 'lib')
    'ZIG_GLOBAL_CACHE_DIR'=(Join-Path $workRoot 'zig-cache')
    'ZIG_LOCAL_CACHE_DIR'=(Join-Path $workRoot 'zig-tmp')
    'CC_aarch64_unknown_linux_gnu'=$cc
    'CXX_aarch64_unknown_linux_gnu'=$cxx
    'AR_aarch64_unknown_linux_gnu'=$ar
    'CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER'=$cc
    'CARGO_BUILD_JOBS'='4'
    'CARGO_INCREMENTAL'='0'
    'CARGO_ENCODED_RUSTFLAGS'=($flags -join [char]31)
    'CFLAGS_aarch64_unknown_linux_gnu'=($cflags -join ' ')
    'CXXFLAGS_aarch64_unknown_linux_gnu'=($cflags -join ' ')
    'SOURCE_DATE_EPOCH'='1798426800'
    'PYTHONUTF8'='1'
    'PYTHONDONTWRITEBYTECODE'='1'
}
if(-not $env:CARGO_TARGET_DIR){$settings['CARGO_TARGET_DIR']=Join-Path $workRoot 'target'}
$saved=@{}
try {
    foreach($pair in $settings.GetEnumerator()){
        $saved[$pair.Key]=[Environment]::GetEnvironmentVariable($pair.Key,'Process')
        [Environment]::SetEnvironmentVariable($pair.Key,$pair.Value,'Process')
    }
    $opts=@('-3.13','-B','-X','utf8',(Join-Path $PSScriptRoot 'rust_payload.py'))
    if ($WithWindows){$opts+='--windows'}
    if ($WithFixture){$opts+='--fixture'}
    if ($Offline){$opts+='--offline'}
    py.exe @opts
    if($LASTEXITCODE){throw 'Build failed. Inspect the Cargo output.'}
    Write-Output "ARM payload in $project\payload"
    if ($WithWindows){Write-Output "Windows simulator in $project\dist"}
} finally {
    foreach($pair in $saved.GetEnumerator()){
        [Environment]::SetEnvironmentVariable($pair.Key,$pair.Value,'Process')
    }
}
