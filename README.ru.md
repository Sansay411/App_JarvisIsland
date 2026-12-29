<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand-light.svg">
  <img src="assets/brand.svg" width="340" alt="Jarvis">
</picture>

**Голосовой агент в маленьком острове на рабочем столе: делает дело на вашем компьютере и проверяет, что получилось.**

ИИ-агент для компьютера · Windows и macOS · v0.14.0

<p>
  <img src="https://img.shields.io/badge/release-v0.14.0-FFB23F?style=flat-square&logo=github&logoColor=FFB23F&labelColor=181411" alt="Release v0.14.0">
  <img src="https://img.shields.io/badge/Windows-10_%7C_11_x64-FFB23F?style=flat-square&labelColor=181411" alt="Windows 10 and 11 x64">
  <img src="https://img.shields.io/badge/Tauri-2.12-3C372C?style=flat-square&logo=tauri&logoColor=FFB23F&labelColor=181411" alt="Tauri 2.12">
  <img src="https://img.shields.io/badge/Rust-native_core-3C372C?style=flat-square&logo=rust&logoColor=FFB23F&labelColor=181411" alt="Rust native core">
  <img src="https://img.shields.io/badge/React-19_%2B_TypeScript-3C372C?style=flat-square&logo=react&logoColor=FFB23F&labelColor=181411" alt="React 19 and TypeScript">
  <img src="https://img.shields.io/badge/tests-972_passed-FFB23F?style=flat-square&labelColor=181411" alt="972 tests passed">
  <img src="https://img.shields.io/badge/telemetry-0-FFB23F?style=flat-square&labelColor=181411" alt="0 telemetry">
  <img src="https://img.shields.io/badge/license-MIT-3C372C?style=flat-square&labelColor=181411" alt="MIT license">
</p>

`Tauri v2` · `UI Automation` · `TinyASR / GigaAM v4` · `Silero VAD` · `MCP` · `Ollama`

<br>

<a href="https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.14.0/Jarvis-0.14.0-Setup.exe"><img src="https://img.shields.io/badge/СКАЧАТЬ_ДЛЯ_WINDOWS-v0.14.0-FFB23F?style=for-the-badge&logo=github&logoColor=FFB23F&labelColor=181411" alt="Скачать для Windows"></a>&nbsp;&nbsp;
<a href="https://jarvis-island-next.vercel.app"><img src="https://img.shields.io/badge/ЛЕНДИНГ-jarvis--island--next-FFB23F?style=for-the-badge&logo=vercel&logoColor=FFB23F&labelColor=181411" alt="Лендинг"></a>&nbsp;&nbsp;
<a href="README.md"><img src="https://img.shields.io/badge/DOCUMENTATION-IN_ENGLISH-3C372C?style=for-the-badge&labelColor=181411" alt="In English"></a>

<br><br>

<img src="docs/readme-hero.webp" width="860" alt="Джарвис — остров с янтарными глазами у верхнего края экрана ноутбука">

</div>

<p align="center">
  <a href="#описание"><img src="https://img.shields.io/badge/Описание-26231C?style=flat-square" alt="Описание"></a>&nbsp;
  <a href="#ядро-джарвиса"><img src="https://img.shields.io/badge/Ядро-FFB23F?style=flat-square&logo=windowsterminal&logoColor=0B0A08" alt="Ядро"></a>&nbsp;
  <a href="#демо"><img src="https://img.shields.io/badge/Демо_и_загрузки-26231C?style=flat-square" alt="Демо и загрузки"></a>&nbsp;
  <a href="#запуск"><img src="https://img.shields.io/badge/Запуск-26231C?style=flat-square" alt="Запуск"></a>&nbsp;
  <a href="#режимы-и-расширения"><img src="https://img.shields.io/badge/Режимы-26231C?style=flat-square" alt="Режимы"></a>&nbsp;
  <a href="#тестирование"><img src="https://img.shields.io/badge/Тестирование-26231C?style=flat-square" alt="Тестирование"></a>&nbsp;
  <a href="#ограничения"><img src="https://img.shields.io/badge/Ограничения-26231C?style=flat-square" alt="Ограничения"></a>&nbsp;
  <a href="#команда"><img src="https://img.shields.io/badge/Команда_и_ИИ-26231C?style=flat-square" alt="Команда и ИИ"></a>
</p>

---

## Описание

Вы пишете в одном окне, музыка играет слишком громко, и пригодился бы таймер. Скажите «Джарвис, сделай громкость 30% и поставь таймер на 25 минут», не отрывая рук от работы. Джарвис живёт в маленьком острове у верхнего края экрана: откликается на имя, управляет компьютером и проверяет результат.

