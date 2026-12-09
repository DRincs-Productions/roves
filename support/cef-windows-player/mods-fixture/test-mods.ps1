<#
.SYNOPSIS
  Mods and DLC end to end on Windows: roves mod create / pack / check, roves bundle --dlc and
  --no-mods, then the packaged player (log checks).

.DESCRIPTION
  Works on a copy of the game project (package.json, package-lock.json, dist/), never in the
  project itself.
  1. creates the official test DLC (roves mod create --kind dlc) with dlc.ts and an
     overrides/index.html that loads it on the game page;
  2. roves bundle --dlc with the given player zip (package A);
  3. creates the test mod against package A (roves mod create --kind mod), packs and checks it,
     and puts it in A's mods/ folder;
  4. package B: A with the official DLC replaced by a repacked one (not recognized);
  5. package C: roves bundle --no-mods, with the mod in mods/;
  6. runs A, B and C (isolated profile, auto close) and checks the player log.
  Exit code 0 when every check passes. Package A is left in <Out>\bundle\vnt-mods.

.EXAMPLE
  pwsh support/cef-windows-player/mods-fixture/test-mods.ps1 -ShellZip roves_shell_windows.zip `
    -Game ..\visual-novel-template -RovesCli roves-cli -Out $env:TEMP\roves-mods
#>
param(
  [Parameter(Mandatory)] [string] $ShellZip,
  # The game project, built: package.json, package-lock.json and dist/ (with index.html).
  [Parameter(Mandatory)] [string] $Game,
  # The roves-cli checkout, built (dist/cli.mjs).
  [Parameter(Mandatory)] [string] $RovesCli,
  [Parameter(Mandatory)] [string] $Out,
  [int] $AutoCloseMs = 15000
)

$ErrorActionPreference = 'Stop'
$fixture = $PSScriptRoot
$cli = (Resolve-Path (Join-Path $RovesCli 'dist/cli.mjs')).Path
$ShellZip = (Resolve-Path $ShellZip).Path
$Game = (Resolve-Path $Game).Path
if (Test-Path -LiteralPath $Out) { throw "$Out already exists" }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$script:failed = $false
# Any exception becomes a GitHub annotation (a plain throw is only in the raw log).
trap {
  Write-Output "::error::mods: $($_.Exception.Message) (test-mods.ps1 line $($_.InvocationInfo.ScriptLineNumber))"
  exit 1
}

# UTF-8 without BOM in Windows PowerShell 5.1 and PowerShell 7.
function Write-Utf8([string] $path, [string] $text) {
  [System.IO.File]::WriteAllText($path, $text, (New-Object System.Text.UTF8Encoding $false))
}

function Fail([string] $message) { Write-Output "::error::mods: $message"; $script:failed = $true }

function Invoke-Native([string] $what, [scriptblock] $command) {
  # stdout is returned (JSON results); stderr goes to a file, shown when the command fails.
  # Windows PowerShell 5.1 turns a native command's stderr into error records: never stop on
  # those, only on the exit code.
  $ErrorActionPreference = 'Continue'
  $stderr = [System.IO.Path]::GetTempFileName()
  $output = & $command 2> $stderr
  $code = $LASTEXITCODE
  $errors = @(Get-Content -LiteralPath $stderr | ForEach-Object { "$_" } |
    Where-Object { $_ -and $_ -notmatch 'ExperimentalWarning|Support for loading ES Module|--trace-warnings' })
  Remove-Item -LiteralPath $stderr -ErrorAction SilentlyContinue
  $errors | ForEach-Object { Write-Host $_ }
  if ($code -ne 0) {
    $output | Select-Object -Last 20 | ForEach-Object { Write-Host $_ }
    $tail = ($errors + @($output) | Select-Object -Last 8) -join ' | '
    throw "$what failed (exit $code): $tail"
  }
  return $output
}

function Roves {
  $rovesArgs = $args
  Invoke-Native "roves $($rovesArgs -join ' ')" { node $cli @rovesArgs }
}

# --- the game project copy -------------------------------------------------------------
$project = Join-Path $Out 'game'
New-Item -ItemType Directory -Force $project | Out-Null
Copy-Item -LiteralPath (Join-Path $Game 'package.json'), (Join-Path $Game 'package-lock.json') -Destination $project
Copy-Item -LiteralPath (Join-Path $Game 'dist') -Destination (Join-Path $project 'dist') -Recurse
$dist = Join-Path $project 'dist'

# $shared: the game's libraries the add-on imports (',' for none; Windows PowerShell 5.1 drops
# an empty argument).
function New-Addon([string] $kind, [string] $gameArg, [string] $id, [string] $name, [string] $dir, [string] $source, [string] $shared) {
  Roves mod create $dir --kind $kind --game $gameArg --id $id --name $name `
    --description "Roves CI test $kind" --author 'Roves CI' --shared $shared --install --yes | Out-Null
  $src = Join-Path $dir 'src'
  Copy-Item -LiteralPath (Join-Path $fixture 'badge.ts') -Destination $src
  Copy-Item -LiteralPath (Join-Path $fixture $source) -Destination (Join-Path $src 'index.ts') -Force
  Push-Location $dir
  try { Invoke-Native "npm run build ($id)" { npm run build } | Out-Null } finally { Pop-Location }
  if (-not (Test-Path -LiteralPath (Join-Path $dir 'dist/index.js'))) { throw "$id has no dist/index.js" }
}

