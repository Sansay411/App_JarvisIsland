# Конфиденциальность

Джарвис работает на вашем компьютере. У проекта нет аккаунтов, телеметрии и
аналитики. Единственный сервер, с которым говорит приложение, — **Jarvis Cloud**
(Cloudflare Worker, код в папке `cloud/` этого репозитория). Через него идут запросы к модели, пока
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
* **Снимки экрана и звук** на диск не сохраняются. Исключение одно, дела,
  которые вы показали.
* **Дела, которые вы показали** («смотри, как я делаю»), лежат в папке
  `recipes` рядом с настройками: названия окон и кнопок, набранный текст,
  движения мыши и маленькие кусочки картинки вокруг мест, куда вы нажимали.
  Запись идёт только после вашей просьбы и пока видна плашка внизу экрана.
  Пароли, коды, номера карт и набранное в терминале не сохраняются. Когда вы
  просите модель повторить дело или поправить его, она видит его шаги и текст.
  Удалить: Настройки → «Действия» → «Сценарии».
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
| Вы просите что-то у Джарвиса через Jarvis Cloud (по подписке) | Jarvis Cloud → DeepSeek | То же, что ниже для провайдера; сервер пересылает запрос и считает его в дневном лимите |
| Вы просите что-то у Джарвиса, и в настройках есть ключ модели | Провайдер, которого вы выбрали: DeepSeek, Google Gemini, Qwen (Alibaba Cloud Model Studio), OpenAI, Anthropic, OpenRouter, свой OpenAI-совместимый адрес или ваш аккаунт ChatGPT либо Google (через установленные у вас Codex CLI и Antigravity CLI, по их условиям) | Текст просьбы и разговора, местное время, город (если он уже известен), заголовки активного и недавних окон. Снимок экрана — когда для вашей просьбы нужно посмотреть на экран |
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

С подпиской Jarvis Cloud запросы к ИИ идут через него. Сервер хранит отпечаток кода доступа, срок оплаты, номер плательщика в Telegram и номера подключённых компьютеров. Ключ уходит только на
тот адрес, для которого он сохранён. Сайты, которые вы просите открыть,
открываются в вашем браузере.

На то, что вы отправляете выбранным сервисам, распространяются их собственные
правила конфиденциальности: Cloudflare (Jarvis Cloud), DeepSeek, Google, Alibaba Cloud, Microsoft, Ollama,
ipwho.is, Open-Meteo, GitHub.

## Официальный бот в Telegram

[@desk_voice_bot](https://t.me/desk_voice_bot) не связан с приложением и ничего
о нём не знает. Это отдельный Cloudflare Worker (код в папке `bot/`). Он хранит
ваш номер, имя и ник в Telegram, язык, систему (если вы её указали), подписку на
новости, обращения к автору с ответами и последние вопросы Джарвису. Вопросы и
голосовые сообщения обрабатывает Cloudflare Workers AI, звук не сохраняется.
Стереть всё сразу: «Настройки → Стереть мои данные» в боте.

## Как удалить всё

Удалите Джарвиса («Параметры → Приложения» или ярлык удаления) и отметьте
«Настройки, история и ключи API». Тогда исчезнут и папка с данными, и ключи из
диспетчера учётных данных.

---

## Privacy (English)

Jarvis runs on your computer. The project has no accounts, telemetry or
analytics. The only server the app talks to is Jarvis Cloud (a Cloudflare Worker, source in
`cloud/`), which forwards model requests while the user has no key
of their own and stores nothing but daily usage counters per random device id
(and new devices per IP address per day).

This program will not transfer any information to other networked systems
unless specifically requested by the user or the person installing or
operating it. Speech is recognised on the computer (TinyASR or GigaAM) and
microphone audio is not sent anywhere, except in the optional Gemini Live mode.
Tasks you show once ("watch how I do this") are recorded only when you ask and
kept on the computer: window and button names, typed text, mouse movements and
small pictures around the places you clicked. Passwords, codes, card numbers and
text typed into terminals are left out. The AI provider sees the steps of a task
when you ask it to repeat or change that task.
With a Jarvis Cloud subscription, requests go through it to DeepSeek. The server keeps a hash of the access code, the paid period, the payer's Telegram id and the ids of connected computers. Otherwise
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

The official Telegram bot [@desk_voice_bot](https://t.me/desk_voice_bot) is
separate from the app and knows nothing about it (a Cloudflare Worker, source in
`bot/`). It stores your Telegram id, name and username, language, system (if you
chose one), news subscription, letters to the author with the answers, and your
last questions to the assistant. Questions and voice messages are processed by
Cloudflare Workers AI; audio is not stored. "Settings → Erase my data" in the
bot deletes all of it at once.
