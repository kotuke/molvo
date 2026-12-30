#!/bin/bash
# Готовит архив для GitHub Releases. Публикация — отдельный шаг после слияния PR.
set -euo pipefail
cd "$(dirname "$0")"
profile=${NOTARY_PROFILE:-kotuke-notary}
app=dist/Molvo.app
./bundle.sh
binary="$app/Contents/MacOS/molvo"
[[ $(lipo -archs "$binary") == arm64 ]]
python3 - "$binary" <<'PYTHON'
from pathlib import Path
import sys

if b'/Users/' in Path(sys.argv[1]).read_bytes():
    raise SystemExit('В исполняемом файле остались пути к домашнему каталогу')
PYTHON
stage=$(mktemp -d "$PWD/dist/.release.XXXXXX")
trap 'rm -rf "$stage"' EXIT

# Приложение для Apple и готовый ZIP различаются: в последний входит билет.
ditto -c -k --keepParent "$app" "$stage/submit.zip"
xcrun notarytool submit "$stage/submit.zip" --keychain-profile "$profile" \
    --wait --output-format json >"$stage/submission.json"
/usr/bin/plutil -p "$stage/submission.json"
[[ $(/usr/bin/plutil -extract status raw -o - "$stage/submission.json") == Accepted ]]
xcrun stapler staple "$app"
ditto -c -k --keepParent "$app" "$stage/Molvo.zip"

# Проверяем именно то, что получит пользователь после распаковки.
ditto -x -k "$stage/Molvo.zip" "$stage/verify"
copy="$stage/verify/Molvo.app"
xcrun stapler validate "$copy"
/usr/bin/codesign --verify --strict "$copy"
/usr/sbin/spctl --assess --type execute --verbose=2 "$copy"
syspolicy_check distribution "$copy"
mv "$stage/Molvo.zip" dist/Molvo.zip
(cd dist && shasum -a 256 Molvo.zip)