Джарвис **не** объявляет об успехе на слово. Громкость после изменения читается обратно, запуск программы ждёт её окно, после закрытия проверяется, что окно действительно исчезло. После каждого клика и ввода он ждёт, пока экран успокоится, смотрит, изменилось ли что-нибудь, и только потом делает следующий шаг. Опасные действия всегда требуют подтверждения, даже на автопилоте.

| | |
|---|---|
| **Зовите по имени** | Имя «Джарвис», распознавание на компьютере (TinyASR или GigaAM v4); звук с микрофона не уходит в сеть |
| **Мгновенные команды** | Прокрутка, вкладки, масштаб, окна, диктовка, скриншот и громкость без языковой модели |
| **Номера на кнопках** | «Покажи номера», затем «нажми семь» — клик по кнопке (Windows) |
| **Делает и проверяет** | UI Automation, чтение экрана, мышь и клавиатура с проверкой после каждого шага |
| **Осторожность** | Подтверждение опасных действий, локальный журнал, **Esc** останавливает |
| **Любая модель** | Бесплатно через Jarvis Cloud, свой API-ключ или полностью локально с Ollama / LM Studio |

| Точка входа | Что это |
|---|---|
| Остров | Верхний край экрана: обзор, полка, командная строка, голос, напоминания |
| `Ctrl+Alt+J` | Чат с историей, поиском и планом задачи |
| `Ctrl+Alt+K` | Голосовой режим (Windows) |
| Планировщик | Календарь: день, 4 дня, неделя, месяц |
| Telegram | Ваш бот: план дня, напоминания и просьбы |

В острове две вкладки, **Обзор** и **Полка**; настройки звука открываются по значку наушников. Перетащите файл на остров, чтобы увидеть, что с ним можно сделать.

## Ядро Джарвиса

```mermaid
flowchart LR
  User["Вы (голос или текст)"]
  Mic["Речь на компьютере<br/>Silero VAD + TinyASR / GigaAM v4"]
  Fast["Мгновенные команды<br/>без языковой модели"]
  Agent["Цикл агента на Rust<br/>инструменты + оценка риска"]
  LLM["Модель: Jarvis Cloud, ваш ключ<br/>или локальные Ollama / LM Studio"]
  OS["Windows / macOS<br/>UI Automation, звук, окна, ввод"]
  MCP["MCP-серверы"]

  User --> Mic --> Fast
  Fast -->|"точная фраза"| OS
  Fast -->|"всё, что длиннее"| Agent
  Agent <-->|"запрос / вызовы инструментов"| LLM
  Agent -->|"подтверждённые действия"| OS
  Agent --> MCP
  OS -->|"проверка, снимок экрана"| Agent
```

1. **Слушает.** Звук микрофона проходит фильтр, автоусиление и RNNoise, затем [Silero VAD](src-tauri/src/voice/vad.rs) и распознавание на вашем компьютере: [TinyASR или GigaAM v4](src-tauri/src/voice/stt.rs). Джарвис отзывается на имя; [правила обращения](src-tauri/src/voice/intent.rs) отсеивают песню, игру и разговоры дома.
2. **Отвечает мгновенно.** Точные фразы «прокрути вниз», «новая вкладка», «пауза», «покажи номера» [сразу превращаются в действия](src-tauri/src/agent/desktop.rs) без модели. Номера, мышь и клавиатура работают на Windows.
3. **Думает.** Всё, что длиннее, идёт в [цикл агента](src-tauri/src/agent/mod.rs): контекст (время, активное окно, память), модель с инструментами, оценка риска по аргументам, подтверждение, выполнение с таймаутом и отменой.
4. **Действует и проверяет.** Пока Джарвис двигает мышью или печатает, край экрана светится, а **Esc** останавливает его. Он читает текст на экране с координатами для клика, ждёт, пока экран успокоится, и смотрит снова.
5. **Говорит.** Ответ озвучивается по мере генерации: онлайн-голоса Дмитрий и Светлана или Supertonic 3 на компьютере. Начните говорить, и он замолчит.

| Риск | Что происходит |
|---|---|
| Низкий | Выполняется сразу |
| Средний | Спрашивает один раз на инструмент в разговоре; автопилот (по умолчанию выключен) не спрашивает |
| Высокий | Спрашивает всегда, даже на автопилоте |

Действия среднего и высокого риска записываются в локальный журнал.

> **Граница приватности.** У проекта нет аккаунтов, телеметрии и аналитики. Речь распознаётся на компьютере, звук с микрофона никуда не уходит, кроме выбранного вами режима Gemini Live. Без своего ключа запросы идут через Jarvis Cloud (Cloudflare Worker в [`cloud/`](cloud/)) в DeepSeek; он хранит только дневные счётчики. Провайдер модели получает текст просьбы, заголовки окон и, когда это нужно для задачи, снимок экрана. Онлайн-голоса отправляют текст ответа в Microsoft. Ключи API лежат в диспетчере учётных данных Windows или в связке ключей macOS. Полная таблица в [PRIVACY.md](PRIVACY.md).

