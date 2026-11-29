#!/bin/sh
# Installs `claude-usage` from the latest release.
#
#   curl -fsSL https://raw.githubusercontent.com/mortennordbye/claude-usage/main/scripts/install.sh | sh
#
# Environment:
#   CLAUDE_USAGE_VERSION   tag to install, e.g. v0.1.0 (default: latest release)
#   CLAUDE_USAGE_BIN_DIR   where the binary goes (default: ~/.local/bin)
#
# POSIX sh, so `| sh` works whatever the user's shell is.
set -eu

REPO="mortennordbye/claude-usage"
BIN_DIR="${CLAUDE_USAGE_BIN_DIR:-$HOME/.local/bin}"

die() {
  echo "error: $*" >&2
  exit 1
}

need() {
  command -v "$1" >/dev/null 2>&1 || die "$1 is needed to install"
}

need curl
need tar

case "$(uname -s)" in
  Darwin) platform="macos-universal" ;;
  Linux)
    case "$(uname -m)" in
      x86_64 | amd64) platform="linux-x86_64" ;;
      aarch64 | arm64) platform="linux-aarch64" ;;
      *) die "no prebuilt binary for $(uname -m). Build it: cargo install --git https://github.com/$REPO" ;;
    esac
    ;;
  *) die "claude-usage supports macOS and Linux only" ;;
esac

# /releases/latest redirects to the tag. Reading the redirect avoids JSON parsing and the
# API rate limit on unauthenticated calls.
version="${CLAUDE_USAGE_VERSION:-}"
if [ -z "$version" ]; then
  version=$(
    curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest" |
      sed 's|.*/tag/||'
  ) || die "could not find the latest version"
  [ -n "$version" ] || die "could not find the latest version"
fi

name="claude-usage-$version-$platform"
url="https://github.com/$REPO/releases/download/$version/$name.tar.gz"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

echo "==> Downloading $name"
curl -fsSL -o "$tmp/$name.tar.gz" "$url" || die "could not download $url"
curl -fsSL -o "$tmp/$name.tar.gz.sha256" "$url.sha256" || die "could not download the checksum"

echo "==> Checking the checksum"
(
  cd "$tmp"
  if command -v shasum >/dev/null 2>&1; then
    shasum -a 256 -c "$name.tar.gz.sha256" >/dev/null
  else
    need sha256sum
    sha256sum -c "$name.tar.gz.sha256" >/dev/null
  fi
) || die "checksum does not match, stopping"

tar -xzf "$tmp/$name.tar.gz" -C "$tmp"
mkdir -p "$BIN_DIR"
install -m 755 "$tmp/$name/claude-usage" "$BIN_DIR/claude-usage"

echo "claude-usage $version is installed: $BIN_DIR/claude-usage"
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) echo "Note: $BIN_DIR is not on your PATH. Add it:  export PATH=\"$BIN_DIR:\$PATH\"" ;;
esac
