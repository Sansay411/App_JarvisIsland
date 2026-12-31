# Сторонний код и модели

Исходный код Джарвиса распространяется по лицензии [MIT](LICENSE).

## TinyASR (GPL-3.0-or-later)

Распознавание речи TinyASR (<https://github.com/dkaraush/tinyasr>) вкомпилировано
в приложение. Его исходники лежат в `src-tauri/vendor/tinyasr` (коммит
`39021c5372df3d311c9968583c60331e03ab097b`), текст лицензии:
[`src-tauri/vendor/tinyasr/LICENSE`](src-tauri/vendor/tinyasr/LICENSE).

Поэтому **готовые сборки** (установщик, portable, DMG) распространяются на
условиях GPL-3.0-or-later. Полный исходный код каждой сборки находится в этом
репозитории под тегом её версии. Код самого Джарвиса по-прежнему можно брать по
MIT, если не включать в сборку TinyASR.

## Pokka (Apache-2.0)

Голос без интернета. Движок [Pokka](https://github.com/bgub/pokka) вкомпилирован
в приложение: `src-tauri/vendor/pokka-core` (коммит
`2a3e42b859165804536a8299b20c634f89fbf79a`, без частей для видеокарт), текст
лицензии: [`src-tauri/vendor/pokka-core/LICENSE`](src-tauri/vendor/pokka-core/LICENSE).
Модель Pokka Mini скачивается отдельно, тоже под Apache-2.0. Оба русских голоса
сделаны из записей FLEURS-R (CC BY 4.0), словари ударений и произношения взяты из
ruaccent (MIT) и misaki (Apache-2.0). Подробности лежат рядом с моделью:
`voices/ATTRIBUTION.md` и `assets/LICENSES.md`.

## opensky (MIT)

Набор команд без нейросети (прокрутка, вкладки, номера на кнопках, «где
кнопка») повторяет идеи [opensky](https://github.com/saadkamal/opensky),
Copyright (c) 2026 Saad Kamal and Opensky contributors, лицензия MIT. Код в
`src-tauri/src/agent/desktop.rs` и `src-tauri/src/tools/quick.rs` написан для
Джарвиса заново.

## freefall (MIT)

Работа сериями шагов с проверкой после каждого (`computer_do`) и подключение
подписки ChatGPT через Codex `app-server` сделаны по идеям
[freefall](https://github.com/walidboulanouar/freefall), лицензия MIT. Код в
`src-tauri/src/tools/act.rs`, `src-tauri/src/agent/finish.rs` и
`src-tauri/src/ai/chatgpt.rs` написан для Джарвиса заново.

## Логотипы сервисов (MIT)

Контуры логотипов в `src/ui/BrandMark.tsx` и часть знаков в
`src/ui/ServiceMark.tsx` взяты из набора
[lobehub/icons](https://github.com/lobehub/lobe-icons)
(`@lobehub/icons-static-svg` 1.107.0, лицензия MIT, Copyright (c) LobeHub).
Остальные знаки в `ServiceMark.tsx` взяты из
[simple-icons](https://github.com/simple-icons/simple-icons) 13.0.0 (CC0 1.0).
Сами знаки принадлежат их владельцам и показывают только, к какому сервису
относится блок настроек.

## Модели

Модели скачиваются отдельно по кнопке в настройках и в установщик не входят:
TinyASR, GigaAM v4 (Сбер), Silero VAD, Pokka Mini, Supertonic 3. Адреса и контрольные суммы:
`src-tauri/src/voice/models.rs`. У каждой модели своя лицензия автора.

---

**English.** Jarvis source code is MIT. The binaries link TinyASR
(GPL-3.0-or-later, vendored in `src-tauri/vendor/tinyasr`), so the distributed
builds are covered by GPL-3.0-or-later; the complete source of each build is in
this repository under its version tag.
