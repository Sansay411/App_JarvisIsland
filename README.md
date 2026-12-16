<div align="center">
  <img src="docs/media/jarvis-github.svg" width="100%" alt="Jarvis: графитовый остров с двумя янтарными индикаторами на серебристом фоне">
</div>

# Jarvis

**Голосовой помощник в компактном острове на рабочем столе.** Скажи «Джарвис, поставь таймер на 25 минут» или попроси разложить окна рядом. Чат, фокус, файлы и быстрые команды остаются под рукой.

[**↓ Скачать для Windows x64**](https://jarvis-island-next.vercel.app/download/windows) · [Релизы и macOS](https://github.com/Sansay411/jarvis-island/releases/latest) · [Интерактивное демо](https://jarvis-island-next.vercel.app/#cursor-story) · [English](docs/README-EN.md)

## Что попробовать первым

| Скажи Джарвису | Что произойдёт |
| --- | --- |
| «Поставь таймер на 25 минут» | Остров покажет отсчёт и напомнит, когда время выйдет. |
| «Поставь браузер и редактор рядом» | Джарвис разложит два открытых окна. |
| «Сделай громкость 30%» | Громкость изменится локально, без запроса к языковой модели. |

Перетащи файл на остров, чтобы открыть доступные действия. Для чата нажми `Ctrl+Alt+J`, для голосового режима на Windows — `Ctrl+Alt+K`.

## Как выглядит Jarvis Next

[<img src="docs/track1/01-island.png" width="920" alt="Сравнение двух версий острова Jarvis из документации проекта">](docs/track1/01-island.png)

**Next 0.13 — превью интерфейса и исходники в `main`, не текущий установщик.** [Демо с курсором](https://jarvis-island-next.vercel.app/#cursor-story) показывает подсказку на экране. [Короткий ролик](https://jarvis-island-next.vercel.app/#film) открывается на лендинге.

## Установка

- **Windows 10/11 x64:** [скачай `.exe`](https://jarvis-island-next.vercel.app/download/windows). Стабильная версия на момент обновления README — **0.12.0**. Хеш SHA‑256 опубликован на [странице релиза](https://github.com/Sansay411/jarvis-island/releases/tag/v0.12.0).
- **macOS и portable:** открой [Assets последнего релиза](https://github.com/Sansay411/jarvis-island/releases/latest). Для macOS выбирай DMG `aarch64` (Apple Silicon) или `x64` (Intel); для Windows без установки — `jarvis-portable.exe` с WebView2. Возможности интеграции зависят от платформы.

Текущий Windows-установщик не подписан сертификатом издателя. Скачивай его из официального релиза и сверяй хеш. Это не то же самое, что подпись пакета автообновления.

## Локально или онлайн

- **Без сети:** таймеры, громкость и другие простые команды работают без языковой модели. Для локального разговора установи Ollama, выбери офлайн-профиль и скачай голосовой пакет в настройках. Свежий веб-поиск в этом режиме недоступен.
- **Онлайн:** облачная модель и озвучка работают через выбранного провайдера. Что передаётся по сети и что остаётся на устройстве, описано в [политике конфиденциальности](PRIVACY.md).

## Для разработчиков

[Архитектура](docs/ARCHITECTURE.md) · [Дизайн](docs/DESIGN.md) · [Голосовой конвейер](docs/VOICE-PERFORMANCE.md) · [История изменений](CHANGELOG.md) · [Сообщить об ошибке](https://github.com/Sansay411/jarvis-island/issues/new)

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
* Committers and reviewers: [Sansay411](https://github.com/Sansay411)
* Approvers: [Sansay411](https://github.com/Sansay411)
* Privacy policy: [PRIVACY.md](PRIVACY.md). This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

## Лицензия

[MIT](LICENSE).
