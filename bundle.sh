#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH" MACOSX_DEPLOYMENT_TARGET=14.0
app=dist/Molvo.app
icon=${APP_ICON:-Echo}
menu=${MENU_ICON:-Echo}
for name in "$icon" "$menu"; do
    case "$name" in
        Ribbon|Reply|Capsule|Echo) ;;
        *) echo "Неизвестная иконка: $name" >&2; exit 1 ;;
    esac
done
cargo build --release --locked
stage=$(mktemp -d "$PWD/target/brand.XXXXXX")
trap 'rm -rf "$stage"' EXIT
# Имя ресурса в Info.plist остаётся одним и тем же для любой композиции.
cp -R "brand/$icon/$icon.icon" "$stage/Molvo.icon"
mkdir "$stage/compiled"
xcrun actool "$stage/Molvo.icon" --compile "$stage/compiled" --app-icon Molvo \
    --platform macosx --target-device mac --minimum-deployment-target "$MACOSX_DEPLOYMENT_TARGET" \
    --output-partial-info-plist "$stage/icon.plist" --output-format human-readable-text --warnings --errors
resources="$app/Contents/Resources"
mkdir -p "$app/Contents/MacOS" "$resources/Licenses"
cp target/release/molvo "$app/Contents/MacOS/molvo"
cp Info.plist "$app/Contents/"
cp "$stage/compiled/Assets.car" "$stage/compiled/Molvo.icns" "$resources/"
cp "brand/$menu/${menu}Template.pdf" "$resources/MolvoTemplate.pdf"
cp vendor/Rune-* "$resources/Licenses/"
cp vendor/tinyasr/LICENSE "$resources/Licenses/TinyASR.txt"
cp icons/LICENSE "$resources/Licenses/Lucide.txt"
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --strict "$app"
