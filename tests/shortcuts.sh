#!/bin/bash
# Локальные NSEvent передаются только функции разбора, не в очередь событий macOS.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p target
clang -Wall -Wextra -Werror -fobjc-arc -fmodules -mmacosx-version-min=14.0 \
    -framework Foundation -framework AppKit -framework AVFoundation -framework Carbon \
    -framework ServiceManagement -framework CoreGraphics -framework ApplicationServices \
    -o target/test-shortcuts tests/shortcuts.m
target/test-shortcuts
