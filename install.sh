#!/usr/bin/env sh
# Flint installer (adapted from standard POSIX installer patterns: Zed / Starship)
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/wheelshed/flint/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/wheelshed/flint/main/install.sh | FLINT_VERSION=v0.11.0 sh

set -eu

REPO="wheelshed/flint"
ASSET="flint-linux-x86_64.tar.gz"
VERSION="${FLINT_VERSION:-latest}"

info() {
    printf '==> %s\n' "$*"
}

error() {
    printf '错误: %s\n' "$*" >&2
    exit 1
}

download() {
    url="$1"
    dest="$2"
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL "$url" -o "$dest"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "$dest" "$url"
    else
        error "未找到 curl 或 wget，无法下载安装包。"
    fi
}

main() {
    os="$(uname -s)"
    arch="$(uname -m)"

    if [ "$os" != "Linux" ]; then
        error "Flint 仅支持 Linux（当前系统: $os）。"
    fi

    case "$arch" in
        x86_64 | amd64) ;;
        *) error "预编译包目前仅提供 x86_64 架构（当前架构: $arch）。" ;;
    esac

    if [ "$VERSION" = "latest" ]; then
        base_url="https://github.com/$REPO/releases/latest/download"
    else
        case "$VERSION" in
            v*) ;;
            *) VERSION="v$VERSION" ;;
        esac
        base_url="https://github.com/$REPO/releases/download/$VERSION"
    fi

    if [ -n "${TMPDIR:-}" ] && [ -d "$TMPDIR" ]; then
        tmp="$(mktemp -d "$TMPDIR/flint-XXXXXX")"
    else
        tmp="$(mktemp -d "/tmp/flint-XXXXXX")"
    fi
    trap 'rm -rf "$tmp"' EXIT INT TERM

    info "正在下载 Flint ($VERSION)..."
    download "$base_url/$ASSET" "$tmp/$ASSET"

    if command -v sha256sum >/dev/null 2>&1; then
        if download "$base_url/$ASSET.sha256" "$tmp/$ASSET.sha256" 2>/dev/null; then
            (cd "$tmp" && sha256sum -c "$ASSET.sha256" >/dev/null) \
                || error "安装包 SHA256 校验失败。"
        fi
    fi

    tar -xzf "$tmp/$ASSET" -C "$tmp" flint
    chmod +x "$tmp/flint"

    # 停止已在后台运行的旧实例，避免单实例锁阻止新版本启动
    if command -v pkill >/dev/null 2>&1; then
        if pkill -x flint 2>/dev/null; then
            sleep 0.2 2>/dev/null || sleep 1
        fi
    fi

    "$tmp/flint" --install
}

main "$@"
