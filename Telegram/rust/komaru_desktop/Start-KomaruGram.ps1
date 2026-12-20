$ErrorActionPreference = 'Stop'
& "$PSScriptRoot/prepare-tdlib.ps1" -Destination $PSScriptRoot -CMakeCache "$PSScriptRoot/CMakeCache.txt" -PromptApi
& "$PSScriptRoot/KomaruGram.exe" --live
exit $LASTEXITCODE
