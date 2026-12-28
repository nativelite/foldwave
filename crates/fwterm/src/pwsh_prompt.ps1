# foldwave's shell integration for PowerShell (7 and Windows PowerShell 5.1).
# fwterm starts PowerShell with -NoExit -Command and this script, so it runs
# after the profile and wraps whatever prompt the profile left. Each prompt
# sends the last command's end and exit code (OSC 133 D), the directory
# (OSC 7) and the prompt's start and end (OSC 133 A, B), and names the
# window after the directory unless the profile named it itself.
$global:__foldwave_prompt = $function:prompt
$global:__foldwave_titled = $Host.UI.RawUI.WindowTitle -match '\.exe"?$'
function global:prompt {
    $ok = $global:?
    $code = 0
    if (-not $ok) {
        $code = 1
        if ($global:LASTEXITCODE) { $code = $global:LASTEXITCODE }
    }
    $e = [char]27
    $at = $executionContext.SessionState.Path.CurrentLocation
    $s = $e + ']133;D;' + $code + $e + '\'
    if ($at.Provider.Name -eq 'FileSystem' -and $at.ProviderPath -match '^[A-Za-z]:') {
        $url = $at.ProviderPath -replace '%', '%25' -replace '\\', '/'
        $s += $e + ']7;file://localhost/' + $url + $e + '\'
    }
    if ($global:__foldwave_titled) {
        try { $Host.UI.RawUI.WindowTitle = $at.Path } catch {}
    }
    # The profile's prompt sees the last command's status as it was.
    if (-not $ok) { Write-Error 'failed' -ErrorAction Ignore }
    $s + $e + ']133;A' + $e + '\' + $global:__foldwave_prompt.Invoke() + $e + ']133;B' + $e + '\'
}
