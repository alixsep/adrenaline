# Installs the program, fails unless it is still running after ten seconds, and removes it again.
param([Parameter(Mandatory)][string] $Setup)
$ErrorActionPreference = 'Stop'

$folder = "$env:LOCALAPPDATA\Programs\Adrenaline"
Start-Process $Setup -ArgumentList '/S' -Wait
$program = Start-Process "$folder\Adrenaline.exe" -PassThru
if ($program.WaitForExit(10000)) {
    Get-Content "$env:LOCALAPPDATA\adrenaline\cache\errors.txt" -ErrorAction SilentlyContinue
    throw "Adrenaline ended early with code $($program.ExitCode)"
}
$program.Kill()
$program.WaitForExit()

Start-Process "$folder\Uninstall.exe" -ArgumentList '/S', "_?=$folder" -Wait
if (Test-Path "$folder\Adrenaline.exe") { throw 'The program was not removed' }
Write-Output 'Adrenaline installs, starts and is removed.'
