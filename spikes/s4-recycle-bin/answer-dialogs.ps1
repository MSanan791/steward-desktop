# Runs inside the Sandbox next to the tests. Records every window the test
# process opens (Windows' own prompts) to C:\s4-out\dialogs.txt and answers it
# with the key in C:\s4-out\answer.txt ("y" or "n"; "n" if the file is absent).
# Stops when the tests finish.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms
$log = 'C:\s4-out\dialogs.txt'
$seen = @{}
$root = [System.Windows.Automation.AutomationElement]::RootElement
$children = [System.Windows.Automation.TreeScope]::Children
$descendants = [System.Windows.Automation.TreeScope]::Descendants
$any = [System.Windows.Automation.Condition]::TrueCondition

function Get-Names($window) {
    @($window.FindAll($descendants, $any) | ForEach-Object { $_.Current.Name } | Where-Object { $_ })
}

while (-not (Test-Path 'C:\s4-out\done.txt')) {
    foreach ($process in @(Get-Process -Name test -ErrorAction SilentlyContinue)) {
        $mine = New-Object System.Windows.Automation.PropertyCondition(
            [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $process.Id)
        foreach ($window in $root.FindAll($children, $mine)) {
            $handle = $window.Current.NativeWindowHandle
            if ($seen.ContainsKey($handle)) { continue }
            $seen[$handle] = $true
            # Wait until the dialog has drawn its Yes and No, at most 10 seconds.
            $timer = [Diagnostics.Stopwatch]::StartNew()
            do { $names = Get-Names $window }
            until (($names -contains 'Yes' -and $names -contains 'No') -or $timer.Elapsed.TotalSeconds -ge 10)
            $key = if (Test-Path 'C:\s4-out\answer.txt') { (Get-Content 'C:\s4-out\answer.txt').Trim() } else { 'n' }
            # UTF-8, as the tests read it; ANSI would turn non-ASCII names in dialogs into invalid UTF-8.
            Add-Content $log -Encoding UTF8 "$($window.Current.Name): $($names -join ' | ') => answered $key"
            # The shell draws Yes and No as panes, not buttons, so use the keyboard.
            $window.SetFocus()
            [System.Windows.Forms.SendKeys]::SendWait($key)
        }
    }
    Start-Sleep -Milliseconds 200
}
