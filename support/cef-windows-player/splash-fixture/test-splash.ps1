<#
.SYNOPSIS
  Custom startup screen end to end on Windows: roves bundle --splash with two splash modules,
  then the packaged player (log checks).

.DESCRIPTION
  Works on a copy of this fixture (package.json, dist/, the splash modules), never in place.
  The copy resolves @drincs/roves-api to the given checkout (built: dist/splash.mjs) through a
  directory junction, as an installed dependency would.
  1. splash-held.js: native Roves screen held (holdNative), released by the module after the
     game's load event, overlay with an imported SVG, finish after gameReady;
  2. splash-background.js: native solid colour with the bar, replaced by the overlay at its
     first frame.
  Each package runs once (isolated profile, auto close). The log must show the player's
  splash lines in order, the module's own lines (shadow root, imported image decoded, native
  state), a click dispatched while the overlay is up not reaching the game, and one dispatched
  after finish reaching it. Exit code 0 when every check passes.

.EXAMPLE
  pwsh support/cef-windows-player/splash-fixture/test-splash.ps1 -ShellZip roves_shell_windows.zip `
    -RovesCli roves-cli -RovesApi roves-api -Out $env:TEMP\roves-splash
#>
param(
  [Parameter(Mandatory)] [string] $ShellZip,
  # The roves-cli checkout, built (dist/cli.mjs).
  [Parameter(Mandatory)] [string] $RovesCli,
  # The roves-api checkout, built (dist/splash.mjs).
  [Parameter(Mandatory)] [string] $RovesApi,
  [Parameter(Mandatory)] [string] $Out,
  [int] $AutoCloseMs = 6000
)

$ErrorActionPreference = 'Stop'
$fixture = $PSScriptRoot
$cli = (Resolve-Path (Join-Path $RovesCli 'dist/cli.mjs')).Path
$ShellZip = (Resolve-Path $ShellZip).Path
$RovesApi = (Resolve-Path $RovesApi).Path
if (-not (Test-Path -LiteralPath (Join-Path $RovesApi 'dist/splash.mjs'))) { throw "$RovesApi is not built (no dist/splash.mjs)" }
if (Test-Path -LiteralPath $Out) { throw "$Out already exists" }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$script:failed = $false
trap {
  Write-Output "::error::splash: $($_.Exception.Message) (test-splash.ps1 line $($_.InvocationInfo.ScriptLineNumber))"
  exit 1
}

function Fail([string] $message) { Write-Output "::error::splash: $message"; $script:failed = $true }

# The players started from this test's packages only (never another play.exe on the machine).
function Get-OwnPlayers { Get-Process play -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($Out) } }

# --- the project copy ----------------------------------------------------------------------
$project = Join-Path $Out 'project'
New-Item -ItemType Directory -Force $project | Out-Null
Get-ChildItem -LiteralPath $fixture -Force | Where-Object Name -ne 'test-splash.ps1' | Copy-Item -Destination $project -Recurse
$scope = Join-Path $project 'node_modules\@drincs'
New-Item -ItemType Directory -Force $scope | Out-Null
New-Item -ItemType Junction -Path (Join-Path $scope 'roves-api') -Target $RovesApi | Out-Null

function New-Bundle([string] $name, [string] $module) {
  $dir = Join-Path $Out "bundle-$name"
  $ErrorActionPreference = 'Continue'
  $output = & node $cli bundle -c (Join-Path $project 'dist') --project-dir $project `
    --splash (Join-Path $project $module) --shell-zip $ShellZip --platform windows -n $name -o $dir 2>&1
  $code = $LASTEXITCODE
  $output | Where-Object { "$_" -match 'splash' } | ForEach-Object { Write-Host "::notice::splash bundle ${name}: $_" }
  if ($code -ne 0) {
    $output | Select-Object -Last 20 | ForEach-Object { Write-Host $_ }
    throw "roves bundle --splash $module failed (exit $code)"
  }
  $package = Join-Path $dir $name
  # The game content is packed (code.pack, roves-splash-assets.pack): the image itself is
  # checked at run time (the module logs its decoded size).
  foreach ($file in 'play.exe', 'game\roves-game.json', 'game\roves-splash-assets.pack') {
    if (-not (Test-Path -LiteralPath (Join-Path $package $file))) { throw "bundle ${name}: no $file" }
  }
  $splash = (Get-Content -Raw -LiteralPath (Join-Path $package 'game\roves-game.json') | ConvertFrom-Json).splash
  if ($splash.module -ne 'roves-splash/splash.js') { throw "bundle ${name}: roves-game.json splash.module is '$($splash.module)'" }
  return $package
}

