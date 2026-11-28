[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Tag,
    [string]$EventCommit
)
$ErrorActionPreference = 'Stop'
if ($Tag -cnotmatch '^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?\z') {
    throw "Invalid release tag: $Tag"
}
function Read-Git([string[]]$Arguments) {
    $output = & git @Arguments
    if ($LASTEXITCODE -ne 0) { throw "Cannot resolve release source: git $Arguments" }
    return ($output -join "`n")
}
$commit = Read-Git @('rev-parse', '--verify', "refs/tags/${Tag}^{commit}")
if ($EventCommit -and (Read-Git @('rev-parse', '--verify', "${EventCommit}^{commit}")) -cne $commit) {
    throw 'The pushed tag no longer points to the event commit.'
}
$version = $Tag.Substring(1)
$package = (Read-Git @('show', "${commit}:muse-connector/package.json")) | ConvertFrom-Json
$tauri = (Read-Git @('show', "${commit}:muse-connector/src-tauri/tauri.conf.json")) | ConvertFrom-Json
$cargo = Read-Git @('show', "${commit}:muse-connector/src-tauri/Cargo.toml")
$packageSection = [regex]::Match($cargo, '(?ms)^\[package\]\s*$\n(.*?)(?=^\[|\z)')
$cargoVersion = [regex]::Match($packageSection.Groups[1].Value, '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
if ($package.version -cne $version -or $tauri.version -cne $version -or $cargoVersion -cne $version) {
    throw "Release tag $Tag does not match all three package versions at $commit."
}
[pscustomobject]@{ Tag = $Tag; Version = $version; Commit = $commit }
