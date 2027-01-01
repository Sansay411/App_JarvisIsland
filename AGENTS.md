# Notes for coding agents

## Verify a change

```bash
cd src-tauri && cargo test --lib                  # Rust unit tests (voice gate, media grammar, agent, store…)
cd src-tauri && cargo check                       # the app itself, no warnings expected
npx tsc --noEmit                                  # TypeScript
npx vitest run                                    # frontend unit tests
npx vite build                                    # production frontend bundle (dist/ is git-ignored)
cd cloud && npm ci && npm run typecheck           # Jarvis Cloud Worker types
cd site && npm ci && npm run typecheck            # Landing Worker types
cd bot && npm ci && npm run typecheck             # Telegram bot Worker types
cargo check --manifest-path installer/Cargo.toml  # Windows installer (Windows only)
cargo test --manifest-path installer/Cargo.toml   # Windows installer unit tests (Windows only)
```

Visual QA without the native app: `npx vite --port 1420` (`&dock=0` hides the
scene switcher), then open
`/qa/notch-showcase.html` (every island state; `?preset=command`, `focus`,
`nook-events`, `event-soon`, `event-now`, `compact-soon`, `ask-actions`,
`ask-targets`, `ask-talk` for the command bar, the chat,
focus row and calendar states) and
`/qa/workspace-showcase.html?scene=workspace-active|workspace-empty|settings-voice|settings-behaviour`,
`/qa/planner.html?view=day|4day|week|month&plan=1` (the Google-style planner
with a sample week) and `/qa/reset.html?reason=budget|strict|voluntary&screen=feed|games|workout|breath|step|done|started&plan=1`
(«Перезагрузка»; `&reward=level|record` for the other «Готово» screens).

## Island and calendar

* The opened island has two tabs, «Обзор» and «Полка» («Звук» opens from the
  headset chip). Don't add tabs without the owner's word: they were removed on
  purpose in 0.14. They are named in words: the owner did not like two icons
  (2026-12-31). The day is `views/DayView.tsx`
  (a short list; the date in words is `dayTitle.ts`, tested).
* `store/agenda.ts` mirrors the planner's events for the island (a week back
  to four weeks ahead, reloaded on `planner:changed`) and decides the
  reminder card and the compact count-down (`planner.islandRemind` minutes,
  shown once per block and phase, remembered in `localStorage`). Its pure
  helpers (`dayRows`, `upcoming`, `focusBlock`) have tests.
* The 3D icons in `src/mentor/art/` are 256 px WebP cut from Codex renders
  (512 px masters, same clay style as `installer/ui/hero.png`); keep new ones
  in that style and size.

* The chat (asked for by the owner on 2026-12-30) is one line under both decks:
  `views/AskView.tsx`, state in `store/ask.ts`. No buttons for actions there:
  they are called with `/` (`ACTIONS` in `ask/tokens.ts`, plus the user's
  routines), windows, monitors, programs and the shelf with `@` (`ask.rs`). A
  picked window goes to the turn as its handle and title (`ask_point`), never
  into the words consent is built from. `send` gives the keyboard back to the
  user's window first. A finished talk folds after a minute.

* «Полка» opens on a board (`views/FolderDeck.tsx`, styles in `views/shelf.css`):
  five folder cards with papers peeking out («Отложено» first, in blue: click
  opens it, dragging takes everything), the newest pictures, «Вставить»
  (`hub_shelf_paste`, reads the clipboard only on that press) and «Отложенное в
  чат» (`shelfChat.ts`). A flatter board with a pile and small folders was
  rejected by the owner on 2026-12-31. Data: `store/desk.ts`, Rust
  `filekit/desk.rs`, IPC `hub_desk`: names, dates and pictures only. On macOS
  nothing is read, the system would ask the user about each folder.
* The content comes in while the shell is still growing (`roomFor` in
  `geometry.ts`), then its parts follow in one short cascade: class `rise` in
  `peek.css`, held until `.island-content[data-on]`. `island.css` is loaded
  after the views' own styles, so a view that overrides `.view` needs two
  classes (`.view.view-drop`).

## Widgets

* Asked for by the owner on 2027-01-01. «Обзор» is a board of widgets
  (`src/widgets/Board.tsx`, 4 columns, `arrange` in `model.ts`). «Изменить» or a
  right click turns on arranging: a press chooses a tile, a drag moves it, its
  corner stretches it, everything else is in `BoardPanel.tsx` below. The island
  stays open meanwhile (Esc, «Готово» or a minute without the pointer end it).
  The same widgets stand in windows of their own. Kinds: `player`, `weather`, `clock`, `day`, `focus`,
  `note`, `countdown` and `html`, a page JARVIS writes. Settings →
  «Действия» → «Виджеты» (`WidgetsSection.tsx`). Two rows of the board are as
  tall as «Полка»: switching tabs must move nothing.
* The owner could not read icon buttons here (2027-01-01): every control of a
  widget is named in words, sizes are «Маленький», «Средний», «Большой».
  `appearance.board` is the look of the whole board: `cards`, `bare` (no cards),
  `hidden` (only the tabs and the chat line). Settings show the same `Board`
  with `fixed`.
* A window has no buttons but «Меню»: `widgets/menu.rs`, an ordinary menu. It is
  stretched by any edge and drawn by its shape (`sizeOfBox` = `Size::of`), lines
  up with the screen and its neighbours when let go (`snapped`), and `locked`
  stops both.
* Rust `widgets/`: `mod.rs` keeps them in `<local data>/widgets` and is the one
  that decides, `window.rs` opens and places the windows (`tile-<id>` for ready
  kinds, `widget-<id>` for pages), `page.rs` serves the pages. Kinds and colours
  are written in Rust and in `model.ts`; a test compares them.
* A page of JARVIS is untrusted: a sandboxed iframe on a foreign address
  (`jwidget.box.localhost`, so Tauri gives it no commands), a CSP without network
  until the user presses «Разрешить» for the sites it named, and
  `widgets::guard`, which lets a `widget-*` window call five commands about
  itself. Keep all three. It speaks to the shell only by `postMessage`
  (`PageFrame.tsx`).
* Live, with the dev server running: a page that tries to get out, in its
  window and in a frame like the island's:
  `cargo test --lib widget_page_is_alone_live -- --ignored --nocapture`. The
  windows, their menu and lining up: `OUT=<folder>` with `widget_windows_live`.
* Tools `widget_make` and `widget_manage`; how to write a page is in `GUIDES`
  («виджет»). Never make a widget by a script (see `refuse.rs`).
* QA: `/qa/notch-showcase.html?preset=nook|nook-more|nook-edit`
  (`&look=bare|hidden`), `?preset=widget-windows&size=s|m|l`,
  `/qa/workspace-showcase.html?scene=settings-widgets`.

## Sky: colours, faces, light

