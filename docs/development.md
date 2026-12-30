# Разработка Молво

[На главную](../README.md)

## Сборка и тесты

Нужны Xcode с поддержкой Icon Composer (`xcrun actool`), актуальный stable Rust, Cargo и Python 3 для подготовки списка лицензий. Приложению Python не нужен. Из корня:

```sh
cargo fmt --check
cargo clippy --locked --all-targets --no-deps -- -D warnings
cargo test --locked
./tests/shortcuts.sh
./tests/insertion.sh
./bundle.sh
```

`./bundle.sh` создаёт `dist/Molvo.app` с подписью Developer ID Application и меткой времени Apple, без нотариального заверения. В Keychain нужен один действующий сертификат Developer ID Application команды `88VB25X5UW` с закрытым ключом. В комплект входят [лицензия Молво](../LICENSE) и уведомления о сторонних компонентах в `Contents/Resources/Licenses/`. Для метки времени нужен доступ к серверу Apple. Если подпись или её проверка не удались, скрипт не заменяет предыдущую сборку и не переходит на ad hoc. Для `cargo test` сертификат не нужен.

Чтобы macOS узнавала обновление, сохраняйте `io.kotuke.molvi`, команду разработчика и стандартное правило идентификации Developer ID (`codesign -d -r- dist/Molvo.app`). Перед заменой сохраните незавершённую диктовку и закройте приложение через настройки. Перенесите новую сборку в `/Applications`, запускайте только оттуда.

## Публикация

Для публикации запускайте `./release.sh` вместо `./bundle.sh`. Скрипт собирает приложение с Hardened Runtime, разрешением аудиовхода и текстами лицензий, отправляет архив в Apple через `notarytool`, прикрепляет билет и проверяет подпись и Gatekeeper после распаковки. Профиль в Keychain по умолчанию — `kotuke-notary`, другой задаётся через `NOTARY_PROFILE`. После успешного завершения загрузите `dist/Molvo.zip` в GitHub Release для проверенного коммита `main` с тегом `v<версия>`. Прямая ссылка на скачивание зависит от имени `Molvo.zip`. В архив не включаются модели и настройки пользователя.

## Проверка без микрофона

Для синтетической записи: `/Applications/Molvo.app/Contents/MacOS/molvo --pcm ru sample.pcm` (сырой mono f32le, 16 кГц, код или `auto`). Для тестовых сцен Rune: `cargo run -- --scene live --frames 8 --size 548x116 --tree /tmp/molvo-tree.json` и `cargo run -- --scene settings --theme light --size 432x522 --snap /tmp/molvo-settings.png`.

Параметры `--theme light` и `--theme dark` имитируют оформление macOS. Чтобы сравнить обе палитры, выберите «Системная» в настройках Молво: сцены читают сохранённый выбор. Проверка `tests/insertion.sh` использует изолированный NSTextView с подменой внешнего AX и доставки событий; тест не выдаёт доступ, не меняет буфер и не вводит текст в другие программы. Сцена `no-field` проверяет пояснение о ручном копировании и расшифровку вместе: `548x142` и компактный вариант `548x116`. Настройки: `settings` 432×522, `denied` и `denied-ru` 432×584, `choices` 432×712 с тремя языками, `keys` и `plain` 432×660; каталог `first`, `languages`, `download` 432×580. В сценах `short`, `live`, `long`, `result`, `keys`, `plain`, `custom`, `download`, `microphones` используются демонстрационные данные. Для снимков `live`, `long` и `result` задайте размер `548x168`, `548x350` и `548x142` соответственно: размер PNG фиксируется до перерасчёта высоты окна.

## Иконки

В `brand/` находятся исходники Icon Composer со слоями SVG и монохромные векторные шаблоны PDF 18 × 18 пт для строки меню. Варианты: `Ribbon` (Лента), `Reply` (Реплика), `Capsule` (Капсула), `Echo` (Эхо). Обзор: `brand/Molvo.png`. Для редактирования откройте соответствующий `.icon` в Icon Composer. У каждого варианта есть обычное и тёмное оформление, прозрачные и тонированные варианты рассчитывает система. Оформление иконки не зависит от выбранной в Молво темы окон.

По умолчанию для обоих значков выбрано «Эхо». `bundle.sh` компилирует выбранный `.icon` в `Assets.car` и `Molvo.icns` и включает в приложение `MolvoTemplate.pdf`. Во время диктовки отображается системная кнопка остановки. Пример сборки с другой парой: `APP_ICON=Reply MENU_ICON=Ribbon ./bundle.sh`.

## Иллюстрации README

[tools/readme-images.py](../tools/readme-images.py) использует снимки Rune с демонстрационными данными. Положите в `shots/` файлы [example.webp](https://kotuke.ru/molvo/example.webp), [keys.webp](https://kotuke.ru/molvo/keys.webp) и [languages.webp](https://kotuke.ru/molvo/languages.webp). Из корня проекта запустите `python3 tools/readme-images.py ./shots /Applications/Molvo.app` с установленным Pillow. Микрофон не нужен. Для основных снимков используйте светлую тему Молво. В README от темы GitHub зависит только фон, сами окна остаются светлыми.

Картинка для ссылок на репозиторий — [social.png](images/social.png) (1280 × 640). Её загружают отдельно в GitHub → Settings → General → Social preview.

## Источники

- Rune: https://github.com/anomalyco/rune/tree/c9a780a851217699f86df478caa093a58716017d, MIT. Уведомления в `vendor/Rune-*`.
- TinyASR: https://github.com/dkaraush/tinyasr/tree/c2e03f26442ab2e4b9e14c3919a85eede2f86d84, Apache-2.0. В `vendor/tinyasr` скопированы без изменений `src`, `Cargo.toml`, `LICENSE` и `README.md`. Это не одноимённый пакет crates.io.
- Модели: https://huggingface.co/TelegramMessenger/TinyASR/tree/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models. Фиксированный каталог `src/catalog.json` с размерами и SHA-256. Для пересборки: `python3 update_catalog.py`. Проверьте названия, коды и совместимость перед сменой ревизии. Размер и SHA-256 проверяются до установки.
- Пиктограммы: lucide-static 0.468.0, лицензия в `icons/LICENSE`.
