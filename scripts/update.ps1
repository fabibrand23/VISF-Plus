# Updates the VISF+:
#   1. fetches the newest official BBC Mods release tag from github.com/fxceless/bbc-mods,
#   2. moves the VISF+ commits on top of it (git rebase),
#   3. rebuilds and reinstalls into VODKA's mods folder.
# If upstream changed the same lines, the rebase is undone and your current version stays installed.
param([string]$GameDir, [string]$Tag)
. "$PSScriptRoot\common.ps1"
Assert-Toolchain

Push-Location $RepoRoot
try {
    $dirty = Get-ToolOutput git status --porcelain --untracked-files=no
    if ($dirty) { throw "You have uncommitted changes in $RepoRoot. Commit or stash them first." }

    Write-Step 'Checking github.com/fxceless/bbc-mods for a newer release'
    Invoke-Tool git fetch origin --tags --force
    $base = Get-ToolOutput git describe --tags --abbrev=0 | Select-Object -First 1
    if ($Tag) {
        $latest = $Tag
    } else {
        $latest = Get-ToolOutput git tag --list 'v*' --sort=-v:refname | Select-Object -First 1
    }
    Write-Host "    installed base: $base   newest release: $latest"

    if ($latest -and $latest -ne $base) {
        Write-Step "Rebasing VISF+ onto $latest"
        $old = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        git rebase --onto $latest $base 2>&1 | ForEach-Object { Write-Host "    $_" }
        $code = $LASTEXITCODE
        $ErrorActionPreference = $old
        if ($code -ne 0) {
            Get-ToolOutput git rebase --abort | Out-Null
            throw "Upstream $latest changed the same code as VISF+. Nothing was changed; your current version stays installed. (Ask for a merge of $latest.)"
        }
        Write-Ok "Now based on $latest"
    } else {
        Write-Ok 'Already on the newest release; rebuilding anyway.'
    }
} finally { Pop-Location }

& "$PSScriptRoot\install.ps1" -GameDir $GameDir -Build

