#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH" MACOSX_DEPLOYMENT_TARGET=14.0
# Закрепляем команду, а не конкретный сертификат: при продлении меняется отпечаток.
team=88VB25X5UW
bundle_id=io.kotuke.molvi
if [[ $(/usr/bin/plutil -extract CFBundleIdentifier raw -o - Info.plist) != "$bundle_id" ]]; then
    echo "Изменён идентификатор Молво: macOS не узнает приложение." >&2
    exit 1
fi
identity=$(/usr/bin/security find-identity -v -p codesigning | /usr/bin/awk -v team="$team" '
    /"Developer ID Application: / && index($0, "(" team ")\"") {print $2}' | sort -u)
if [[ ! $identity =~ ^[0-9A-Fa-f]{40}$ ]]; then
    echo "Нужен ровно один действующий Developer ID Application команды $team с закрытым ключом в Keychain." >&2
    exit 1
fi
icon=${APP_ICON:-Echo}
menu=${MENU_ICON:-Echo}
for name in "$icon" "$menu"; do
    case "$name" in
        Ribbon|Reply|Capsule|Echo) ;;
        *) echo "Неизвестная иконка: $name" >&2; exit 1 ;;
    esac
done
# Паники зависимостей содержат пути к исходникам из домашнего каталога.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build"
cargo build --release --locked
mkdir -p dist
stage=$(mktemp -d "$PWD/dist/.bundle.XXXXXX")
app="$stage/Molvo.app"
cleanup() {
    if [[ -d "$stage/previous.app" && ! -e dist/Molvo.app ]]; then
        mv "$stage/previous.app" dist/Molvo.app || return 1
    fi
    rm -rf "$stage"
}
trap cleanup EXIT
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
cp LICENSE "$resources/Licenses/Molvo.txt"
cp vendor/Rune-* "$resources/Licenses/"
cp vendor/tinyasr/LICENSE "$resources/Licenses/TinyASR.txt"
cp icons/LICENSE "$resources/Licenses/Lucide.txt"
python3 tools/notices.py > "$resources/Licenses/Dependencies.txt"
plutil -lint "$app/Contents/Info.plist"
# Системное правило идентификации Developer ID сохраняется между сборками.
/usr/bin/codesign --force --sign "$identity" --timestamp --options runtime \
    --entitlements Molvo.entitlements "$app"
requirement="identifier \"$bundle_id\" and anchor apple generic and certificate leaf[subject.OU] = \"$team\" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"
/usr/bin/codesign --verify --strict -R="$requirement" "$app"

# Публикуем результат только после успешной подписи и проверки.
if [[ -e dist/Molvo.app ]]; then
    mv dist/Molvo.app "$stage/previous.app"
fi
mv "$app" dist/Molvo.app
