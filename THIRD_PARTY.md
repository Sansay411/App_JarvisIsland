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

## opensky (MIT)

Набор команд без нейросети (прокрутка, вкладки, номера на кнопках, «где
кнопка») повторяет идеи [opensky](https://github.com/saadkamal/opensky),
Copyright (c) 2026 Saad Kamal and Opensky contributors, лицензия MIT. Код в
`src-tauri/src/agent/desktop.rs` и `src-tauri/src/tools/quick.rs` написан для
Джарвиса заново.

## Модели

Модели скачиваются отдельно по кнопке в настройках и в установщик не входят:
TinyASR, GigaAM v4 (Сбер), Silero VAD, Supertonic 3. Адреса и контрольные суммы:
`src-tauri/src/voice/models.rs`. У каждой модели своя лицензия автора.

---

**English.** Jarvis source code is MIT. The binaries link TinyASR
(GPL-3.0-or-later, vendored in `src-tauri/vendor/tinyasr`), so the distributed
builds are covered by GPL-3.0-or-later; the complete source of each build is in
this repository under its version tag.
