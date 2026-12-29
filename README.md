# Jarvis

**Голосовой помощник в компактном острове на рабочем столе.** Скажи «Джарвис, поставь таймер на 25 минут» или попроси разложить окна рядом. Чат, фокус, файлы и быстрые команды остаются под рукой.

[**↓ Скачать для Windows x64**](https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.14.0/Jarvis-0.14.0-Setup.exe) · [Релизы и macOS](https://github.com/Sansay411/App_JarvisIsland/releases/latest) · [English](docs/README-EN.md)

## Что попробовать первым

| Скажи Джарвису | Что произойдёт |
| --- | --- |
| «Поставь таймер на 25 минут» | Остров покажет отсчёт и напомнит, когда время выйдет. |
| «Поставь браузер и редактор рядом» | Джарвис разложит два открытых окна. |
| «Сделай громкость 30%» | Громкость изменится локально, без запроса к языковой модели. |
| «Прокрути вниз», «новая вкладка», «напечатай привет» | Сработает сразу, в том окне, где вы были. |
| «Покажи номера», потом «нажми семь» | Кнопки в окне получат номера, и Джарвис нажмёт нужную (Windows). |

Перетащи файл на остров, чтобы открыть доступные действия. Для чата нажми `Ctrl+Alt+J`, для голосового режима на Windows — `Ctrl+Alt+K`.

## Установка

- **Windows 10/11 x64:** [скачай `.exe`](https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.14.0/Jarvis-0.14.0-Setup.exe). Стабильная версия на момент обновления README — **0.14.0**. Хеш SHA‑256 опубликован на [странице релиза](https://github.com/Sansay411/App_JarvisIsland/releases/tag/v0.14.0).
- **macOS и portable:** открой [Assets последнего релиза](https://github.com/Sansay411/App_JarvisIsland/releases/latest). Для macOS выбирай DMG `aarch64` (Apple Silicon) или `x64` (Intel); для Windows без установки — `jarvis-portable.exe` с WebView2. Возможности интеграции зависят от платформы.

Текущий Windows-установщик не подписан сертификатом издателя. Скачивай его из официального релиза, сверяй хеш или проверяй происхождение сборки командой `gh attestation verify FILE --owner Sansay411`. Это не то же самое, что подпись пакета автообновления.

## Локально или онлайн

- **Без сети:** таймеры, громкость и другие простые команды работают без языковой модели. Речь распознаётся на компьютере: TinyASR от Telegram или GigaAM v4. Для локального разговора установи Ollama, выбери офлайн-профиль и скачай голосовой пакет в настройках. Свежий веб-поиск в этом режиме недоступен.
- **Онлайн:** облачная модель и озвучка работают через выбранного провайдера. Что передаётся по сети и что остаётся на устройстве, описано в [политике конфиденциальности](PRIVACY.md).

## Для разработчиков

[Архитектура](docs/ARCHITECTURE.md) · [Дизайн](docs/DESIGN.md) · [Голосовой конвейер](docs/VOICE-PERFORMANCE.md) · [История изменений](CHANGELOG.md) · [Сообщить об ошибке](https://github.com/Sansay411/App_JarvisIsland/issues/new)

<details>
<summary><b>Сборка из исходников</b></summary>

Для Windows нужны Rust со сборкой под MSVC, Visual Studio Build Tools с C++ и Windows SDK, Node.js 22 и WebView2.

```bash
npm ci
npm run tauri dev
```

Установщик: `npm run tauri build`. Windows-сборка NSIS появится в `src-tauri/target/release/bundle/nsis`. Журнал: `%LOCALAPPDATA%\dev.jarvis.desktop\logs\jarvis.log`. Перед публикацией фрагмента журнала убери ключи, имена и личные пути.

</details>

## Code signing policy

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

* Signed are only Windows builds made by this repository's [release workflow](.github/workflows/release.yml) on GitHub-hosted runners from a version tag. Every release is approved by hand.
* Build provenance attestations (SLSA) are generated for every release asset by [release.yml](.github/workflows/release.yml). Verify any downloaded file with `gh attestation verify FILE --owner Sansay411`.
* Committers and reviewers: [Sansay411](https://github.com/Sansay411)
* Approvers: [Sansay411](https://github.com/Sansay411)
* Privacy policy: [PRIVACY.md](PRIVACY.md). This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

## Лицензия

Исходный код: [MIT](LICENSE). В готовые сборки входит распознавание речи TinyASR, поэтому они распространяются на условиях GPL-3.0-or-later. Подробнее: [THIRD_PARTY.md](THIRD_PARTY.md).
