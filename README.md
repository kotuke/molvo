<div align="center">

<img src="docs/images/icon.png" width="160" height="160" alt="Иконка Молво">

# Молво

**Голосовой ввод на Mac без интернета.**<br>
Распознаёт речь на 94 языках и вставляет текст в исходное поле.

[![Выпуск](https://img.shields.io/github/v/release/kotuke/molvo?label=%D0%B2%D1%8B%D0%BF%D1%83%D1%81%D0%BA&color=bd4028)](https://github.com/kotuke/molvo/releases/latest)
![macOS 14 и новее, Apple Silicon](https://img.shields.io/badge/macOS_14%2B-Apple_Silicon-black?logo=apple)
![TinyASR, 94 языка](https://img.shields.io/badge/TinyASR-94_%D1%8F%D0%B7%D1%8B%D0%BA%D0%B0-c35228)
![Подписано Developer ID и заверено Apple](https://img.shields.io/badge/Developer_ID-%D0%B7%D0%B0%D0%B2%D0%B5%D1%80%D0%B5%D0%BD%D0%BE_Apple-555?logo=apple)
[![Лицензия MIT](https://img.shields.io/badge/%D0%BB%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F-MIT-green)](LICENSE)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.webp">
  <img src="docs/images/hero-light.webp" alt="Молво распознаёт сообщение о встрече в парке. Серым показаны слова, которые модель ещё уточняет.">
</picture>

[Скачать для Mac](https://github.com/kotuke/molvo/releases/latest) · [Сайт](https://kotuke.ru/molvo/) · [Вопросы и ошибки](https://github.com/kotuke/molvo/issues)

</div>

## Установка

Нужен Mac с Apple Silicon и macOS 14 или новее. Интерфейс на русском.
Выпуски для скачивания подписаны Developer ID и проходят нотариальную проверку Apple.

1. [Скачайте Molvo.zip](https://github.com/kotuke/molvo/releases/latest/download/Molvo.zip), распакуйте архив и перенесите `Molvo.app` в `Applications`. Если обновляете приложение, сначала сохраните нужный текст и завершите предыдущую версию.
2. Откройте Молво из `Applications`. Значок появится в строке меню, а не в Dock. Скачайте пакет для нужного языка. Русский, английский и украинский входят в один пакет.
3. Для автоматической вставки и одиночной Fn включите Молво в **System Settings → Privacy & Security → Accessibility**. При первой диктовке разрешите доступ к микрофону.
4. Поставьте курсор в поле ввода и нажмите **⌥ Space** или назначенную клавишу. Нажмите ещё раз, чтобы вставить текст, или **Escape**, чтобы отменить диктовку.

## Возможности

- **Распознавание на Mac.** После загрузки языков [TinyASR](https://huggingface.co/TelegramMessenger/TinyASR) работает без сети. Молво не отправляет звук и текст на сервер и не ведёт историю диктовок.
- **Текст по мере речи.** Видно, что уже распознано и какие слова ещё могут измениться. Даже долгая пауза не завершает запись.
- **Одна клавиша.** Назначьте Fn или удобное сочетание. Удерживать клавиши во время диктовки не нужно.
- **94 языка.** Выберите язык вручную или включите автоопределение среди установленных языков. Молво выбирает один язык на всю диктовку.
- **Контроль вставки.** Если фокус изменился или поле недоступно, текст останется в окне. Буфер обмена меняется только по кнопке «Скопировать».

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/settings-dark.webp">
  <img src="docs/images/settings-light.webp" alt="Настройки в светлой теме: назначение клавиши диктовки, выбор темы и каталог языковых пакетов с размерами загрузок">
</picture>

[Как пользоваться Молво](docs/usage.md) · [Что нового](CHANGELOG.md) · [Вопросы и ошибки](https://github.com/kotuke/molvo/issues)

## Разработка

Молво написано на Rust. Интерфейс построен на [Rune](https://github.com/anomalyco/rune) и `rune-kit`. За строку меню, глобальные клавиши и вставку отвечает нативный код macOS.

Для проверки из исходников нужны Xcode и актуальный стабильный Rust. Команда `cargo test --locked` не требует сертификата разработчика. Сборка `.app` и подготовка заверенного ZIP описаны в [руководстве разработчика](docs/development.md).

## Лицензии

Собственный код Молво распространяется под [лицензией MIT](LICENSE).
У [Rune](vendor/Rune-LICENSE) и [его компонентов](vendor/Rune-NOTICES.md), [TinyASR](vendor/tinyasr/LICENSE), [Lucide](icons/LICENSE) и других зависимостей остаются свои лицензии.
[Языковые модели](https://huggingface.co/TelegramMessenger/TinyASR) загружаются отдельно и не входят в архив приложения.
