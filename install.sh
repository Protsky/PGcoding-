#!/bin/sh
# Installs the PG compiler from the latest GitHub release.
#
#   curl -fsSL https://github.com/Protsky/PGcoding-/releases/latest/download/install.sh | sh
#
# PG_VERSION=v0.6.0-beta.1  a release other than the latest (pre-releases need it)
# PG_INSTALL=DIR     where `pg` goes (default ~/.pg/bin)
# GITHUB_TOKEN=...   needed while the repository is private
# PG_DOWNLOAD_BASE   download from this URL instead of GitHub (mirrors, tests)
set -eu

repo="Protsky/PGcoding-"
dest="${PG_INSTALL:-$HOME/.pg/bin}"

say() { printf '%s\n' "$*" >&2; }
die() { say "error: $*"; exit 1; }

case "$(uname -s)" in
  Linux) os=unknown-linux-gnu ;;
  Darwin) os=apple-darwin ;;
  *) die "unsupported system $(uname -s) (on Windows use install.ps1)" ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch=x86_64 ;;
  arm64 | aarch64) arch=aarch64 ;;
  *) die "unsupported processor $(uname -m)" ;;
esac
target="$arch-$os"
file="pg-$target.tar.gz"

command -v curl > /dev/null || die "curl is needed"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

fetch() { # NAME -> $tmp/NAME
  if [ -n "${PG_DOWNLOAD_BASE:-}" ]; then
    curl -fsSL "$PG_DOWNLOAD_BASE/$1" -o "$tmp/$1"
  elif [ -n "${GITHUB_TOKEN:-}" ]; then
    # a private repository: find the asset through the API
    rel="latest"
    [ -n "${PG_VERSION:-}" ] && rel="tags/$PG_VERSION"
    [ -f "$tmp/release.json" ] || curl -fsSL -H "Authorization: Bearer $GITHUB_TOKEN" \
      "https://api.github.com/repos/$repo/releases/$rel" -o "$tmp/release.json"
    url=$(tr ',' '\n' < "$tmp/release.json" | grep -B3 "\"name\": *\"$1\"" | sed -n 's/.*"url": *"\([^"]*\)".*/\1/p' | head -1)
    [ -n "$url" ] || die "the release has no $1"
    curl -fsSL -H "Authorization: Bearer $GITHUB_TOKEN" -H "Accept: application/octet-stream" "$url" -o "$tmp/$1"
  elif [ -n "${PG_VERSION:-}" ]; then
    curl -fsSL "https://github.com/$repo/releases/download/$PG_VERSION/$1" -o "$tmp/$1"
  else
    curl -fsSL "https://github.com/$repo/releases/latest/download/$1" -o "$tmp/$1"
  fi
}

say "downloading $file"
fetch "$file" || die "cannot download $file"
fetch "$file.sha256" || die "cannot download $file.sha256"
want=$(cut -d' ' -f1 < "$tmp/$file.sha256")
if command -v sha256sum > /dev/null; then got=$(sha256sum "$tmp/$file" | cut -d' ' -f1)
else got=$(shasum -a 256 "$tmp/$file" | cut -d' ' -f1); fi
[ "$want" = "$got" ] || die "checksum mismatch for $file"

tar -xzf "$tmp/$file" -C "$tmp"
mkdir -p "$dest"
cp "$tmp/pg-$target/pg" "$dest/pg"
chmod +x "$dest/pg"
say "installed $("$dest/pg" version) to $dest/pg"

case ":$PATH:" in
  *":$dest:"*) ;;
  *) say "add it to your PATH:  export PATH=\"$dest:\$PATH\"" ;;
esac
command -v cc > /dev/null || command -v gcc > /dev/null || command -v clang > /dev/null ||
  say "PG compiles through C: install a C compiler (gcc or clang) too"
