"""Тексты лицензий зависимостей из локального кэша Cargo для сборки на Mac."""
import json
from pathlib import Path
import subprocess


def cargo(command, *args):
    return subprocess.check_output(['cargo', command, '--locked', '--offline', *args], text=True)


# metadata включает и неиспользуемые на Mac пакеты. Выбираем только обычные
# зависимости текущей сборки, без отдельных инструментов сборки и тестирования.
host = next(line.split()[1] for line in subprocess.check_output(
    ['rustc', '-vV'], text=True).splitlines() if line.startswith('host:'))
packages = json.loads(cargo('metadata', '--format-version', '1', '--filter-platform', host))['packages']
active = {tuple(line.split()[:2]) for line in cargo('tree', '--prefix', 'none', '--edges', 'normal').splitlines()}
for package in sorted(packages, key=lambda item: (item['name'], item['version'])):
    name, version = package['name'], package['version']
    if (name, 'v' + version) not in active or not package['source']:
        continue
    root = Path(package['manifest_path']).parent
    if package['source'].startswith('git+https://github.com/anomalyco/rune?'):
        # Общие LICENSE и NOTICES уже в комплекте; у шрифтов свои условия.
        if name != 'rune':
            continue
        files = [root / 'assets' / f'{font}-LICENSE.txt' for font in ('Inter', 'IBMPlexMono')]
    elif name == 'dasp_sample' and package['license'] == 'MIT OR Apache-2.0':
        # В архиве crate нет файла лицензии. Берём полный текст Apache 2.0.
        files = [Path('vendor/tinyasr/LICENSE')]
    else:
        files = sorted(f for f in root.iterdir() if f.is_file() and
                       f.name.upper().startswith(('LICENSE', 'COPYING', 'NOTICE', 'UNLICENSE', 'COPYRIGHT')))
    if not files:
        raise SystemExit(f'Нет текста лицензии для {name} {version}')
    print(f'=== {name} {version} ({package["license"]}) ===\n')
    for file in files:
        print(file.read_text(encoding='utf-8').strip(), '\n')
