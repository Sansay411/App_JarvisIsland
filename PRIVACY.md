# Конфиденциальность

Джарвис работает на вашем компьютере. У проекта нет аккаунтов, телеметрии и
аналитики. Единственный сервер проекта — **Jarvis Cloud** (Cloudflare Worker,
код в папке `cloud/` этого репозитория). Через него идут запросы к модели, пока
вы не указали свой ключ. Он ничего не сохраняет из содержимого: в базе лежат
только дневные счётчики (сколько запросов на случайный номер устройства и
сколько новых устройств с IP-адреса за день). Версии до 0.13.0 отправляли туда
ещё и речь; новые этого не делают.

## Что остаётся на компьютере

* **Ваш голос.** Имя «Джарвис» и сами просьбы распознаёт модель на вашем
  компьютере (TinyASR или GigaAM). Звук с микрофона никуда не отправляется.
  Исключение одно: голосовой режим Gemini Live, если вы сами его выбрали.
* **Настройки, история, журнал действий, кэш озвучки и модели** — в
  `%LOCALAPPDATA%\dev.jarvis.desktop` (на macOS — в папке приложения в
  `~/Library`).
* **Ключи API** — в диспетчере учётных данных Windows (на macOS — в связке
  ключей). В базу, журналы и интерфейс они не попадают.
* **Снимки экрана и звук** на диск не сохраняются.
* **Наставник** смотрит заголовок активного окна и, на YouTube, Instagram и
  VK, адрес открытой вкладки — только чтобы считать минуты коротких видео.
  Это остаётся на компьютере: в базе лежат минуты по сайтам, а не история
  просмотров.
* **Календарь** хранится в той же базе; без подключённого Google он не
  покидает компьютер.
* **Офлайн-режим.** При выбранном локальном Ollama или LM Studio просьбы и
  разговор обрабатываются сервером на этом же компьютере. Модели скачиваются
  один раз; после этого для ответов сеть не нужна.

## Что уходит в сеть и куда

Только то, что вы включили сами, и только туда, куда вы указали.

| Когда | Куда | Что |
|---|---|---|
| Вы просите что-то у Джарвиса без своего ключа (по умолчанию) | Jarvis Cloud → DeepSeek | То же, что ниже для провайдера; сервер пересылает запрос и считает его в дневном лимите |
| Вы просите что-то у Джарвиса, и в настройках есть ключ модели | Провайдер, которого вы выбрали: DeepSeek, Google Gemini, Qwen (Alibaba Cloud Model Studio), OpenAI, OpenRouter или свой OpenAI-совместимый адрес | Текст просьбы и разговора, местное время, город (если он уже известен), заголовки активного и недавних окон. Снимок экрана — когда для вашей просьбы нужно посмотреть на экран |
| Выбран локальный Ollama или LM Studio на этом компьютере | Никуда | Просьба обрабатывается локальным сервером на этом же компьютере |
| Вы скачиваете локальную модель через Ollama | Серверы Ollama | Скачиваются файлы модели; содержимое просьб туда не отправляется |
| Выбран голосовой режим Gemini Live | Google Gemini | Звук с микрофона во время разговора |
| Джарвис говорит онлайн-голосом (Дмитрий или Светлана, по умолчанию) | Microsoft (озвучка Edge) | Текст ответа. С голосом на компьютере текст никуда не уходит |
| Вы спрашиваете погоду или «что рядом» | ipwho.is, Open-Meteo | IP-адрес (по нему определяется город), координаты города |
| Вы просите что-то про GitHub | api.github.com | Запрос к вашему профилю и репозиториям |
| Вы включаете голос впервые | GitHub Releases проекта sherpa-onnx | Скачиваются голосовые модели |
| Вы подключили Google Календарь (свой OAuth-ключ из Google Cloud) | googleapis.com | События основного календаря: название, время, место, описание, цвет — в обе стороны, раз в несколько минут |
| Вы добавили своего Telegram-бота | api.telegram.org | Сообщения вашему чату: план дня, итог, напоминания, ответы Джарвиса; ваши сообщения боту |
| Карточки для ленты знаний (если есть ключ модели) | Ваш провайдер модели | Тема (программирование или английский) и список уже известных карточек — без ваших данных |
| Проверка обновлений (раз в шесть часов; выключается в «Настройки → Основное → Обновления») | github.com | Запрос файла `latest.json` этого репозитория |

Без своего ключа запросы к ИИ идут через Jarvis Cloud. Ключ уходит только на
тот адрес, для которого он сохранён. Сайты, которые вы просите открыть,
открываются в вашем браузере.

На то, что вы отправляете выбранным сервисам, распространяются их собственные
правила конфиденциальности: Cloudflare (Jarvis Cloud), DeepSeek, Google, Alibaba Cloud, Microsoft, Ollama,
ipwho.is, Open-Meteo, GitHub.

## Как удалить всё

Удалите Джарвиса («Параметры → Приложения» или ярлык удаления) и отметьте
«Настройки, история и ключи API». Тогда исчезнут и папка с данными, и ключи из
диспетчера учётных данных.

---

## Privacy (English)

Jarvis runs on your computer. The project has no accounts, telemetry or
analytics. Its only server is Jarvis Cloud (a Cloudflare Worker, source in
`cloud/`), which forwards model requests while the user has no key
of their own and stores nothing but daily usage counters per random device id
(and new devices per IP address per day).

This program will not transfer any information to other networked systems
unless specifically requested by the user or the person installing or
operating it. Speech is recognised on the computer (TinyASR or GigaAM) and
microphone audio is not sent anywhere, except in the optional Gemini Live mode.
Without an own key, requests go through Jarvis Cloud to DeepSeek. Otherwise
requests go only to the
services the user configures: the AI provider for which the user saved an API
key (the request text, conversation, local time, city if
known, titles of the active and recent windows, and a screenshot when the task
needs one), the online voice (reply text, to Microsoft; the on-device voice sends
nothing), the optional Gemini Live voice
mode (microphone audio), and, when asked, weather (ipwho.is, Open-Meteo) and
GitHub. With a local Ollama or LM Studio provider on the same computer, requests
stay on that computer; only the one-time model download uses the network. If the
user connects Google Calendar, googleapis.com receives events of the primary
calendar both ways with the user's own OAuth client; if the user connects a
Telegram bot, api.telegram.org carries messages to and from the bound chat.
The mentor reads window
titles and, on YouTube, Instagram and VK, the active tab's address locally to
count short-video minutes; it stores minutes per site, not a watch history.
The app checks this repository on GitHub for updates every six hours;
this can be turned off in the settings. Uninstalling with «Настройки, история
и ключи API» checked removes all local data and stored keys.
