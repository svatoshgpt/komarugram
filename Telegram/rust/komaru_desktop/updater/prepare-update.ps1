param(
    [Parameter(Mandatory)][string]$Package,
    [Parameter(Mandatory)][ValidatePattern('^[1-9][0-9]*$')][string]$BuildId,
    [Parameter(Mandatory)][string]$Destination
)

$ErrorActionPreference = 'Stop'
$source = (Resolve-Path -LiteralPath $Package).ProviderPath
$files = Get-ChildItem -LiteralPath $source -Force -Name | Sort-Object
if (($files -join ',') -cne 'KomaruGram.exe,Updater.exe') {
    throw 'Expected the Windows x64 package with exactly two executables'
}
if (Test-Path -LiteralPath $Destination) {
    throw 'Choose a new directory for the update files'
}
$client = Start-Process -FilePath "$source/KomaruGram.exe" -WorkingDirectory $source -ArgumentList '--check-update-build', $BuildId -WindowStyle Hidden -PassThru
if (!$client.WaitForExit(30000) -or $client.ExitCode) {
    throw 'The client must have the Rust update channel enabled and the requested build ID'
}

$folder = (New-Item -ItemType Directory -Path $Destination).FullName
foreach ($stem in 'KomaruGram', 'Updater') {
    $path = Join-Path $folder "$stem-$BuildId.exe"
    [IO.File]::Copy("$source/$stem.exe", $path, $false)
    $hash = Get-FileHash -LiteralPath $path -Algorithm SHA256
    if ($hash.Hash -ne (Get-FileHash -LiteralPath "$source/$stem.exe" -Algorithm SHA256).Hash) {
        throw 'The copied update file failed SHA-256 verification'
    }
    $hash
}
