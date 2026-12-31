param(
    [Parameter(Mandatory = $true)][string]$Binary,
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$Out,
    [Parameter(Mandatory = $true)][string]$Voice
)

$ErrorActionPreference = 'Stop'

if ([string]::IsNullOrWhiteSpace($Version)) { throw 'A version is needed.' }
$binaryPath = (Resolve-Path -LiteralPath $Binary).Path
if (-not (Test-Path -LiteralPath $binaryPath -PathType Leaf)) {
    throw "The Blank program was not found: $Binary"
}
$voicePath = (Resolve-Path -LiteralPath $Voice).Path
if (-not (Test-Path -LiteralPath $voicePath -PathType Leaf)) {
    throw "The voice pack was not found: $Voice"
}
$outDir = [System.IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Path $outDir -Force | Out-Null

$iscc = $null
$onPath = Get-Command iscc.exe -ErrorAction SilentlyContinue
if ($onPath) { $iscc = $onPath.Source }
if (-not $iscc) {
    $folders = @()
    if ($env:ProgramFiles) { $folders += Join-Path $env:ProgramFiles 'Inno Setup 6' }
    $x86 = [Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
    if ($x86) { $folders += Join-Path $x86 'Inno Setup 6' }
    if ($env:LOCALAPPDATA) { $folders += Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6' }
    foreach ($folder in $folders) {
        $candidate = Join-Path $folder 'ISCC.exe'
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { $iscc = $candidate; break }
    }
}
if (-not $iscc) { throw 'Inno Setup 6 was not found. Install it and try again.' }

$repoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$stage = Join-Path ([System.IO.Path]::GetTempPath()) ('blank-setup-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage -Force | Out-Null
$previousVersion = $env:BLANK_VERSION
try {
    Copy-Item -LiteralPath $binaryPath -Destination (Join-Path $stage 'blank.exe')
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'blank.iss') -Destination (Join-Path $stage 'blank.iss')
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'blank.ico') -Destination (Join-Path $stage 'blank.ico')
    Copy-Item -LiteralPath (Join-Path $repoRoot 'NOTICE.md') -Destination (Join-Path $stage 'NOTICE.md')
    Copy-Item -LiteralPath (Join-Path $repoRoot 'crates\blank_ui\assets\icons\LICENSE-lucide.txt') -Destination (Join-Path $stage 'LICENSE-lucide.txt')
    New-Item -ItemType Directory -Path (Join-Path $stage 'voice') -Force | Out-Null
    Copy-Item -LiteralPath $voicePath -Destination (Join-Path $stage 'voice\en-ru-uk.tzf')
    $env:BLANK_VERSION = $Version
    $name = "Blank-$Version-windows-x64-setup"
    & $iscc '/Q' "/O$outDir" "/F$name" (Join-Path $stage 'blank.iss')
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed with exit code $LASTEXITCODE." }
}
finally {
    if ($null -eq $previousVersion) { Remove-Item Env:BLANK_VERSION -ErrorAction SilentlyContinue }
    else { $env:BLANK_VERSION = $previousVersion }
    Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
}
