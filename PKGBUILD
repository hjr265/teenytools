# Maintainer: Mahmud Ridwan <m@hjr265.me>
pkgname=teenytools
pkgver=0.1.0
pkgrel=1
epoch=
pkgdesc="A small utility suite written in Rust"
arch=('x86_64')
url="https://github.com/hjr265/utools"
license=('MIT')
depends=()
makedepends=('rustup' 'cargo' 'clang' 'tree-sitter')
source=()
sha256sums=()

build() {
    cd "$srcdir/.."

    CFLAGS="${CFLAGS/ -flto=auto/}" LDFLAGS="${LDFLAGS/ -flto=auto/}" \
        cargo build --release --frozen
}

package() {
    cd "$srcdir/.."

    # Binary
    install -Dm755 "target/release/teenytools" \
        "$pkgdir/usr/bin/teenytools"

    # Desktop Entry
    install -Dm644 "assets/desktop/teenytools.desktop" \
        "$pkgdir/usr/share/applications/teenytools.desktop"

    # Icon
    install -Dm644 "assets/icons/teenytools_256.png" \
        "$pkgdir/usr/share/icons/hicolor/256x256/apps/teenytools.png"
}
