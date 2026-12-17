# Runs inside the Sandbox next to the tests. Records every window the test
# process opens (Windows' own prompts) to C:\s4-out\dialogs.txt and answers
# each with "No". Stops when the tests finish.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms
$log = 'C:\s4-out\dialogs.txt'
$seen = @{}
$root = [System.Windows.Automation.AutomationElement]::RootElement
$children = [System.Windows.Automation.TreeScope]::Children
while (-not (Test-Path 'C:\s4-out\done.txt')) {
    foreach ($process in @(Get-Process -Name test -ErrorAction SilentlyContinue)) {
        $mine = New-Object System.Windows.Automation.PropertyCondition(
            [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $process.Id)
        foreach ($window in $root.FindAll($children, $mine)) {
            $handle = $window.Current.NativeWindowHandle
            if ($seen.ContainsKey($handle)) { continue }
            $seen[$handle] = $true
            Start-Sleep -Milliseconds 500   # let the dialog finish drawing its text
            $text = ($window.FindAll([System.Windows.Automation.TreeScope]::Descendants,
                    [System.Windows.Automation.Condition]::TrueCondition) |
                ForEach-Object { $_.Current.Name } | Where-Object { $_ }) -join ' | '
            Add-Content $log "$($window.Current.Name): $text"
            # The shell draws Yes and No as panes, not buttons, so use the keyboard.
            $window.SetFocus()
            [System.Windows.Forms.SendKeys]::SendWait('n')
        }
    }
    Start-Sleep -Milliseconds 200
}