## Демо

- **Лендинг:** <https://jarvis-island-next.vercel.app>, там можно попробовать три команды прямо в браузере. Это превью, и он пока рассказывает про версию 0.12.0.
- **Приложение:** скачайте ниже или соберите по разделу [Запуск](#запуск).
- **Запись:** более ранний интерфейс; сейчас в острове две вкладки.

<div align="center">
  <img src="docs/media/demo.webp" width="860" alt="Джарвис: остров, чат, действия с файлами">
</div>

**Релиз v0.14.0** (SHA-256, опубликованные GitHub для каждого файла):

| # | Сборка | Платформа | Размер | Файл |
|---:|---|---|---:|---|
| 1 | Windows installer | Windows 10/11 x64 | 17.5 MB | <a href="https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.14.0/Jarvis-0.14.0-Setup.exe"><img src="https://img.shields.io/badge/download-Jarvis--0.14.0--Setup.exe-FFB23F?style=flat-square&logo=github&logoColor=FFB23F&labelColor=181411" alt="Jarvis-0.14.0-Setup.exe"></a> |
| 2 | Windows portable | Windows x64 + WebView2 | 49.8 MB | <a href="https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.14.0/jarvis-portable.exe"><img src="https://img.shields.io/badge/download-jarvis--portable.exe-FFB23F?style=flat-square&logo=github&logoColor=FFB23F&labelColor=181411" alt="jarvis-portable.exe"></a> |
| 3 | macOS DMG | Apple Silicon | 22.7 MB | <a href="https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.14.0/Jarvis_0.14.0_aarch64.dmg"><img src="https://img.shields.io/badge/download-Jarvis__0.14.0__aarch64.dmg-FFB23F?style=flat-square&logo=github&logoColor=FFB23F&labelColor=181411" alt="Jarvis_0.14.0_aarch64.dmg"></a> |
| 4 | macOS DMG | Intel | 24.1 MB | <a href="https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.14.0/Jarvis_0.14.0_x64.dmg"><img src="https://img.shields.io/badge/download-Jarvis__0.14.0__x64.dmg-FFB23F?style=flat-square&logo=github&logoColor=FFB23F&labelColor=181411" alt="Jarvis_0.14.0_x64.dmg"></a> |

Полные SHA-256:
- `adeaacf6f5076d879f0d8c488814cbd776e4001ac47ac2153e0ad6cfcedfd98e` — `Jarvis-0.14.0-Setup.exe`
- `72bd59bdb3c1703e368f7992f4173dd7419312246ff0e53129072e85c7118759` — `jarvis-portable.exe`
- `e5a589d7ab340b9a1ce045c5111d5d17433f977113c51c323f1f93c2bfb81ea1` — `Jarvis_0.14.0_aarch64.dmg`
- `40b6258073a84cf6507d1d71bdcb1bd1035c7894d2b7f186845175f65b2bde8f` — `Jarvis_0.14.0_x64.dmg`

<sub>Происхождение любого скачанного файла проверяется командой <code>gh attestation verify FILE --owner Sansay411</code>.</sub>

## Установка

Скачайте установщик и запустите. Он **пока не подписан** сертификатом издателя, поэтому SmartScreen может предупредить: берите файл только из официального релиза и сверяйте хеш. Аттестация не заменяет подпись издателя.

Для сборки из исходников на Windows нужны Rust (MSVC), Visual Studio Build Tools с C++ и Windows SDK, Node.js 22 и WebView2.

```sh
npm ci
```

Голосовые модели не входят в установщик: **Настройки → Голос** скачивает их из релизов GitHub с проверкой размера и SHA-256.

## Запуск

```sh
npm run tauri dev
```

1. Скажите **«Джарвис»** и просьбу или нажмите `Ctrl+Alt+K` для голосового режима (Windows).
2. `Ctrl+Alt+J` открывает чат, `Ctrl+Alt+A` задаёт вопрос об области экрана, `Ctrl+Alt+V` показывает историю буфера.
3. Без ключа Джарвис работает через **Jarvis Cloud** с дневными лимитами. В **Настройках** можно добавить свой ключ (DeepSeek, Google Gemini, Qwen, OpenAI, OpenRouter или любой OpenAI-совместимый адрес).

**Полностью локально.** Установите Ollama, выберите офлайн-профиль и скачайте голосовой пакет в настройках. После однократной загрузки запросы не покидают компьютер. Свежий веб-поиск в этом режиме недоступен.

**Сборка установщика.** `npm run tauri build` кладёт NSIS-пакет в `src-tauri/target/release/bundle/nsis`; пакетам обновления нужен ключ подписи, описанный в [AGENTS.md](AGENTS.md#release). Журнал: `%LOCALAPPDATA%\dev.jarvis.desktop\logs\jarvis.log`. Перед публикацией фрагмента уберите ключи, имена и личные пути.

### Режимы и расширения

**Планировщик.** День, четыре дня, неделя и месяц, напоминания на острове, по желанию двусторонняя синхронизация с Google Календарём через ваш OAuth-ключ и «спланируй день» по вашим пожеланиям.

**Telegram.** Подключите своего бота: один привязанный чат получает план дня, напоминания и ответы и может присылать просьбы.

**Подключения и навыки.** [Каталог MCP](src/settings/mcpCatalog.json) в один клик с закреплёнными версиями, Home Assistant и навыки в файлах `SKILL.md`.

**Память и характер.** Джарвис помнит то, что вы ему рассказали, учится на удачных повторных попытках (можно выключить), а манера и юмор настраиваются в настройках или голосом.

## Тестирование

```sh
cd src-tauri && cargo test --lib   # 582 passed, 22 ignored (живые проверки)
npx vitest run                     # 390 passed
npx tsc --noEmit
```

Обычные наборы работают на фикстурах и записанных фразах: обращение по имени, мгновенные команды, правила риска, планировщик, синхронизация и логика интерфейса. Пропущенным тестам нужны настоящие модели, микрофон, ключ или свободная мышь.

**Визуальная проверка без нативного приложения:** `npx vite --port 1420`, затем `/qa/notch-showcase.html` (все состояния острова), `/qa/workspace-showcase.html` или `/qa/planner.html`. Пройденный тест на фикстурах не заменяет проверку на настоящем компьютере.

## Ограничения

- Интерфейс и примеры на русском. TinyASR понимает русский, английский и украинский; языки чата зависят от модели.
- Основная платформа — Windows. На macOS работают остров и экранные инструменты, а мгновенные команды мыши и клавиатуры и номера на кнопках есть только на Windows.
- Установщик Windows пока не подписан издателем.
- Без сети работают простые команды, таймеры и распознавание; для разговора нужна локальная модель, для веб-поиска — интернет.
- У Jarvis Cloud есть дневные лимиты на устройство и общий дневной бюджет; когда он исчерпан, подождите или добавьте свой ключ.
- Распознавание может ослышаться, а модель выбрать не тот шаг. Читайте подтверждение перед согласием.
- Лендинг отстаёт от релиза (см. [Демо](#демо)).
- Готовые сборки включают TinyASR и распространяются на условиях GPL-3.0-or-later.

## Команда

**Артём (Sansay)** — продукт, требования и визуальное направление, ревью интерфейса на каждой итерации.

**Использование ИИ.** ИИ-ассистенты написали значительную часть кода, тестов, графики и документации: Claude (Anthropic; см. трейлеры `Co-Authored-By`), Devin (Cognition), Google Stitch и OpenAI Codex (в том числе 3D-иконки и главную картинку этого README). Автотесты не заменяют внешний аудит безопасности.

**Сторонний код и модели.** [TinyASR](https://github.com/dkaraush/tinyasr) (GPL-3.0-or-later) лежит в `src-tauri/vendor/tinyasr`. Набор мгновенных команд повторяет идеи [opensky](https://github.com/saadkamal/opensky) (MIT). GigaAM v4, Silero VAD и Supertonic 3 скачиваются отдельно под лицензиями авторов. Подробнее: [THIRD_PARTY.md](THIRD_PARTY.md).

**История разработки.** Первый коммит 21 октября 2026, `v0.1.0` — 29 октября, `v0.14.0` — 29 декабря. По релизам: [CHANGELOG.md](CHANGELOG.md).

[Архитектура](docs/ARCHITECTURE.md) · [Дизайн](docs/DESIGN.md) · [Голосовой конвейер](docs/VOICE-PERFORMANCE.md) · [История изменений](CHANGELOG.md) · [Сообщить об ошибке](https://github.com/Sansay411/App_JarvisIsland/issues/new)

## Code signing policy

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

* Signed are only Windows builds made by this repository's [release workflow](.github/workflows/release.yml) on GitHub-hosted runners from a version tag. Every release is approved by hand.
* Build provenance attestations (SLSA) are generated for every release asset by [release.yml](.github/workflows/release.yml). Verify any downloaded file with `gh attestation verify FILE --owner Sansay411`.
* Committers and reviewers: [Sansay411](https://github.com/Sansay411)
* Approvers: [Sansay411](https://github.com/Sansay411)
* Privacy policy: [PRIVACY.md](PRIVACY.md). This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

<div align="center">
  <br>
  <sub>Лицензия MIT (готовые сборки: GPL-3.0-or-later) · Jarvis v0.14.0</sub>
</div>