# --- 1. the official DLC -----------------------------------------------------------------
$dlcId = '@roves-ci/test-dlc'
$dlcDir = Join-Path $project 'dlc-src/test-dlc'
New-Addon dlc $project $dlcId 'Roves CI test DLC' $dlcDir 'dlc.ts' ','
# The DLC replaces the game page with the same page plus its own module.
$page = Get-Content -Raw -LiteralPath (Join-Path $dist 'index.html')
$tag = "<script type=`"module`" src=`"/__mods/$dlcId/dist/index.js`"></script>"
if ($page -notmatch '</head>') { throw 'dist/index.html has no </head>' }
$overrides = Join-Path $dlcDir 'overrides'
New-Item -ItemType Directory -Force $overrides | Out-Null
Write-Utf8 (Join-Path $overrides 'index.html') ($page -replace '</head>', "$tag</head>")

# --- 2. package A: roves bundle --dlc ------------------------------------------------------
function New-Bundle([string] $outDir, [string[]] $extra) {
  $json = Roves bundle -c $dist -p windows --shell-zip $ShellZip --project-dir $project `
    --dlc $dlcDir -o $outDir -n vnt-mods --json @extra
  $result = ($json -join "`n") | ConvertFrom-Json
  $bundle = @($result)[0].bundleDir
  if (-not $bundle -or -not (Test-Path -LiteralPath (Join-Path $bundle 'play.exe'))) { throw "roves bundle: no play.exe in '$bundle'" }
  return $bundle
}
$packageA = New-Bundle (Join-Path $Out 'bundle') @()
$recorded = Get-Content -Raw -LiteralPath (Join-Path $packageA 'game/roves-game.json') | ConvertFrom-Json
if (-not $recorded.dlc.$dlcId) { Fail "game/roves-game.json does not record $dlcId" }
foreach ($lib in 'pixi.js', '@drincs/pixi-vn') {
  if (-not $recorded.shared.$lib) { throw "game/roves-game.json does not share $lib (the game must build it as an entry chunk)" }
}
Write-Output "::notice::mods: the game shares $(($recorded.shared.PSObject.Properties | ForEach-Object { "$($_.Name)@$($_.Value.version)" }) -join ', ')"
Write-Output "::notice::mods: package A $packageA, dlc/: $((Get-ChildItem (Join-Path $packageA 'dlc')).Name -join ', ')"

# --- 3. the mod, against package A -------------------------------------------------------
$modId = '@roves-ci/test-mod'
$modDir = Join-Path $Out 'test-mod'
# The mod draws on the game canvas with the game's own pixi.js and @drincs/pixi-vn.
New-Addon mod $packageA $modId 'Roves CI test mod' $modDir 'mod.ts' 'pixi.js,@drincs/pixi-vn'
$packed = (Roves mod pack $modDir -o (Join-Path $Out 'addons') --json) -join "`n" | ConvertFrom-Json
Write-Output "::notice::mods: packed $($packed.path) ($($packed.files) files)"
$check = (Invoke-Native 'roves mod check' { node $cli mod check $packed.path --game $packageA --json }) -join "`n" | ConvertFrom-Json
if (-not $check.compatible) { Fail "roves mod check: $($check.problems -join '; ')" }
New-Item -ItemType Directory -Force (Join-Path $packageA 'mods') | Out-Null
Copy-Item -LiteralPath $packed.path -Destination (Join-Path $packageA 'mods')

# --- 4. package B: an unofficial copy of the DLC -----------------------------------------
$fakeDir = Join-Path $Out 'fake-dlc'
New-Item -ItemType Directory -Force $fakeDir | Out-Null
Get-ChildItem -LiteralPath $dlcDir -Force | Where-Object Name -ne 'node_modules' | Copy-Item -Destination $fakeDir -Recurse
$manifest = Get-Content -Raw -LiteralPath (Join-Path $fakeDir 'package.json') | ConvertFrom-Json
$manifest.description = 'Not the official DLC'
Write-Utf8 (Join-Path $fakeDir 'package.json') ($manifest | ConvertTo-Json -Depth 20)
$fakeProject = Join-Path $Out 'fake-project'
New-Item -ItemType Directory -Force $fakeProject | Out-Null
Copy-Item -LiteralPath (Join-Path $project 'package.json') -Destination $fakeProject
$fake = (Roves mod pack $fakeDir -o (Join-Path $Out 'fake') --project-dir $fakeProject --json) -join "`n" | ConvertFrom-Json
$packageB = Join-Path $Out 'package-b'
Copy-Item -LiteralPath $packageA -Destination $packageB -Recurse
$official = Get-ChildItem -LiteralPath (Join-Path $packageB 'dlc') -Filter '*.rovesmod'
if ($official.Count -ne 1) { throw "package B: expected one DLC file, found $($official.Count)" }
Copy-Item -LiteralPath $fake.path -Destination $official[0].FullName -Force

