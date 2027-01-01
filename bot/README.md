# Официальный бот Jarvis: @desk_voice_bot

Cloudflare Worker `jarvis-bot` (webhook), база D1 `jarvis-bot`, ответы через
Workers AI. Одно сообщение в чате: каждая кнопка и команда перерисовывают его,
а всё, что прислал человек, бот принимает и удаляет.

## Из чего состоит

| Файл | Что делает |
|---|---|
| `src/index.ts` | webhook `/hook` и расписание раз в минуту |
| `src/bot.ts` | что происходит на сообщение, кнопку и по расписанию |
| `src/stage.ts` | правило одного сообщения, отправка анимаций |
| `src/screens.ts`, `src/copy.ts` | экраны и тексты (русский и английский) |
| `src/emoji.ts` | свои эмодзи в текстах и на кнопках |
| `src/ask.ts`, `src/knowledge.ts` | «Спроси Джарвиса» и факты, на которые он опирается |
| `src/store.ts`, `migrations/` | база |
| `src/releases.ts` | версии с GitHub, общие с сайтом (`site/next/lib`) |

Проверка: `npx vitest run bot` в корне, `npm run typecheck` здесь.
Публикация: `npm run deploy`.

## Первый запуск

```bash
npm ci
npx wrangler d1 migrations apply jarvis-bot --remote
npx wrangler secret put BOT_TOKEN     # токен от @BotFather
npx wrangler secret put HOOK_SECRET   # любая длинная случайная строка
npx wrangler secret put OWNER_CODE    # код для ссылки автора
npm run deploy
```

Автором становится первый, кто откроет `https://t.me/desk_voice_bot?start=own_<OWNER_CODE>`;
второй раз ссылка не работает. У автора на главном экране появляется «Панель»:
обращения, статистика, рассылка. Сменить автора: удалить строку `owner` из
таблицы `kv` и открыть ссылку снова.

После смены токена в @BotFather: `wrangler secret put BOT_TOKEN`. Команды, настройки и webhook бот
прописывает в Telegram сам (`src/setup.ts`): по расписанию, в течение минуты после
публикации, где они изменились, или после смены токена.

## Эмодзи

34 анимированных эмодзи (`public/emoji`, WebM 100×100, до 64 КБ) собирает
`art/emoji.py` из тех же предметов и пчелы. Набор
[jarvis_by_desk_voice_bot](https://t.me/addemoji/jarvis_by_desk_voice_bot) бот
создаёт сам на имя автора, когда тот открывает свою ссылку. Telegram показывает
такие эмодзи, только пока у владельца бота есть Premium; без него люди
видят вместо них обычные. После перерисовки смени `SET` в `src/emoji.ts`:
появится новый набор.

```bash
python art/emoji.py <папка> <папка>/emoji [имя,…]   # затем скопировать *.webm в public/emoji
```

## Анимации

Предметы нарисованы в Codex (`art/props.json`), пчела снята в Blender
(`art/bee_acts.py`, модель из `art/bee.py`). Кадры лежат вне
репозитория.

```bash
blender -b --factory-startup -P art/bee_acts.py -- home,download <папка>/bee 24
python art/cut.py <папка>              # вырезать предметы из листов
python art/compose.py <папка> <папка>/out [сцена]
# уменьшить до 800×400 (ffmpeg, crf 25), чтобы экран грузился сразу, и опубликовать:
node scripts/gifs.mjs <папка>/web      # имена с хешем и src/gifs.json
```

Telegram забирает каждую анимацию один раз, дальше бот шлёт её `file_id` из
таблицы `media`. Новая картинка получает новое имя и загружается сама.

## Selling Jarvis Cloud

The bot takes Telegram Stars for 30 days of Jarvis Cloud (`/pro`, price `CLOUD_STARS`) and hands out an access code.
Order of the first deploy, because the bot is bound to the cloud Worker:

1. `cd cloud && npx wrangler d1 migrations apply jarvis-cloud --remote && npx wrangler deploy`. From this moment
   nobody uses the cloud without a code.
2. `cd bot && npx wrangler d1 migrations apply jarvis-bot --remote && npx wrangler deploy`. Within a minute the bot
   tells Telegram which updates it wants (`src/setup.ts`).

Nothing is sold while DeepSeek has no money on its account (`balance` of the cloud): the screen offers to write when
sales open, and the cron does it. The author hears once a day when less than $3 is left.

The closed chat: make a private group, add the bot as an administrator who may add and ban members. The bot itself lets
subscribers in and asks those whose paid time is over to leave. Without the group the bot does not mention it, but the
landing does: make it before sales open. Early builds and new models are posted there by hand.

Author's commands: `/gift 30` makes a code for 30 days, `/gift 30 <user id>` opens a subscription for a person of the
bot, `/refund <user id>` returns the last payment.