# Runs the package once; checks that every pattern of $ordered appears, in that order, and
# that none of $absent does.
function Test-Run([string] $label, [string] $package, [string[]] $expected, [string[]] $ordered, [string[]] $absent) {
  Get-OwnPlayers | Stop-Process -Force
  $log = Join-Path $Out "player-$label.log"
  $arguments = @('--roves-isolated-profile', '--roves-no-error-dialog', "--roves-auto-close-ms=$AutoCloseMs",
    '--roves-timeout-ms=90000', "--roves-log=$log")
  $proc = Start-Process -FilePath (Join-Path $package 'play.exe') -ArgumentList $arguments -WorkingDirectory $Out -PassThru
  $null = $proc.Handle
  if (-not $proc.WaitForExit(180000)) {
    if (Test-Path -LiteralPath $log) {
      Get-Content -LiteralPath $log -Tail 40 | ForEach-Object { Write-Output "::notice::splash ${label} log: $_" }
    }
    Get-OwnPlayers | Stop-Process -Force
    Fail "${label}: the player did not exit in time"; return
  }
  $lines = if (Test-Path -LiteralPath $log) { @(Get-Content -LiteralPath $log) } else { @() }
  $lines | Select-String -Pattern ' splash |startup released|ROVES-CI' | ForEach-Object { Write-Output "::notice::splash ${label}: $($_.Line.Trim())" }
  foreach ($pattern in $expected) {
    if (-not ($lines | Select-String -CaseSensitive -Pattern $pattern -Quiet)) { Fail "${label}: missing $pattern" }
  }
  $previous = -1
  foreach ($pattern in $ordered) {
    $hit = $lines | Select-String -CaseSensitive -Pattern $pattern | Select-Object -First 1
    if (-not $hit) { Fail "${label}: missing $pattern"; continue }
    if ($hit.LineNumber -le $previous) { Fail "${label}: $pattern is out of order (line $($hit.LineNumber))" }
    $previous = $hit.LineNumber
  }
  foreach ($pattern in $absent) {
    $hit = $lines | Select-String -CaseSensitive -Pattern $pattern | Select-Object -First 1
    if ($hit) { Fail "${label}: unexpected $($hit.Line.Trim())" }
  }
  if ($proc.ExitCode -ne 0) { Fail "${label}: exit code $($proc.ExitCode)" }
}

$held = New-Bundle 'splash-held' 'splash-held.js'
$background = New-Bundle 'splash-background' 'splash-background.js'

$absent = @('ROVES-CI game click n=2', 'splash finished reason=(cap|error)', 'roves splash: the module failed', ' FAIL ')
# Ordered: only what the contract fixes. The player's own lines (attached, native release, native hidden,
# startup released) come from other threads and are checked for presence.
Test-Run 'held' $held `
  @('splash attached after_ms=\d+', 'splash native release$', 'splash native hidden reason=frame ', 'startup released generation=\d+ ',
    'ROVES-CI game loaded', 'exit code=0$') `
  @('splash declared mode=roves hold=true bar=false module=roves-splash/splash\.js$',
    'ROVES-CI splash held shown shadow=true img=240x120 mode=roves roves=true native=shown',
    'ROVES-CI splash held released native=released',
    'ROVES-CI splash held clicked-during phase=ready', 'splash finished reason=done elapsed_ms=\d+',
    'ROVES-CI splash held finished overlay-gone=true', 'ROVES-CI game click n=1') `
  $absent
Test-Run 'background' $background `
  @('splash attached after_ms=\d+', 'splash native hidden reason=', 'startup released generation=\d+ ',
    'ROVES-CI game loaded', 'exit code=0$') `
  @('splash declared mode=background hold=false bar=true module=roves-splash/splash\.js$',
    'ROVES-CI splash background shown shadow=true img=240x120 mode=background roves=true ',
    'ROVES-CI splash background clicked-during phase=ready', 'splash finished reason=done elapsed_ms=\d+',
    'ROVES-CI splash background finished overlay-gone=true', 'ROVES-CI game click n=1') `
  $absent

Start-Sleep -Seconds 2
if (Get-OwnPlayers) { Fail 'play.exe processes left running' }
if ($script:failed) { exit 1 }
Write-Output '::notice::splash: both native modes, the held release, the overlay with an imported image, the input guard and the finish checked in the packaged player'
