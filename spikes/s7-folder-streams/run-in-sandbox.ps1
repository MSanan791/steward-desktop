# Builds the S7 tests and runs all of them, ignored ones included, inside a
# fresh Windows Sandbox, which is stopped again afterwards. Inside, it first
# makes a FAT32 and an exFAT volume (volumes.txt) and a loopback share.
# Needs the Windows Sandbox feature turned on.
$ErrorActionPreference = 'Stop'
$wsb = "$env:LOCALAPPDATA\Microsoft\WindowsApps\wsb.exe"
if (-not (Test-Path $wsb)) { throw 'wsb.exe not found. Turn on Windows Sandbox first.' }
if (((& $wsb list --raw | ConvertFrom-Json).WindowsSandboxEnvironments).Count -gt 0) {
    throw 'A Sandbox is already running. Close it first.'
}

$savedPath, $savedFlags = $env:PATH, $env:RUSTFLAGS
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:RUSTFLAGS = '-C target-feature=+crt-static'   # Sandbox has no VC++ runtime
Push-Location $PSScriptRoot
try {
    $build = cmd /c 'cargo test --no-run --test streams 2>&1'
    $code = $LASTEXITCODE
}
finally {
    Pop-Location
    $env:PATH, $env:RUSTFLAGS = $savedPath, $savedFlags
}
if ($code -ne 0) { $build; throw 'Build failed.' }
$exe = [regex]::Match(($build -join "`n"), '\((target[^)]+\.exe)\)').Groups[1].Value

$in = "$PSScriptRoot\target\sandbox\in"
$out = "$PSScriptRoot\target\sandbox\out"
New-Item -ItemType Directory -Force $in, $out | Out-Null
Remove-Item "$out\*" -Force
Copy-Item (Join-Path $PSScriptRoot $exe) "$in\test.exe" -Force
Copy-Item "$PSScriptRoot\volumes.txt" $in -Force
[IO.File]::WriteAllText("$in\run.cmd", (@(
    '@echo off'
    'mkdir C:\s7-vhd C:\s7-share C:\s7-work'
    'diskpart /s C:\s7-in\volumes.txt > C:\s7-out\setup.txt 2>&1'
    'net share s7=C:\s7-share /grant:everyone,full >> C:\s7-out\setup.txt 2>&1'
    'set S7_NTFS=C:\s7-work'
    'set S7_FAT32=R:\'
    'set S7_EXFAT=S:\'
    'set S7_SHARE=\\localhost\s7'
    'C:\s7-in\test.exe --include-ignored --nocapture --test-threads=1 > C:\s7-out\log.txt 2>&1'
    'echo %ERRORLEVEL% > C:\s7-out\done.txt'
) -join "`r`n"))

# Networking stays on: without it the loopback share fails with ERROR_NETWORK_UNREACHABLE (1231).
# Nothing here goes past \\localhost.
$config = "<Configuration><ClipboardRedirection>Disable</ClipboardRedirection><MappedFolders>" +
    "<MappedFolder><HostFolder>$in</HostFolder><SandboxFolder>C:\s7-in</SandboxFolder><ReadOnly>true</ReadOnly></MappedFolder>" +
    "<MappedFolder><HostFolder>$out</HostFolder><SandboxFolder>C:\s7-out</SandboxFolder><ReadOnly>false</ReadOnly></MappedFolder>" +
    "</MappedFolders><LogonCommand><Command>C:\s7-in\run.cmd</Command></LogonCommand></Configuration>"

$id = (& $wsb start --raw --config $config | ConvertFrom-Json).Id
if (-not $id) { throw 'Sandbox did not start.' }
try {
    # The logon command runs once a session is connected.
    Start-Process $wsb -ArgumentList 'connect', '--id', $id -WindowStyle Hidden
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while (-not (Test-Path "$out\done.txt")) {
        if ($timer.Elapsed.TotalMinutes -ge 8) { throw 'Timed out waiting for the tests.' }
        Start-Sleep -Milliseconds 500
    }
    'Setup:'; Get-Content "$out\setup.txt"
    Get-Content "$out\log.txt"
    $result = (Get-Content "$out\done.txt").Trim()
}
finally {
    & $wsb stop --id $id
}
exit [int]$result
