# Prints the part of CHANGELOG.md that describes the tagged version.
# Fails when the tag does not match Cargo.toml or the changes are not described.
param([Parameter(Mandatory)][string]$Tag)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$version = $Tag -replace '^v', ''
$cargo = [IO.File]::ReadAllText("$root/Cargo.toml")
if ($cargo -notmatch "(?m)^version = `"$([regex]::Escape($version))`"\r?$") { throw "Cargo.toml has a different version than $Tag" }
$text = [IO.File]::ReadAllText("$root/CHANGELOG.md")
$found = [regex]::Match($text, "(?ms)^## $([regex]::Escape($version))\b[^\n]*\n(.*?)(?=^## |\z)")
$notes = $found.Groups[1].Value.Trim()
if (-not $notes) { throw "CHANGELOG.md does not describe $version" }
$notes
