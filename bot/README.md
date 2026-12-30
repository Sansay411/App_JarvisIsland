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
npm run setup                         # с BOT_TOKEN и HOOK_SECRET в окружении
```

Автором становится первый, кто откроет `https://t.me/desk_voice_bot?start=own_<OWNER_CODE>`;
второй раз ссылка не работает. У автора на главном экране появляется «Панель»:
обращения, статистика, рассылка. Сменить автора: удалить строку `owner` из
таблицы `kv` и открыть ссылку снова.

После смены токена в @BotFather: `wrangler secret put BOT_TOKEN`, затем `npm run setup`.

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
(`art/bee_acts.py`, модель из `site/next/art/bee.py`). Кадры лежат вне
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