* Asked for by the owner on 2026-12-31 (OpenAI Skydive as the reference). The
  island and the whole chat are always black: the owner did not want the chat
  light, nor any glow or ground behind it. Only the settings follow
  `appearance.theme` (`system|light|dark`, `ui/surfaceTheme.ts`):
  `data-surface="sky"` with `data-theme` takes its colours from
  `src/styles/daylight.css` or `night.css`. Never write a bare white or navy
  there: use `--glass-rgb`, `--ink-rgb`, `--shade-rgb`, `--raised`, `--pick`.
  Behind them lies `ui/SkyStill.tsx`, a still CSS gradient. A moving one that
  followed the pointer was removed by the owner the same day: don't bring it
  back. JARVIS's presence is `--live` (sky blue), the user's main action is
  black on light and white on black. The landing has its own blue.
* Replies are Markdown: `workspace/markdownBlocks.ts` parses the blocks (nested
  lists, tables also while they are being typed, tasks, quotes, code),
  `Markdown.tsx` draws them, `markdown.css` has sizes in em (the island and the
  cards use the same). Read aloud, a table goes row by row (`tablesForSpeech`,
  `speakable` in `voice/phrases.rs`).
* The only moving light is `ui/VoiceGlow.tsx` under a talk by voice; it stops
  when the window is hidden or motion is reduced.
* Faces: six felt heroes of our own (`HeroSkin.tsx`, eyes and mouth drawn live
  in `eyes.tsx`, bodies in `skins/art`, rendered by Codex) and three kept from
  before: «Янтарь», «Изумруд» (id `pixel`) and «Ртуть». The owner had the rest
  removed on 2026-12-31 and does not want a bee among them. `store/mod.rs`
  moves a removed choice to «Осьминог» (kv `appearance.sky`). Rust `SKINS` must
  list the same ids in the same order.
* The chat and the island show work the same way: `workspace/Steps.tsx`
  (a thread of steps, places as tiles, the last screenshot). The picture comes
  with `AgentEvent::ToolFinished.preview`, only from tools that look at the
  screen, and only the newest is kept.

## Settings

* Seven pages (`PAGES` in `settingsNav.ts`), each made of sections; section ids
  are deep links from Rust and must keep working. The owner found the window
  overloaded: a rare option goes into a `<details className="more">`, not into
  sight. The faces stand on «Джарвис» (asked for on 2026-12-31), without
  expression buttons: they answer to the pointer.
* The look: a still sky behind the window, a rail with a raised selected item,
  one big glass page, groups divided by a heading and hairlines without frames,
  a choice made of blocks (`.blocks`, `.block`), services with their logos
  (`ui/BrandMark.tsx`). A framed, flat look like Codex was tried and rejected by
  the owner on 2026-12-31.
* Scenarios and connections are cards (`cards.css`): the name is a button
  stretched over the card, other controls stand above it. Scenario pictures and
  ideas are in `scenes.ts` (`art/`, same clay style as `src/mentor/art`), logos of
  the catalog in `ui/ServiceMark.tsx`: a new catalog entry needs one there. QA
  `scene=settings-skills` and `scene=settings-mcp`.

## Building fast

* `npm run app` builds `src-tauri/target/fast/jarvis.exe` with the incremental
  `fast` profile; `npm run app -- --install` puts it over the installed copy
  (the old one stays as `jarvis.previous.exe`). Releases use the `release`
  profile, 16 codegen units without LTO.
* Windows links with `rust-lld` (`src-tauri/.cargo/config.toml`). Release
  caches are warmed by pushes to `main` that touch the lock files; a tag only
  reads them.

## Gotchas

* Line endings are enforced as LF by `.gitattributes`, `.editorconfig`, and CI
  (except `*.bat`, `*.cmd`, and `*.ps1`, which use CRLF). Check locally with
  `git ls-files --eol | grep 'i/crlf'` (should return nothing outside Windows
  scripts).
* On 2026-11-21 files had gone missing inside `node_modules` and in
  `src-tauri/target/debug/build/*/out`. Symptoms: Vite «Cannot find module
  './lib/source-map-consumer'», `tsc` errors about `MotionStyle`, cargo
  «couldn't read …/out/bindgen.rs». Fix the cache, not the code:
  `cargo clean -p <crate>`; for npm, install the lockfile into a temp folder
  and copy over only the missing files.
* Voice behaviour is decided in `src-tauri/src/voice/intent.rs` (whose words
  are these) and `agent/fast.rs` (exact local commands). Their tests use real
  phrases from the logs; add new live misfires there first.
* The repo moved from `C:\Users\-pin\Documents\Jarvis` to `E:\Jarvis` on
  2026-11-22. Build-script outputs in `src-tauri/target/*/build/*/output`
  still pointed at the old path, so a crate that had to rebuild (after a
  `windows` feature change) failed with «could not find native static library
  `WebView2LoaderStatic`». Fix: `cargo clean -p <crate>` (and `--release`).

## Planner, mentor, Telegram

* `planner/` keeps events as local wall-time strings (`YYYY-MM-DDTHH:MM`,
  all-day `YYYY-MM-DD`, ends exclusive) so range queries are string compares;
  `planner/google.rs` mirrors the primary calendar (push first, then a
  windowed pull: 35 days back, 120 ahead). Unit tests cover the mapping and
  the reconcile rules without network.
* `mentor/guard.rs` polls the foreground window every 2 s; the address bar is
  read over UIA only when the title changes on YouTube/Instagram/VK. Closing
  uses the selected tab via UIA, Ctrl+W only if the same page is still in
  front. `mentor/seed.rs` holds the offline cards (checked by a test).
* `telegram/` long-polls inside the app; one bound chat (`/start CODE` from
  Settings). Never log Bot API URLs: the token is in them.

## Jarvis Cloud (`cloud/`)

