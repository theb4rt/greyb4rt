# Maintainer: b4rt
#
# Local build from the source tree: run `makepkg -si` from the project root.

pkgname=greyb4rt
pkgver=0.1.0
pkgrel=1
pkgdesc='GPU-accelerated terminal emulator for GNOME and Wayland (GTK4 + libadwaita + alacritty_terminal)'
arch=('x86_64')
license=('MIT')
depends=('gtk4' 'libadwaita' 'fontconfig' 'freetype2')
makedepends=('cargo')
optdepends=('ttf-jetbrains-mono-nerd: default font')
options=('!lto')

prepare() {
  cd "$startdir"
  export RUSTUP_TOOLCHAIN=stable
  cargo fetch --locked --target "$(rustc -vV | sed -n 's/host: //p')"
}

build() {
  cd "$startdir"
  export RUSTUP_TOOLCHAIN=stable
  export CARGO_TARGET_DIR="$srcdir/target"
  cargo build --release --locked --target-dir "$srcdir/target"
}

package() {
  cd "$startdir"

  install -Dm755 "$srcdir/target/release/greyb4rt" "$pkgdir/usr/bin/greyb4rt"

  install -Dm644 data/dev.b4rt.Greyb4rt.desktop \
    "$pkgdir/usr/share/applications/dev.b4rt.Greyb4rt.desktop"

  install -Dm644 data/icons/hicolor/scalable/apps/dev.b4rt.Greyb4rt.svg \
    "$pkgdir/usr/share/icons/hicolor/scalable/apps/dev.b4rt.Greyb4rt.svg"
  install -Dm644 data/icons/hicolor/symbolic/apps/dev.b4rt.Greyb4rt-symbolic.svg \
    "$pkgdir/usr/share/icons/hicolor/symbolic/apps/dev.b4rt.Greyb4rt-symbolic.svg"

  install -Dm644 data/config.example.toml \
    "$pkgdir/usr/share/doc/greyb4rt/config.example.toml"

  install -Dm644 LICENSE "$pkgdir/usr/share/licenses/greyb4rt/LICENSE"
}