# --- 5. package C: --no-mods ---------------------------------------------------------------
$packageC = New-Bundle (Join-Path $Out 'bundle-no-mods') @('--no-mods')
New-Item -ItemType Directory -Force (Join-Path $packageC 'mods') | Out-Null
Copy-Item -LiteralPath $packed.path -Destination (Join-Path $packageC 'mods')

# --- 6. runs -------------------------------------------------------------------------------
function Test-Run([string] $label, [string] $package, [string[]] $expected, [string[]] $absent) {
  Get-Process play -ErrorAction SilentlyContinue | Stop-Process -Force
  $log = Join-Path $Out "player-$label.log"
  $arguments = @('--roves-isolated-profile', '--roves-no-error-dialog', "--roves-auto-close-ms=$AutoCloseMs",
    '--roves-timeout-ms=90000', "--roves-log=$log")
  $proc = Start-Process -FilePath (Join-Path $package 'play.exe') -ArgumentList $arguments -WorkingDirectory $Out -PassThru
  $null = $proc.Handle
  if (-not $proc.WaitForExit(180000)) {
    # The processes still alive and the end of the log show where the player hung.
    Get-CimInstance Win32_Process -Filter "Name = 'play.exe'" | ForEach-Object {
      $type = if ($_.CommandLine -match '--type=([\w-]+)') { $Matches[1] } else { 'browser' }
      Write-Output "::notice::mods ${label}: still running pid=$($_.ProcessId) type=$type"
    }
    if (Test-Path -LiteralPath $log) {
      Get-Content -LiteralPath $log -Tail 40 | ForEach-Object { Write-Output "::notice::mods ${label} log: $_" }
    }
    Get-Process play -ErrorAction SilentlyContinue | Stop-Process -Force
    Fail "${label}: the player did not exit in time"; return
  }
  $lines = if (Test-Path -LiteralPath $log) { @(Get-Content -LiteralPath $log) } else { @() }
  $lines | Select-String -Pattern ' mods |ROVES-CI' | ForEach-Object { Write-Output "::notice::mods ${label}: $($_.Line.Trim())" }
  foreach ($pattern in $expected) {
    if (-not ($lines | Select-String -CaseSensitive -Pattern $pattern -Quiet)) { Fail "${label}: missing $pattern" }
  }
  foreach ($pattern in $absent) {
    $hit = $lines | Select-String -CaseSensitive -Pattern $pattern | Select-Object -First 1
    if ($hit) { Fail "${label}: unexpected $($hit.Line.Trim())" }
  }
  if ($proc.ExitCode -ne 0) { Fail "${label}: exit code $($proc.ExitCode)" }
}

$d = [regex]::Escape("$dlcId@0.1.0"); $m = [regex]::Escape("$modId@0.1.0")
$dlcRun = [regex]::Escape("ROVES-CI activated $dlcId kind=dlc")
$modRun = [regex]::Escape("ROVES-CI activated $modId kind=mod")
Test-Run 'a-dlc-and-mod' $packageA `
  @("mods game=\S+ mods_allowed=true found=2 active=2 \[$d $m\]$", $dlcRun, $modRun,
    [regex]::Escape("ROVES-CI loadAll $dlcId=ok $modId=ok"), 'ROVES-CI pixi drew star same-pixi=true ',
    'exit code=0$') `
  @('ROVES-CI .*=failed', ' FAIL ')
Test-Run 'b-unofficial-dlc' $packageB `
  @("mods game=\S+ mods_allowed=true found=1 active=1 \[$m\] notes: skipped .*differs from the official one", 'exit code=0$') `
  @('ROVES-CI', ' FAIL ')
Test-Run 'c-no-mods' $packageC `
  @("mods game=\S+ mods_allowed=false found=1 active=1 \[$d\]$", $dlcRun,
    ([regex]::Escape("ROVES-CI loadAll $dlcId=ok") + '"$'), 'exit code=0$') `
  @($modRun, ' FAIL ')

Start-Sleep -Seconds 2
if (Get-Process play -ErrorAction SilentlyContinue) { Fail 'play.exe processes left running' }
if ($script:failed) { exit 1 }
Write-Output '::notice::mods: official DLC loaded and run, mod enabled and run (drawing with the shared pixi.js), unofficial DLC refused, --no-mods keeps the DLC only'
