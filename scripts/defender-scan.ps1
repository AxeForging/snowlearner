# Scans one file with Microsoft Defender and fails when it is flagged or when the scan
# cannot be trusted. The release runs it on the Windows executable before packaging (#521).
#
#   pwsh scripts/defender-scan.ps1 -Path target/release/snowlearner.exe
#
# Meant for the GitHub runner, as .github/actions/package sets it up. Where real-time
# protection watches the temp folder, Defender may remove the test file before the scan
# reads it, and the script then fails.
param([Parameter(Mandatory)][string]$Path)
$ErrorActionPreference = 'Stop'

$mpCmdRun = Join-Path $env:ProgramFiles 'Windows Defender\MpCmdRun.exe'

# -DisableRemediation reports without deleting, and ignores the exclusions the runner
# image sets on C:\ and D:\ (with them a scan would skip the file and call it clean).
function Invoke-Scan([string]$File) {
    $output = (& $mpCmdRun -Scan -ScanType 3 -File $File -DisableRemediation | Out-String).Trim()
    [pscustomobject]@{ Code = $LASTEXITCODE; Output = $output }
}

$file = (Resolve-Path -LiteralPath $Path).Path

# The update prints the version it had before, so what counts is read afterwards.
& $mpCmdRun -SignatureUpdate | Out-Null
$status = Get-MpComputerStatus
if ($status.AntivirusSignatureAge -gt 1) {
    throw "Defender's definitions are $($status.AntivirusSignatureAge) days old ($($status.AntivirusSignatureVersion)) and did not update"
}

# The machine-learning verdicts (`!ml`) may come from Microsoft's cloud, which takes a
# moment to answer after real-time protection is turned on.
$deadline = (Get-Date).AddMinutes(3)
while ($true) {
    $cloud = & $mpCmdRun -ValidateMapsConnection | Out-String
    if ($LASTEXITCODE -eq 0) { break }
    if ((Get-Date) -gt $deadline) { throw "Defender could not reach its cloud check:`n$cloud" }
    Start-Sleep -Seconds 10
}

# A scanner that is off also finds nothing. EICAR is the harmless file every antivirus
# must flag; it is joined here so that this script is not flagged itself.
$canary = Join-Path ([IO.Path]::GetTempPath()) 'defender-canary.com'
try {
    [IO.File]::WriteAllText($canary, 'X5O!P%@AP[4\PZX54(P^)7CC)7}$' + 'EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*')
    $check = Invoke-Scan $canary
}
finally {
    Remove-Item -LiteralPath $canary -Force -ErrorAction SilentlyContinue
}
if ($check.Code -eq 0 -or $check.Output -notmatch 'EICAR') {
    throw "Defender did not flag the EICAR test file, so a clean scan would prove nothing:`n$($check.Output)"
}

$result = Invoke-Scan $file
Write-Host $result.Output
if ($result.Code -ne 0) { throw "Defender flagged $file, or could not scan it (exit $($result.Code))" }
Write-Host "Clean: $file, definitions $($status.AntivirusSignatureVersion)"
