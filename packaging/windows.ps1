[CmdletBinding()]
param(
    [string] $Compiler = 'ISCC.exe'
)

$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Could not read the package version' }
    $version = $metadata.packages[0].version
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Expected a stable X.Y.Z version' }

    if ((rustc -vV) -notcontains 'host: x86_64-pc-windows-msvc') { throw 'Use an x64 MSVC Rust toolchain' }
    $messages = cargo build --release --locked --message-format=json-render-diagnostics
    if ($LASTEXITCODE) { throw 'Windows build failed' }
    $messages = $messages | ConvertFrom-Json
    $build = $messages | Where-Object {
        $_.reason -eq 'build-script-executed' -and $_.package_id -eq $metadata.packages[0].id
    }
    $exe = $messages | Where-Object { $_.target.name -eq 'agent-usage' -and $_.executable } |
        Select-Object -ExpandProperty executable
    $icon = Join-Path $build.out_dir 'agent-usage.ico'
    $output = New-Item -ItemType Directory -Force -Path 'dist'
    & $Compiler /Qp "/DVersion=$version" "/DAppBinary=$exe" "/DAppIcon=$icon" "/O$($output.FullName)" "$PSScriptRoot\windows.iss"
    if ($LASTEXITCODE) { throw 'Inno Setup compilation failed' }
    $installer = Get-Item -LiteralPath "$($output.FullName)\Agent-Usage-$version-windows-x64-setup.exe"
    Write-Output $installer.FullName
} finally {
    Pop-Location
}
