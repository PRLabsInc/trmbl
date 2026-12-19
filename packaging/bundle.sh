#!/bin/zsh
set -euo pipefail
cd "${0:a:h}/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
build=${TRMBL_BUILD:-$(date +%Y%m%d%H%M)}
export TRMBL_BUILD=$build
arch=${ARCH:-arm64}
case $arch in
  arm64) target=aarch64-apple-darwin ;;
  x86_64) target=x86_64-apple-darwin ;;
  *) print "ARCH must be arm64 or x86_64"; exit 2 ;;
esac
export MACOSX_DEPLOYMENT_TARGET=13.0
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/home"$'\x1f'"--remap-path-prefix=$PWD=/trmbl"
export CFLAGS="-ffile-prefix-map=$HOME=/home"
if [[ ! -s data/cities.zst ]]; then
  places=$(mktemp -d)
  for month in $(date +%Y-%m) $(date -v-1m +%Y-%m); do
    curl -fsSL -o "$places/city.csv.gz" "https://download.db-ip.com/free/dbip-city-lite-$month.csv.gz" && break
  done
  python3 -I packaging/cities.py "$places/city.csv.gz" "$places/cities.raw"
  zstd -19 -q -f "$places/cities.raw" -o data/cities.zst
  rm -rf "$places"
fi
cargo build --release --locked --target $target
app=dist/trmbl.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
sed -e "s/@VERSION@/$version/" -e "s/@BUILD@/$build/" packaging/Info.plist > "$app/Contents/Info.plist"
plutil -lint -s "$app/Contents/Info.plist"
cp target/$target/release/trmbl "$app/Contents/MacOS/trmbl"
[[ "$(lipo -archs "$app/Contents/MacOS/trmbl")" == $arch ]]
work=$(mktemp -d)
xcrun actool packaging/trmbl.icon --compile "$work" --app-icon trmbl --output-partial-info-plist "$work/icon.plist" \
  --minimum-deployment-target 13.0 --platform macosx --target-device mac --errors --warnings >/dev/null
cp "$work/Assets.car" "$work/trmbl.icns" "$app/Contents/Resources/"
rm -rf "$work"
codesign --force --sign - --options runtime "$app"
codesign --verify --strict "$app"
print "Built trmbl $version (build $build) for $arch at $PWD/$app"
