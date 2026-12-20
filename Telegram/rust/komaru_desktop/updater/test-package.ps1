param([Parameter(Mandatory)][string]$Package)

$ErrorActionPreference = 'Stop'
$files = Get-ChildItem -LiteralPath $Package -Force -Name | Sort-Object
if (($files -join ',') -cne 'KomaruGram.exe,Updater.exe') {
    throw 'Unexpected package contents'
}

$root = [IO.Directory]::CreateTempSubdirectory('KomaruGram update ').FullName
$install = New-Item -ItemType Directory -Path "$root/client"
$stage = New-Item -ItemType Directory -Path "$install/tupdates/temp" -Force
Copy-Item -LiteralPath "$Package/Updater.exe" -Destination $install
Copy-Item -LiteralPath "$Package/Updater.exe" -Destination "$install/KomaruGram.exe"
Copy-Item -LiteralPath "$Package/KomaruGram.exe" -Destination $stage
New-Item -ItemType File -Path "$stage/ready" | Out-Null
$updater = Start-Process -FilePath "$install/Updater.exe" -WorkingDirectory $install -ArgumentList '-update','-justupdate' -WindowStyle Hidden -PassThru
if (-not $updater.WaitForExit(30000) -or $updater.ExitCode) {
    throw 'Updater failed to apply the staged package'
}
foreach ($file in $files) {
    if ((Get-FileHash -LiteralPath "$Package/$file").Hash -ne (Get-FileHash -LiteralPath "$install/$file").Hash) {
        throw "Installed $file does not match the package"
    }
}
$installed = Get-ChildItem -LiteralPath $install -Force -Name | Sort-Object
if (($installed -join ',') -cne ($files -join ',')) {
    throw 'Updater left staging files in the installation'
}

$profilePath = $env:LOCALAPPDATA
try {
    $env:LOCALAPPDATA = "$root/profile"
    $client = Start-Process -FilePath "$install/KomaruGram.exe" -WorkingDirectory $install -ArgumentList '--check-tdlib' -WindowStyle Hidden -PassThru
    if (-not $client.WaitForExit(60000) -or $client.ExitCode) {
        throw 'Updated client TDLib login test failed'
    }
    Write-Output 'Verified installed binaries, staging cleanup and TDLib startup.'
} finally {
    $env:LOCALAPPDATA = $profilePath
}
if ([IO.Path]::GetDirectoryName($root) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
    [IO.Path]::GetFileName($root).StartsWith('KomaruGram update ')) {
    Remove-Item -LiteralPath $root -Recurse -Force
}
