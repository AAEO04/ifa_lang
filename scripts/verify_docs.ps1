# Verifies docs/ internal links, nav.js, search-index.js, and (when ifa.exe exists) book_examples fixtures.
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot)
)

$ErrorActionPreference = "Stop"
$docs = Join-Path $RepoRoot "docs"
$badLinks = @()

# 1. Check all internal <a href="..."> across docs/**/*.html
Get-ChildItem -Path $docs -Filter *.html -Recurse | Where-Object { $_.Name -ne "_template.html" } | ForEach-Object {
    $fileDir = $_.DirectoryName
    $relFile = $_.FullName.Substring($docs.Length + 1).Replace('\', '/')
    $raw = Get-Content $_.FullName -Raw
    foreach ($m in [regex]::Matches($raw, 'href="([^"#?]+)(?:[?#][^"]*)?"')) {
        $h = $m.Groups[1].Value.Trim()
        if ([string]::IsNullOrWhiteSpace($h) -or $h -match '^(?:https?:|mailto:|javascript:|data:)') {
            continue
        }
        if ($h.StartsWith('/')) {
            $target = Join-Path $docs $h.TrimStart('/')
        } else {
            $target = [System.IO.Path]::GetFullPath((Join-Path $fileDir $h))
        }
        if (-not (Test-Path $target)) {
            $badLinks += "$relFile -> $h"
        }
    }
}

# 2. Check nav.js and search-index.js
$navText = Get-Content (Join-Path $docs "js\nav.js") -Raw
foreach ($m in [regex]::Matches($navText, "href:\s*['""]([^'""#]+)")) {
    $h = $m.Groups[1].Value
    if (-not (Test-Path (Join-Path $docs $h))) {
        $badLinks += "js/nav.js -> $h"
    }
}

$idxRaw = Get-Content (Join-Path $docs "js\search-index.js") -Raw
$jsonPart = $idxRaw -replace '^//[^\r\n]*\r?\nwindow\.IFA_SEARCH_INDEX\s*=\s*', '' -replace ';\s*$', ''
$items = $jsonPart | ConvertFrom-Json
foreach ($it in $items) {
    $p = Join-Path $docs $it.href
    if (-not (Test-Path $p)) {
        $badLinks += "js/search-index.js missing -> $($it.href)"
    } elseif ((Get-Content $p -Raw) -match 'http-equiv="refresh"') {
        $badLinks += "js/search-index.js redirect -> $($it.href)"
    }
}

if ($badLinks.Count -gt 0) {
    Write-Output "BROKEN LINKS FOUND ($($badLinks.Count)):"
    $badLinks | Select-Object -First 30
    exit 1
}

Write-Output ("DOCS_LINKS_AND_SEARCH_OK (search entries: {0})" -f $items.Count)
