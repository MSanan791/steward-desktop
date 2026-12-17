# Builds the S4 tests and runs them inside a fresh Windows Sandbox, which is
# stopped again afterwards. Needs the Windows Sandbox feature turned on.
# answer-dialogs.ps1 runs beside the tests and answers Windows' prompts as each test asks.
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
    $build = cmd /c 'cargo test --no-run --test recycle 2>&1'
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
Copy-Item "$PSScriptRoot\answer-dialogs.ps1" $in -Force
[IO.File]::WriteAllText("$in\run.cmd", "@echo off`r`nstart `"`" powershell -NoProfile -ExecutionPolicy Bypass -File C:\s4-in\answer-dialogs.ps1`r`nC:\s4-in\test.exe --test-threads=1 > C:\s4-out\log.txt 2>&1`r`necho %ERRORLEVEL% > C:\s4-out\done.txt`r`n")

$config = "<Configuration><Networking>Disable</Networking><ClipboardRedirection>Disable</ClipboardRedirection><MappedFolders>" +
    "<MappedFolder><HostFolder>$in</HostFolder><SandboxFolder>C:\s4-in</SandboxFolder><ReadOnly>true</ReadOnly></MappedFolder>" +
    "<MappedFolder><HostFolder>$out</HostFolder><SandboxFolder>C:\s4-out</SandboxFolder><ReadOnly>false</ReadOnly></MappedFolder>" +
    "</MappedFolders><LogonCommand><Command>C:\s4-in\run.cmd</Command></LogonCommand></Configuration>"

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
    Get-Content "$out\log.txt"
    if (Test-Path "$out\dialogs.txt") { 'Dialogs Windows showed:'; Get-Content -Encoding UTF8 "$out\dialogs.txt" }
    $result = (Get-Content "$out\done.txt").Trim()
}
finally {
    & $wsb stop --id $id
}
exit [int]$result
