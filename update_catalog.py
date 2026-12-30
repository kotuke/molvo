#!/usr/bin/env python3
"""Обновить src/catalog.json: python3 update_catalog.py. После смены REV проверьте diff."""

import json
import re
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

REV = '0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239'
REPO = 'TelegramMessenger/TinyASR'
COMMON = ('silero_vad.onnx.gz', 'tinylid.bin.gz')
# Несколько моделей умеют распознавать эти языки. В списке нужен один выбор.
PREFERRED = {'en': 'en-ru-uk', 'fa': 'fa', 'bn': 'bn'}
NAMES = {
    'af': 'Африкаанс', 'am': 'Амхарский', 'ar': 'Арабский',
    'ar-DZ': 'Арабский (Алжир)', 'ar-EG': 'Арабский (Египет)',
    'ar-Gulf': 'Арабский (Персидский залив)', 'ar-IQ': 'Арабский (Ирак)',
    'ar-Levantine': 'Арабский (Левант)', 'ar-LY': 'Арабский (Ливия)',
    'ar-MA': 'Арабский (Марокко)', 'ar-MR': 'Арабский (Мавритания)',
    'ar-SD': 'Арабский (Судан)', 'ar-TN': 'Арабский (Тунис)', 'ar-YE': 'Арабский (Йемен)',
    'as': 'Ассамский', 'az': 'Азербайджанский', 'ba': 'Башкирский',
    'be': 'Белорусский', 'bg': 'Болгарский', 'bn': 'Бенгальский', 'bs': 'Боснийский',
    'cs': 'Чешский', 'da': 'Датский', 'de': 'Немецкий', 'el': 'Греческий',
    'en': 'Английский', 'es': 'Испанский', 'et': 'Эстонский', 'fa': 'Персидский',
    'fi': 'Финский', 'fr': 'Французский', 'gu': 'Гуджарати', 'he': 'Иврит',
    'hi': 'Хинди', 'hi-Deva': 'Хинди (деванагари)', 'hr': 'Хорватский',
    'hu': 'Венгерский', 'hy': 'Армянский', 'id': 'Индонезийский', 'is': 'Исландский',
    'it': 'Итальянский', 'ja': 'Японский', 'ja-Hira': 'Японский (хирагана)',
    'ja-Kana': 'Японский (катакана)', 'ka': 'Грузинский', 'kk': 'Казахский',
    'km': 'Кхмерский', 'kn': 'Каннада', 'ko': 'Корейский', 'ku-Kurmanji': 'Курдский (курманджи)',
    'ku-Sorani': 'Курдский (сорани)', 'ky': 'Киргизский', 'lo': 'Лаосский',
    'lt': 'Литовский', 'lv': 'Латышский', 'mk': 'Македонский', 'ml': 'Малаялам',
    'mn': 'Монгольский', 'mr': 'Маратхи', 'mr-Deva': 'Маратхи (деванагари)',
    'ms': 'Малайский', 'my': 'Бирманский', 'nl': 'Нидерландский',
    'no-Bokmål': 'Норвежский (букмол)', 'no-Nynorsk': 'Норвежский (нюнорск)',
    'or': 'Одия', 'pa': 'Панджаби', 'pl': 'Польский', 'pt': 'Португальский',
    'ro': 'Румынский', 'ru': 'Русский', 'si': 'Сингальский', 'sk': 'Словацкий',
    'sl': 'Словенский', 'sq': 'Албанский', 'sr': 'Сербский (кириллица)',
    'sr_latn': 'Сербский (латиница)', 'sv': 'Шведский', 'ta': 'Тамильский',
    'te': 'Телугу', 'tg': 'Таджикский', 'th': 'Тайский', 'tk': 'Туркменский',
    'tr': 'Турецкий', 'tt': 'Татарский', 'uk': 'Украинский', 'ur': 'Урду',
    'uz-Cyrl': 'Узбекский (кириллица)', 'uz-Latn': 'Узбекский (латиница)',
    'uz-Latin-Russian': 'Узбекский (смешанное письмо)', 'vi': 'Вьетнамский',
    'yue': 'Кантонский', 'zh-Hans': 'Китайский (упрощённый)', 'zh-Hant': 'Китайский (традиционный)',
}


def fetch(path):
    return json.loads(subprocess.check_output([
        '/usr/bin/curl', '-qfsSL', '--proto', '=https', '--max-time', '45', '--retry', '2',
        'https://huggingface.co/' + path,
    ]))


def main():
    metadata = fetch(f'api/models/{REPO}/revision/{REV}?blobs=true')
    if metadata['sha'] != REV:
        raise ValueError('Ревизия не совпадает')
    files = {s['rfilename']: s for s in metadata['siblings']}
    raw = f'{REPO}/raw/{REV}/'
    hashes = {m['model']: m['runtime_sha256'] for m in fetch(raw + 'checkpoints/manifest.json')}
    models = sorted(p[7:-7] for p in files if p.startswith('models/') and p.endswith('.tzf.gz'))
    packs = {}
    for name in [m + '.tzf.gz' for m in models] + list(COMMON):
        if not re.fullmatch(r'[a-z0-9-]+\.tzf\.gz', name) and name not in COMMON:
            raise ValueError(name)
        entry = files['models/' + name]
        lfs = entry['lfs']
        if not re.fullmatch('[a-f0-9]{64}', lfs['sha256']) or lfs['size'] != entry['size']:
            raise ValueError(name)
        if name != 'silero_vad.onnx.gz' and hashes[name] != lfs['sha256']:
            raise ValueError(name)
        packs[name] = {'size': entry['size'], 'sha256': lfs['sha256']}

    def codes(model):
        # В названиях файлов не перечислены варианты письменности и диалекты.
        base = f'checkpoints/float32/{model}/'
        config = 'runtime_config.json' if base + 'runtime_config.json' in files else 'config.json'
        data = fetch(raw + base + config)
        return [data['text_config'][f'lang.{n}'] for n in range(data['runtime_config']['n_langs'])]

    choices = {}
    with ThreadPoolExecutor(5) as pool:
        for model, languages in zip(models, pool.map(codes, models)):
            for code in languages:
                choices.setdefault(code, []).append(model)
    languages = []
    for code in sorted(choices, key=NAMES.__getitem__):
        options = choices[code]
        model = options[0] if len(options) == 1 else PREFERRED[code]
        if model not in options:
            raise ValueError(code)
        languages.append({'code': code, 'name': NAMES[code], 'pack': model + '.tzf.gz'})
    result = {'revision': REV, 'packs': packs, 'languages': languages}
    path = Path(__file__).resolve().parent / 'src/catalog.json'
    path.write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(f'{len(models)} моделей, {len(languages)} языковых вариантов')


if __name__ == '__main__':
    main()
