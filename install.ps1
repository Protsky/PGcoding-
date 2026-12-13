# Installs the PG compiler on Windows from the latest GitHub release.
#
#   irm https://github.com/Protsky/PGcoding-/releases/latest/download/install.ps1 | iex
#
# $env:PG_VERSION = "v0.5.0"   a release other than the latest
# $env:PG_INSTALL = "DIR"      where pg.exe goes (default ~\.pg\bin)
# $env:GITHUB_TOKEN = "..."    needed while the repository is private
$ErrorActionPreference = "Stop"
$repo = "Protsky/PGcoding-"
$target = "x86_64-pc-windows-msvc"
$file = "pg-$target.zip"
$dest = if ($env:PG_INSTALL) { $env:PG_INSTALL } else { Join-Path $HOME ".pg\bin" }
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("pg-install-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null

function Fetch($name) {
    $out = Join-Path $tmp $name
    if ($env:GITHUB_TOKEN) {
        $h = @{ Authorization = "Bearer $env:GITHUB_TOKEN" }
        $rel = if ($env:PG_VERSION) { "tags/$env:PG_VERSION" } else { "latest" }
        $r = Invoke-RestMethod -Headers $h "https://api.github.com/repos/$repo/releases/$rel"
        $a = $r.assets | Where-Object { $_.name -eq $name } | Select-Object -First 1
        if (-not $a) { throw "the release has no $name" }
        $h.Accept = "application/octet-stream"
        Invoke-WebRequest -Headers $h $a.url -OutFile $out
    } elseif ($env:PG_VERSION) {
        Invoke-WebRequest "https://github.com/$repo/releases/download/$env:PG_VERSION/$name" -OutFile $out
    } else {
        Invoke-WebRequest "https://github.com/$repo/releases/latest/download/$name" -OutFile $out
    }
    $out
}

try {
    Write-Host "downloading $file"
    $zip = Fetch $file
    $sum = Fetch "$file.sha256"
    $want = ((Get-Content $sum -Raw).Split(" ")[0]).Trim().ToLower()
    $got = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
    if ($want -ne $got) { throw "checksum mismatch for $file" }
    Expand-Archive $zip -DestinationPath $tmp
    New-Item -ItemType Directory -Force -Path $dest | Out-Null
    Copy-Item (Join-Path $tmp "pg-$target\pg.exe") (Join-Path $dest "pg.exe") -Force
    Write-Host "installed $(& (Join-Path $dest 'pg.exe') version) to $dest\pg.exe"
    $path = [Environment]::GetEnvironmentVariable("Path", "User")
    if (-not ($path -split ";" | Where-Object { $_ -eq $dest })) {
        [Environment]::SetEnvironmentVariable("Path", "$dest;$path", "User")
        Write-Host "added $dest to your PATH (open a new terminal)"
    }
    if (-not (Get-Command gcc -ErrorAction SilentlyContinue)) {
        Write-Host "PG compiles through C: install MinGW-w64 gcc (for example with MSYS2: pacman -S mingw-w64-x86_64-gcc) and put it on PATH"
    }
} finally {
    Remove-Item -Recurse -Force $tmp
}