* A Cloudflare Worker (`jarvis-cloud`, https://jarvis-cloud.credo-x5.workers.dev)
  with a D1 database of daily counters. It holds `DEEPSEEK_KEY`, `YANDEX_KEY`
  (SpeechKit, Kazakhstan installation) and `TOKEN_SECRET` as Worker secrets:
  never put them in the repo, the app or logs. Change one with
  `cd cloud && npx wrangler secret put NAME`; limits and prices are `vars` in
  `cloud/wrangler.jsonc` (deploy: `npx wrangler deploy`, migrations:
  `npx wrangler d1 migrations apply jarvis-cloud --remote`).
* Routes: `POST /v1/register` → device token `j1.<uuid>.<hmac>`;
  `/v1/chat/completions` and `/v1/tools/{search,fetch}` (DeepSeek, model forced
  to `deepseek-flash`, output capped), `/v1/tts` (SpeechKit v3 body, streamed),
  `/v1/stt` (raw 16 kHz LINEAR16 ≤ 30 s → `{text}` through the async v3 API:
  Kazakhstan has no sync REST recognition). Caps answer 429 with
  `error.code = "jarvis_limit"`; the app shows that message instead of retrying.
* App side: `src-tauri/src/cloud.rs` (token in the credential store as
  `JARVIS/cloud-token`), preset `jarvis-cloud` (the default), DeepSeek without
  an own key falls back to it. Pure Worker helpers are tested by the root
  `npx vitest run` (`cloud/test`); `cd cloud && npm ci && npm run typecheck`
  checks the Worker.
* The cloud is paid (the owner's word, 2027-01-02: no free use). Every route that
  costs money needs a plan (`subs.ts`): without one 424 `jarvis_paid`, DeepSeek
  without money 424 `jarvis_down`. `LIMIT_WEB` is the part of the daily
  requests that may search; the day's budget is the larger of `BUDGET_USD` and
  `BUDGET_USD_PER_PLAN` for every paid plan. 424, because installed versions show its words
  at once and do not repeat it. Limits are counted per subscription (`sub:<id>`),
  a code opens 3 computers, only its hash is kept. Plans are granted through the
  `Subscriptions` entrypoint (`main.ts`), which only the bot is bound to; tests
  import `index.ts`. In the app: `cloud::refusal`, `cloud_activate`,
  `settings/CloudPlan.tsx`; QA `scene=settings-mode&quota=none`. Web search for
  models without one of their own goes through the cloud, so it needs a plan too.
* `/v1/stt` and `/v1/tts` are only for installed versions before 0.13.0: the
  app itself no longer calls them. Recognition there needs the role
  `ai.speechkit-stt.user` on the service account (synthesis:
  `ai.speechkit-tts.user`).

## Release

* `installer/` is a separate crate with two windows sharing `src/lib.rs`:
  `jarvis-setup` (embeds the NSIS package) and `jarvis-uninstall`. Order:
  1. `cargo build --release --manifest-path installer/Cargo.toml --bin jarvis-uninstall`
  2. `npm run tauri build` — `src-tauri/windows/hooks.nsh` packs that exe and
     makes it `UninstallString` (skipped with no error if it isn't built);
  3. `cargo build --release --bin jarvis-setup` in `installer/` with
     `JARVIS_PAYLOAD=<path to *_x64-setup.exe>`; without it the window opens
     with nothing to install (handy for UI work).
* The uninstall window forwards any `/S`, `/P`, `/UPDATE` or `_?=` call to the
  NSIS `uninstall.exe` unchanged (updates call `UninstallString` that way).
  UI work: `target/debug/jarvis-uninstall.exe --demo` (debug builds only,
  touches nothing), or serve `installer/ui/` and open `uninstall.html`. Never
  run it without `--demo` against the real install: it finds Jarvis through
  the registry and removes it. To test the real flow, make a folder with an
  empty `jarvis.exe`, a stand-in `uninstall.exe` and the uninstaller, and
  untick both boxes (the data step uses the real `%LOCALAPPDATA%`).
* Windows signing (SmartScreen/antivirus): planned through SignPath Foundation
  (free for OSS, signs only GitHub Actions builds, each release approved by
  hand). Everything that runs needs a signature: `jarvis.exe`,
  `jarvis-uninstall.exe`, the NSIS package and its `uninstall.exe`, and
  `jarvis-setup.exe`. Don't add packers (UPX) or self-deleting scripts.
* `tools/shell/refuse.rs`: hidden or encoded scripts, downloaded code and changes
  to the protection are never run, also when confirmed. On 2026-12-31 one hidden
  widget script made Kaspersky delete `jarvis.exe` (`PDM:Trojan.Win32.Generic`,
  judged by behaviour). After the antivirus stops a command, the turn runs only
  commands that look. Never reword a command to get it past an antivirus.
* Update packages are signed: `npm run tauri build` needs
  `TAURI_SIGNING_PRIVATE_KEY` (the file `~/.tauri/jarvis-updater.key`) and
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (`~/.tauri/jarvis-updater.password`).
  CI has both as repository secrets. Losing the key means installed copies can
  no longer be updated.
* Before tagging, run `node scripts/verify-release-version.mjs` (or
  `node scripts/verify-release-version.mjs --tag vX.Y.Z` to also check the tag
  and `CHANGELOG.md` heading) — `.github/workflows/release.yml` runs the same
  check in its `verify-version` pre-flight job.
* `git tag vX.Y.Z && git push --tags` runs `.github/workflows/release.yml`:
  Windows + both macOS arches, then `latest.json` and the release notes from
  `CHANGELOG.md`.

## Voice: two recognisers, two voices

* `voice/stt.rs` runs TinyASR (`tinyasr`, default) or GigaAM v4 (`gigaam-v4`);
  both on the computer, whichever is downloaded steps in for the other.
  TinyASR is vendored in `src-tauri/vendor/tinyasr` (GPL-3.0-or-later, see
  `THIRD_PARTY.md`); it uses its own Silero file, not the app's.
* `voice/tts.rs`: online Edge voices (Дмитрий, Светлана) and Pokka Mini on the
  computer (`voice/pokka.rs`, vendored CPU-only engine in
  `src-tauri/vendor/pokka-core`, streamed; speed without a change of pitch is
  `voice/tempo.rs`). Supertonic 3 is no longer offered: it only speaks until
  Pokka is downloaded. Compare them with
  `cargo test --lib offline_voices_live -- --ignored --nocapture` (2026-12-30:
  first sound 160 ms against 1400 ms in a debug build, words lost 2 of 70
  against 4). Lists for Settings are in `src/settings/voiceChoices.ts`.
  Don't add engines back without the owner's word: two of each is the point.
  After the online voice fails, the offline one speaks for 5 minutes
  (`EDGE_FAILED` in `tts.rs`) instead of timing out before every phrase.
* Compare recognisers with `cargo run --example asr_bench` and
  `cargo test --lib live_desk_words -- --ignored --nocapture` (4 min).
* TinyASR gets a vocabulary (`DESK` in `stt.rs`: names of programs): without it
  «в Фигме» came back as «в фильме» (12 words lost of 188 against 2). GigaAM,
  when chosen, reads whole requests after TinyASR (`exact_stt`, `better_of`).
* Decoding starts in the closing silence (`VadEvent::Pause`), a phrase cut in the
  middle waits 1.4 s for the rest (`intent::unfinished`, `REST_OF_THOUGHT`).
* `hearing` lessons rewrite only the name and words spelled in another alphabet;
  the rest are a hint in the prompt. Learned pairs of ordinary words had been
  spoiling good transcripts.
* The online voice has `ONLINE_PATIENCE` (1.2 s) for its first sound, then the
  offline one says the same phrase. Edge itself failed 12 of 12 on 2026-12-30.

## Computer control

* `tools/control.rs` is the loop around every tool that moves the mouse or
  types: `begin` (raises the «Стоп, Esc» pill, arms the user's Esc), `Watch` (waits until
  the screen settles, says whether it changed, attaches a fresh screenshot when
  the action was aimed by one) and `end` at the end of the turn. New input tools
  must go through it. `note_own_keys` keeps our own Esc from stopping the turn.
* While he works the second cursor and the pill are on screen from the first
  line, also when no place is known: `show_vworking` (opening, looking for a
  name, waiting) and `work_point` (caret, else the last place in the front
  window, else its middle). The pill lives only with the cursor. Browsers and
  Figma name no caret: scripts of keys alone used to show nothing. The log says
  «JARVIS's cursor is on screen».
* `screen_read` returns OCR text with click coordinates (`find`, `wait_s`).
  The pill is `src/overlay/ControlFrame.tsx`: black like the island, with the
  face, what is being done, the time and a «Стоп Esc» button that calls
  `overlay_stop_control` (the same as the user's Esc). It steps up
  when the cursor works under it (`inTheWay`), or JARVIS would press his own
  stop button. The yellow frame around the screen
  was removed by the owner, don't bring it back.
* Live checks: `cargo test --lib control_look_live -- --ignored --nocapture`
  (read-only) and `control_act_live` (moves the real mouse in its own window:
  run it only when nobody is at the computer).

## Instant computer commands

* `agent/desktop.rs` maps whole phrases (RU/EN) to tool calls with no model:
  scroll, tabs, zoom, find, dictation, clicks at the cursor, windows,
  screenshot, «где кнопка», numbers. Anything longer or vaguer must stay with
  the model (`longer_requests_stay_with_the_model`); add a live misfire there
  first. It runs after the media grammar, so player words win.
* `tools/quick.rs`: `desktop_scroll|click|point`, `screen_copy`,
  `screen_numbers` (≤48 badges over named UIA controls, 20 s, one click per
  list, overlay item `number`, QA `/qa/overlay.html?scene=numbers`).
  `desktop_click` and `desktop_point` are not offered to the model.
* The short-video guard (`mentor.guard`, the «Перезагрузка» window) is off by
  default since 0.14.

## Several monitors, looking at the result

* `monitors.rs` numbers the screens: the main one is 1, the others follow from
  left to right. `screen_look` takes `monitor` or `target: "all_screens"`,
  `window_action` moves a window to a `monitor`.
  Live: `monitors_act_live` (real mouse, a window of its own on every screen,
  idle PC only).
* `computer_do` also has `drag X Y X2 Y2` and `paste "…"`. `prompt::program_guide`
  adds a guide for one program (Figma) only when it is named or in front.
* `agent/verdict.rs`: before a reply to a command that touched the screen is
  spoken, a fresh screenshot goes to a request of its own that judges the result.
  «Not done» returns the task. Gemini twice reported a finished design over an
  empty canvas. Live: `verdict_live`.

## Voice: who has the floor

* Headphones: `Pipeline::yield_to_user` lowers the reply with the first sound
  (`AudioIo::set_soft`), stops it after `TALK_OVER_MS` of speech and never plays
  while the user talks (`HOLD_DROP` drops a reply nobody waits for). Through
  speakers the echo guard and the stop-word rules stay as they were.
* `Context::engaged`: called by name less than `INVITE_FOR` ago, or an answer
  ended less than `FOLLOW_UP` ago in headphones. What is said then goes to the
  model whatever its shape, and an ignored phrase does not fold the island.
  Through speakers the conversation still closes after the answer: the room
  used to answer for the user.
* Words during a task go through `during_task`: `intent::mid_task` tells a
  correction (drops the task) from a device command (done beside it) and an
  addition (`Agent::add_to_turn`, read by the model with its next step;
  `WORDS_ADDED` tells the voice loop to drop what was said before that). Added
  words of an addressed request extend the turn's grants.
* `Recognizer::hear` decodes hurried speech (`HURRIED` letters per second) once
  more, slowed down. Measure with
  `cargo test --lib live_fast_speech -- --ignored --nocapture` (synthetic voices).

## Training the small model (`training/`)

* `make_dataset.py` builds synthetic Russian examples from templates, `train.py`
  is a LoRA run for a rented GPU, never for the owner's computer. No real
  conversations go in. `prompt.json` comes from `export_training_prompt`: write
  it again after a change of the offline tools. The phrases of
  `LOCAL_COMMANDS`/`LOCAL_TALK` are the check and stay out of the set.
* The trained model is called `jarvis-gemma…` (`settings::is_trained_model`):
  it alone gets `TRAINED_OFFLINE_TOOLS` and `prompt::trained_core`. Never train
  on Gemini or ChatGPT output (their terms). `training_scripts_would_start`
  checks every script of the set with the app's own parser.
* Ollama refuses a whole conversation over one assistant message with neither
  words nor calls (`is_blank_answer`: never saved, never sent). It came from
  hidden thinking eating the token limit: a trained model gets
  `reasoning_effort: none` (`body` in `ai/openai.rs`).
* `practice.py` (with `drawings.py`) is the second lesson, for what failed in
  real use. It has its own random stream: never change the older generators,
  the rewordings in `phrases.jsonl` match them by the words of the request.
  A step with `"learn": false` is a mistake the model reads but does not learn.
* `lesson3.py` is the third lesson, built after `practice.py` (they share its
  random stream). `train.py` takes the newest lesson whole and `--old` of the
  rest. `days_ahead` is written twice, in `agent/prompt.rs` and
  `make_dataset.py`: change both. Its model was not better than the second one
  and is not installed (numbers in `training/README.md`). Compare models over
  three runs: one run swings by a task or two.
* `lesson4.py` is the fourth lesson. Its model is called `jarvis-gemma-lite…`
  (`settings::is_light_model`) and reads `agent/light.rs`: a prompt of 900 tokens
  with the tools named in a line each, no schemas on the wire, results through
  `light::slim`, ready drawings called by name (`by_name` in `mend.rs`). After a
  change there export `prompt.json` and train again. The older models keep the
  long prompt. `phrases.jsonl` lives only in the Kaggle output: without it the set
  built here is smaller by about 5000 rows.
* `slim.py` takes the languages JARVIS does not speak out of a finished GGUF
  (3.19 to 1.54 GB, the same results): the owner wants the model lighter, never
  heavier (2027-01-01). `vocab.b64` is the list of pieces that stay; `check` shows
  whether a text is cut another way. The thinking layers stay at four
  bits: three bits or a two-bit base broke the model.
* `npm run model` (`scripts/model.mjs`) puts the model from GitHub Packages into
  Ollama; `training/github/model.yml` publishes it and belongs in a private
  repository: a package of a public one is public.
* `agent/mend.rs` puts the trained model's calls right before they run: a drawing
  comes from `agent/drawings.json` (exported from `training/drawings.py`: change
  both), a message goes only to a name the user has said («Оле» once became
  «Олег»). It also refuses windows moved unasked and a request saved as a
  fact; `finish.rs` pushes when a program was only opened. `RAW=1` with `local_models_live` judges the model without it.
* `local_models_live` also plays the `life` cases (`bench.rs`): a long day
  before the request, errors in the app's own words. A small model draws in
  Figma by one SVG in `text` (`prompt::SMALL_FIGMA`), and gets a program guide
  only when it has `computer_do`.
* On Kaggle `kaggle.ipynb` learns on both T4 cards (`torchrun`), then
  `train.py --finish` checks the result and writes the GGUF on one. Its
  half-made files need 21 GB: keep them out of `/kaggle/working`.
* Rewordings by the open Gemma 4 26B (`phrases.py`) go through `lost` in
  `make_dataset.py`. Its `talks.jsonl` is never used raw: the talks claim things
  nobody did. `talks_read.jsonl` holds the 170 that passed a reading by eye.

## Voice: instant commands

* `voice/vad.rs` runs a second Silero detector with a 0.28 s end pause
  (`QUICK_SILENCE_S`). For phrases up to 2 s it sends `VadEvent::Quick`;
  `local.rs` decodes it and, if `intent::quick_final` says the words are an
  exact player/device command or stop words, answers at once and drops the
  rest of the utterance (`consumed_seq`). Everything else still waits for the
  0.75 s end.
* `fast::bare` collapses one word said several times («дальше дальше»).
  Player words that need an open player are in `NEEDS_PLAYER` (`старт`,
  `вперёд`, `другую`). Without the name, dormant, exact player words and
  short sound commands (`intent::device_word`: «громче», «тише»,
  «громкость 30») act silently (`quiet_next`).

## Planner and the agent

* `planner/suggest.rs`: the model plans from the user's `wishes` (IPC
  `planner_suggest { date, wishes }`, the «Что важно в этот день?» box,
  Telegram «план дня: …»); the fixed plan is only the no-model fallback.
* `calendar_manage` has `free` (free windows for up to 7 days) and `plan`
  (several blocks at once, `check_blocks` skips clashes with a reason).

## MCP catalog

* `src/settings/mcpCatalog.ts`: the one-click catalog in Settings →
  «Подключения». Every package is pinned to a release at least a week old
  (check `npm view <pkg> time` / PyPI before bumping); `{field}` placeholders
  are filled from the card's inputs; env/header values go to Credential
  Manager through `mcp_save`. `mcpCatalog.test.ts` checks ids, placeholders
  and pins.

## Official Telegram bot (`bot/`)

* @desk_voice_bot, a Cloudflare Worker `jarvis-bot` with a webhook, D1 and
  Workers AI (not the user's own bot in `src-tauri/src/telegram`). Secrets
  `BOT_TOKEN`, `HOOK_SECRET`, `OWNER_CODE`; first launch, author link and
  animations are described in `bot/README.md`.
* One message per chat, always: screens are pure functions in `screens.ts`,
  only `stage.ts` talks to Telegram about messages (`show` edits, `push` sends
  a new one with a sound and removes the old). Never call `sendMessage`
  elsewhere. `users.rev` grows with every action: check it before painting
  anything that took time.
* Markup is Bot API rich HTML (`rich_message.html`); the fake Telegram in
  `test/fakes.ts` refuses unknown tags, bad nesting and wrong buttons. Texts
  are in `copy.ts`, RU and EN with the same keys, no long dashes. No emoji typed into texts: the only ones
  are the bot's own animated set, `em("bell")` in `screens.ts` and `ICONS` in
  `emoji.ts`. They need Telegram Premium on the account that owns the bot;
  without it Telegram shows ordinary ones. A refused screen is repainted
  without them, the reason is in kv `emoji_refused`.
* The bot sells Jarvis Cloud for Telegram Stars (`/pro`, price `CLOUD_STARS`, 30
  days, renewed by Telegram). A payment is written to `payments` before Telegram
  hears «ok» and told to the cloud afterwards; the cron repeats what failed.
  Nothing is sold while `balance()` of the cloud is 0 or unknown: the screen keeps
  a waiting list (`pro_wait`), the cron writes to it when sales open.
  Author's commands: `/gift <days>` makes a code, `/gift <days> <user id>` opens a
  subscription for a person (a payment of 0 Stars), `/refund <user id>` returns
  the last payment.
* What subscribers get besides the cloud (asked for by the owner on 2027-01-02): a closed chat
  (kv `club`, `club_members`; only the author connects it, the bot answers
  requests to join and sees people off), early builds and new models posted
  there, their letters first. A perk is named in the bot only when it exists; the
  landing (`plans` in `site/next/src/copy.js`) has the same price and limits, a
  test compares them.
* `setup.ts` tells Telegram the commands, settings and webhook from the cron, once
  after a deploy or a new token. Never take the token out of the Worker for it.
* Facts for the assistant are in `knowledge.ts`: update them with the app.

## Landing (`site/`)

* Static pages in `site/public` plus `site/src/worker.ts` (Cloudflare Worker
  `jarvis-site`): `/download/{windows,mac-arm,mac-intel,portable}` redirect to
  the newest GitHub release asset and count downloads per day in D1;
  `/api/waitlist` stores Pro e-mails. `cd site && npm ci && npx wrangler dev`
  (local D1: `npx wrangler d1 migrations apply jarvis-site --local`);
  `cd site && npm ci && npm run typecheck` checks the Worker types (and
  refreshes `site/worker-configuration.d.ts`).
  Before the first deploy: `npx wrangler d1 create jarvis-site`, put the id
  into `site/wrangler.jsonc`, apply migrations with `--remote`.
* Prices and the Paddle client token / price ids live in
  `site/public/config.js`; without them «Получить Pro» opens the waitlist.
* Site texts never use long dashes (—, –) or «--»: the owner's rule.
* Product shots in `site/public/img/ui` are real app screens from the QA
  pages (`/qa/notch-showcase.html?preset=…`, workspace, planner) captured at
  3x with a transparent background; 3D models are Codex renders exported at
  640 px (1100 to 1400 px for the hero, app icon and factory).

## Landing on Vercel (`site/next/`)

* https://jarvis-island-next.vercel.app (project `jarvis-island-next`). No
  dependencies: `node site/next/dev.mjs` previews on port 4173 with the same
  routes as Vercel, `node site/next/build.mjs` writes `dist/` (RU and EN).
  Tests run with the root `npx vitest run`.
* Rebuilt for the owner on 2027-01-01: premium, few colours, no bee (don't
  bring it back). White, black, a pale sky and one blue `#0B57FF`
  (`src/tokens.css`, `docs/DESIGN.md` «Лендинг»). Texts are in `src/copy.js`;
  a test fails on long dashes and on RU/EN keys that differ.
* Never write a version by hand. `lib/releases.mjs` feeds the build,
  `/api/releases` (CDN, 5 min) and `/download/{windows,portable,mac-arm,mac-intel}`:
  GitHub API, then `latest.json`, then `data/releases.json` at build time
  (`node build.mjs --snapshot` refreshes it). A release without its Windows
  installer is skipped until the upload finishes.
* One idea runs through the page: his voice is a line of glass. It writes
  «jarvis» (the dots of j and i are his eyes), straightens into a wave, flows
  into the black island and comes out as the blue cursor, whose blue becomes
  the next section. `art/line.py` is the handwriting, `art/film.py` every
  render (Blender, Cycles; shots and arguments in its head), `art/export.py
  <renders> [<screens>]` writes `src/film/{w,t}` (wide and tall) and
  `src/art`. Render outside the repo and keep the PNGs out of git.
* The owner rejected the first renders for quality (2027-01-01): judge a frame
  at 100 % of his screen (1920 px at 125 %), never on a contact sheet.
  `CROP=x0,x1,y0,y1` renders a part of the frame at full size. What makes them
  good: a real studio to mirror (Poly Haven, CC0, fetched once), clear glass
  over a core that lights itself, small true details.
* `src/desk.js` is the desktop of the phrases (editor, browser, taskbar), all
  text and SVG; `src/marks.js` are the logos of the app.
* `src/film.js` maps scroll to frames (`KEYS`, `LINES`, `WORD`, `LAST` follow
  the timeline in `film.py`), `src/scroll.js` moves the rest. The header is
  the island and opens into real screens of the app (`src/art/ui-*.webp`,
  from `/qa/notch-showcase.html`, 900 px wide at 3x). Without JS or with
  reduced motion (no `html.motion`) the page is static with stills.
* `src/fonts/display.woff2` is Roboto Flex (wdth 151, wght 720, opsz 144) cut
  to Russian and Latin letters and common signs.

## Mentor cards and games

* `mentor/gen.rs` makes 500+ cards by rule at every start (stable `gen-*`
  ids, `INSERT OR IGNORE`): code output puzzles with computed answers, the
  `mind` track (logic, sequences, mental math, clocks, roman numerals) and
  irregular verbs. Add a template, not hand-written answers; the test checks
  every card with `valid_card` and that options are distinct.
* The model writes 12 cards per batch around the last mistakes
  (`generate_for`): in the background every 3 h per track and when the feed
  opens (`mentor_generate`, once in 10 min per track).
* `src/mentor/Puzzles.tsx`: sudoku (4×4/6×6 with the clay icons, 9×9 in
  three levels, unique solution, notes, hints), Schulte table, memory pairs.
  QA: `/qa/reset.html?screen=game&game=sudoku|schulte|memory`.

## Microphone stage (quiet and noisy mics)

* `voice/conditioner.rs`: high-pass 90 Hz → speech-gated AGC (target
  -20 dBFS, -6…+46 dB, by hand up to +30, soft limiter) → RNNoise (`nnnoiseless`, 48 kHz,
  480-sample frames) → 16 kHz. Each `MicChunk` carries `vad` (denoised) and
  `stt` (0.65 denoised mix in «Обычное», all denoised in «Сильное»); use
  `Vad::push_pair`. Utterances are peak-normalised (-3 dBFS, ≤ +24 dB) before
  recognition. Learned gain per device: store key `voice.mic_gains`.
* `vad::Floor` echo guard is relative (floor + 12 dB and the user's speech
  level - 25 dB); never add absolute dB thresholds back.
* `voice/miclab.rs`: `voice_mic_monitor` (keepalive every 2 s) and
  `voice_mic_test`; while a test runs the session ignores audio.
  Settings → Голос → «Микрофон» (`MicCheck.tsx`), QA
  `/qa/workspace-showcase.html?scene=settings-voice&mic=result`.
* A whisper after normal speech: the microphone's gain needs time to follow,
  so the detector hears its own lifted copy (`vad::Lift`, up to +24 dB, off
  while JARVIS sounds through speakers). Before it and the wider gain, Silero passed over whole
  phrases (TinyASR word recall 40 to 60 %, 97 % with both). Measure both ways with
  `cargo test --lib live_whisper -- --ignored --nocapture`
  (`STT=tinyasr|gigaam-v4`) and, through Gemini Live, `live_call_hears`; the
  whisper there is synthetic. A lower Silero threshold made things worse.
* Measuring: `cargo test --lib live_quiet_noisy_speech -- --ignored --nocapture`
  (real models); `JARVIS_VOICE_INPUT_ATTEN_DB=25` makes the debug WAV feeder
  quieter.

## Overlay, teach mode, cards, area

* `overlay.rs`: one click-through `overlay` window, created on demand,
  excluded from capture. Items (`ring`, `arrow`, `caption`, `card`) use
  physical screen pixels; API `overlay::draw(app, items, replace)` /
  `overlay::clear(app)` (never from a sync command on the main thread). On
  Windows don't call `show()/hide()/set_position()` on it: use the main-thread
  helpers. DOM nodes with `data-overlay-interactive` get the mouse (rects go to
  Rust, a ~30 Hz tracker toggles click-through).
* Tools `screen_point`, `screen_clear`, `guide_step` (teach mode: blocks
  ≤ 150 s for the user's click, tool timeout 170 s, never clicks itself).
  Targets: UIA element or coords of the last screenshot
  (`screen::to_screen_rect`). QA `/qa/overlay.html?scene=ring|guide|arrow|card|done`.
* Cards: `src/overlay/cards/*` (`normalize.ts`, `flowLayout.ts`, `math.ts`,
  `CardView`) and `src-tauri/src/cards.rs` must stay in step (both normalise
  idempotently); tools `explain_card`/`explain_clear` in `tools/explain.rs`.
  The tool result omits the card; chat/history rebuild it from the stored
  arguments (`cards::card_json`). QA `/qa/cards.html?bg=dark|light&mode=compact`.
* Area: `area.rs` + `areapick` window (shortcut `Ctrl+Alt+A`), region capture
  in `platform/capture.rs`; the pending area is attached as an image part to
  the next chat or voice request. Circling twice with the cursor while the user
  speaks (`detect_circle`, setting `voice.circleToAsk`) attaches the bbox and
  rings it on the overlay; unused, it is dropped after 30 s. The setting is off
  by default (`Store::migrate_settings` switched it off once on upgrade): one
  loop attached screenshots out of ordinary mouse movement. QA
  `/qa/areapick.html`.

## Skills, connections, repeats, models, welcome, looks

* Skills: `skills/` (`SKILL.md` with front matter in the app data dir), tools
  `skill_save|find|read|delete|install` (install is always confirmed and
  grants nothing), index injected into the prompt, Settings → «Навыки».
* MCP catalog data lives in `src/settings/mcpCatalog.json` (read by Rust via
  `include_str!` in `mcp/catalog.rs`, with RU/EN `aliases`). Chat connects via
  `tools/connect.rs` (`connect_find`, `connect_service`, …); secrets go only
  through the island key prompt (`mcp:secret-prompt` / `mcp_secret_submit`),
  never through the model. QA `/qa/notch-showcase.html?preset=secret`.
* Repeats: `repeat.rs` (`next_after`, `describe_rule`, tested); a repeating
  item moves to its next time as it fires (an unacknowledged alert never stalls
  the series); missed by > 10 min → skipped silently. `reminder_skip` skips one.
* Local models: `ai/probe.rs` (`model_probe`, Ollama `/api/show`+`/api/ps`,
  LM Studio `/api/v0/models`, optional active test). Turn start probes
  local/custom presets with a 3 s cap and caches per session.
* Welcome: `welcome` window, `src/welcome/*`; shown on first start only when
  no persona name, no memories, not done and < 3 dismissals. QA `/qa/welcome.html?step=0..5`.
* Looks: `src/island/skins/*`, setting `appearance.skin`
  (`octopus|fox|whale|mushroom|cactus|moon|amber|pixel|mercury`; removed ids
  fall back to octopus). Mercury draws through `CanvasFace.tsx` (HiDPI sizing,
  idle 24 fps, full rate when busy, redraw-only under reduced motion); the
  others are SVG over a picture or plain SVG. QA
  `/qa/skins.html?skin=<id>&mood=<mood>&emote=<emote>&big=10&grid=0`.
  A new built-in tool must be added to
  `src/store/toolNames.json` and `TOOL_ACTIVITY` in `src/store/emote.ts`
  (`tools::tests` and `emote.test.ts` fail otherwise). QA
  `/qa/notch-showcase.html?preset=skin-<id>` or `?skin=<id>&activity=<kind>`.
* New windows (`areapick`, `overlay`, `welcome`) must be listed in
  `src-tauri/capabilities/default.json`.

## Learning, humour, Home Assistant

* `learn/`: lessons in SQLite `lessons` (kinds `preference`, `humor`,
  `alias`, `hearing`; sources `model` = the `learn` tool, `auto` = a retry
  that worked, `reflect` = the daily review) with an in-memory copy.
  `hearing` lessons rewrite whole words of every transcript in
  `voice/local.rs` (`fixed`) before wake, intent and the model see them.
  Scoped `alias` lessons (`app_launch.query`, `mcp__<server>__*.name`) rewrite
  tool arguments in `Agent::execute_calls`; `infer_alias` learns them when a
  call fails and the same call works with one target argument changed (not
  when the new value is named in the request: «…в зале и на кухне»).
* `learn/habits.rs`: `usage_log` of successful calls that say something about
  the routine (apps, sites, HA intents, volume/brightness), a ±1 h summary in
  the turn context. `learn/reflect.rs`: once in 20 h, idle, ≥ 6 new requests,
  the model reads stored messages and returns JSON lessons/facts (validated
  in `apply`). All of it follows `agent.selfLearning` (`learn::set_enabled`).
* Small talk («спасибо», «привет») is no longer answered from a phrasebook:
  `fast::Fast::SmallTalk(emote)` only plays the face, the model replies.
* Persona: `persona.style` ∈ `STYLES` (witty, sarcastic, playful, warm,
  concise) and `persona.humor` 0–100; `prompt::persona` builds the character,
  manner, humour band and craft; tool `persona_set` changes them by voice.
  `prompt::capability_map` lists every tool family in words (a new built-in
  tool belongs in `FAMILIES`, else it lands in «Другое»).
* `mcp/home.rs`: a server is Home Assistant when it lends `Hass*` or
  `GetLiveContext` (2026 names are namespaced: `intent__HassTurnOn`,
  `homeassistant__GetLiveContext`; use `home::base`). The snapshot comes from
  `GetLiveContext` (YAML parsed by `parse_live_context`), refreshes every
  5 min and 1.5 s after a change, is kept in kv `home.snapshot`; the map goes
  into the system prompt, «Home now» into the turn context. HA marks every
  intent destructive, so `home::risk` decides instead: lights/sockets low,
  locks/alarms/valves/garage doors (and whole rooms that contain them) high.
* QA: `/qa/workspace-showcase.html?scene=settings-memory` (lessons, sample
  data) and `scene=settings-persona` (manners, humour slider).

## Gemini, second brain, backups, brief, loop guard

* Gemini (`ai/gemini.rs`): preset `gemini` on Google's OpenAI-compatible
  endpoint with its own key `JARVIS/gemini-key` (sent only to
  `generativelanguage.googleapis.com`; `resolve_key_for_url` picks it).
  Gemini 3 needs `extra_content.google.thought_signature` echoed back on tool
  calls (`ToolCall::extra`), sends whole calls without `index`, wraps errors in
  an array; the request drops `temperature` and sets `reasoning_effort: low`.
  Live checks: `cargo test --lib gemini -- --ignored --nocapture` (key from
  Credential Manager; `save_gemini_key` stores one from `JARVIS_GEMINI_KEY`).
* Second brain (`brain.rs`, `tools/brain.rs`, setting `brain`): tools
  `brain_search|read|write` are offered only when the folder is set;
  `prompt_block` (rules file + `_context/index.md`, cached by mtime) is
  appended to the system prompt. Writes never go to `_raw/` or hidden
  folders; every path is checked inside the root after resolving links.
* Backups: `provider.fallbacks` (default Jarvis Cloud); `ai::unavailable`
  decides, `turn_loop` switches the client for the rest of the turn when a
  step fails before any output.
* `brief.rs`: first addressed turn of the day (4:00–18:00, kv
  `brief.last_day`) gets today's events and reminders in the turn context;
  `agent.morningBrief`. `agent/loop_guard.rs`: two steps in a row where every
  call repeats with the same result → the next step runs without tools.
* Gemini Live (`voice/gemini_live.rs`, engine `gemini-live`, settings
  `voice.liveModel`/`liveVoice`): one WebSocket, header `x-goog-api-key`,
  JSON in binary frames, `parametersJsonSchema` declarations, quick tools in
  `LIVE_TOOLS`, the rest through `delegate_to_agent` (NON_BLOCKING, answered
  `WHEN_IDLE`). Reconnects on `goAway`/close with the resumption handle; 60 s
  of silence ends the call. With the name on, the local listener stays dormant
  and `hand_off_to_live(seed)` opens the call with the words heard. Every
  request that needs a model goes there, also after the early name cue or as a
  follow-up (`hand_to_live` in `voice/local.rs`); exact commands
  (`answered_here`), a pending screen area and a running turn stay local. Live
  check: `cargo test --lib gemini_live_real -- --ignored --nocapture`.
* The call never sees the screen itself: `delegate_to_agent` does, with the
  user's own words added to the retelling (`with_own_words`). A failed task
  goes back through `failed_task`, or the live model tells the user it «can't
  see the screen». Live check: `cargo test --lib live_call_knows -- --ignored
  --nocapture`. The transcription language comes from `voice.sttLanguage`:
  left to guess, it wrote quiet Russian down as Portuguese.
* Companion (`src/overlay/Companion.tsx`, `marks.ts`): overlay items `mark`
  (hand-drawn circle/underline/box/arrow, `delay` ms) and `bubble`; tool
  `screen_mark`. One rAF loop writes the DOM; the companion
  stays out of the cursor's way and emits `companion:out` so the island hides its eyes. QA
  `/qa/overlay.html?scene=mark|cursor` (the hidden browser pane pauses rAF:
  take screenshots to advance frames).
* Second cursor (`src/overlay/SecondCursor.tsx`, path in `cursorFlight.ts`):
  its own arrow with a label, never the user's mouse. `show_vcursor` waits for the flight (`flight_ms`), typing and
  keys show it at the caret (`caret_point`).
* Exact marks (`screen_text.rs`): `screen_mark` targets by `text` through
  Windows OCR of the user's window (`wic::ocr_words`, a fast pass, then 2x
  for small text; `find_near` matches words in order across wrapped lines,
  tolerating endings and OCR slips) and snaps coordinate guesses onto the UIA
  element or OCR lines under them (`snap`). Live check:
  `UP=1 FIND="текст" cargo test --lib screen_ocr_live -- --ignored --nocapture`.
  Accuracy on the real screen (prints numbers only, 24 of 25 on 2026-12-30):
  `cargo test --lib screen_aim_live -- --ignored --nocapture`.

## Acting, not talking; screen aim

* Commands get the tool call first and two to six words after (`DO_NOT_TALK`
  in `agent/prompt.rs` beats manner and humour; `live_prompt` asks for a silent
  call). Keep Gemini Live's default thinking: with `thinkingLevel: low` it only
  talked and called nothing (measured 2026-12-29).
* Gemini answers picture coordinates as 0..1000 whatever it is told, so
  `tools/screen.rs::aim_for_model` declares its screenshots 1000×1000. Read as
  pixels, every mark and click landed up and to the left.
* A screenshot older than 120 s can't be aimed by. A spoken request about the
  screen (`looks_at_screen`) gets a fresh one up front, so marking takes one
  model step.
* Gemini has no search on its OpenAI endpoint; `web_search`/`web_fetch` go
  through Jarvis Cloud for it (`tools/web.rs`).

## Scripts of steps, consent, finishing

* `tools/act.rs`: tool `computer_do { lines[], window?, capture_id? }` runs a
  short script with no model step in between. Each line is found on the live
  window (UIA, then OCR), checked against consent, done, settled and read
  back; the first line that fails stops the script with the reason and what is
  on screen now. Prefer it over chains of single clicks.
* Live checks (`-- --ignored --nocapture`): `script_names_live` works a window
  of its own through UIA without mouse, keys or focus; `first_step_live` prints
  the first step ChatGPT and Jarvis Cloud take with the real prompt and every
  tool, carrying nothing out. Put new script misfires into the
  `lines_are_read_the_way_models_write_them` test.
* `agent/consent.rs`: in «Полное управление» a risky call needs no question
  when the user's own request asked for that effect (`Grants::from_request`).
  Never build grants from tool output, pages, files or window text. Money,
  terminals and system changes always ask. New risky tools need their effects
  there and a test.
* `agent/finish.rs`: before a turn ends the reply to a command (`is_command`)
  is judged: the last action was not seen to work, work handed back, a refusal,
  a choice left to the user, a bare promise. The same reason counts again only
  after new work, six pushes a turn at most. Several things asked at once get
  one silent check («∅» = all done, the first reply stands). Until judged, a
  reply up to `HELD_REPLY` characters is neither spoken nor shown. One recovery
  try when `loop_guard` trips. Put new excuses of the models into its tests.
  Live: `finishing_live` (made-up tool results; Jarvis Cloud keeps checking
  them and may not reach an answer).
* Passwords and codes: script lines `password "Поле"` / `code "Код"`. The island
  asks the user, `act.rs` puts the text in only if the window and the site are
  still the same, the model and the logs never get it.
* `click X Y` without a `capture_id` is taken only while the last look
  (`control::last_look`, 120 s) was a picture; blind clicks stop the script.
* The whole prompt with every tool must fit 16k tokens
  (`token_estimate_from_real_prompt_and_tools_is_realistic`): shorten, don't
  raise the limit.

## Gestures and shown tasks («смотри, как я делаю»)

* Gestures are lines of `computer_do` (`tools/act.rs`), carried out by
  `platform/input.rs` (`Grip`, `drag_along`, `scroll_by`, touch). Keys and
  buttons left down are released by `control::release_all` however a turn ends.
  `input_sequence` still works but is not offered to the model
  (`tools::offered`): a script does the same.
* Blender gets typed text as real keys (`keys_for` in `input.rs`, class
  `GHOST_WindowClass`). Program guides are `GUIDES` in `agent/prompt.rs`.
* `recipes/`: `live.rs` watches (`platform/handwatch.rs`: low-level hooks that
  only queue events and skip our own input), `record.rs` turns events into steps
  (pure, tested with made-up events), `patch.rs` finds a place by a small
  picture, `phrases.rs` holds the exact voice phrases. `tools/act/replay.rs`
  repeats: by name in the window, then by picture, else stops and hands the rest
  to the model (`recipe_run` with `from`).
* Never store what is typed into password fields and terminals, or what looks
  like a card or a code: such steps are `Act::Secret`, asked for on the island.
  Nothing is recorded without the pill (`src/overlay/RecordingPill.tsx`) on
  screen. A recipe grants nothing: `run_effects` goes through `Grants`, one card
  with the steps when the user's words do not cover them.
* Live, takes the mouse for half a minute, refuses while somebody is at the PC
  or something is full screen:
  `cargo test --lib shown_task_live -- --ignored --nocapture`. QA
  `/qa/overlay.html?scene=recording`,
  `/qa/workspace-showcase.html?scene=settings-skills`.

## Accounts: ChatGPT, Gemini and Claude

* `OpenAiCompatible::complete` dispatches by `base_url`: `ai/chatgpt.rs`
  (`codex://chatgpt`) and `ai/anthropic.rs` (`https://api.anthropic.com/v1`).
* ChatGPT goes through the user's Codex CLI (`codex app-server`), whose own
  shell, browser, plugins and MCP are switched off; it refuses to start when
  they can't be. Jarvis never reads its tokens. Sign-in is shared with the CLI.
  Live checks: `cargo test --lib chatgpt_live -- --ignored --nocapture` and
  `chatgpt_marks_live` (a drawn window, how close it aims).
* Codex refuses the whole conversation over one tool it doesn't like, and
  names starting with `mcp__` are its own: connected services go there as
  `svc__…` and come back (`wire_name`/`own_name`), a tool it still refuses is
  dropped (`drop_refused`). Test new tool kinds with a connected service in
  the list: without one the failure of 2026-12-29 was invisible.
* Gemini by account (`ai/antigravity.rs`, `agy://antigravity`) runs the user's
  own Antigravity CLI unmodified (`agy acp`) with our agent file and our tools
  over a local MCP server. Google forbids using its sign-in anywhere else: never
  read its tokens or call its servers directly. `check()` refuses to start when
  the CLI's own commands are on; background jobs that are not the user's
  conversation stay out (`only_talks`).
* Every session of one `agy` process needs its own tool-server name
  (`server_name`): a second `jarvis` is silently renamed, every call fails and
  Gemini says its tools are off. Live checks: `antigravity_live`,
  `antigravity_two_live`, and `ONLY=gemini|chatgpt|cloud` with
  `first_step_live`.
* Claude is an API key from Claude Console only (`JARVIS/anthropic-key`).
  Anthropic does not allow third-party apps to offer claude.ai sign-in or use
  Pro/Max limits: don't add it.
* UI: `src/settings/Accounts.tsx`, texts in `accountText.ts`; QA
  `/qa/workspace-showcase.html?scene=settings-accounts` (`&account=out`).

## README

The blocks between `<!-- downloads:… -->` and `<!-- news:… -->` in both READMEs
are written by `scripts/update-readme.mjs` (`.github/workflows/readme.yml` runs
it after each release): edit the script, not the blocks.
