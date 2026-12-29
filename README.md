<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand-light.svg">
  <img src="assets/brand.svg" width="340" alt="Jarvis">
</picture>

**A voice agent in a small desktop island that does the thing on your computer and checks that it happened.**

Desktop AI Agent · Windows &amp; macOS · v0.14.0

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

<a href="https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.14.0/Jarvis-0.14.0-Setup.exe"><img src="https://img.shields.io/badge/DOWNLOAD_WINDOWS-v0.14.0-FFB23F?style=for-the-badge&logo=github&logoColor=FFB23F&labelColor=181411" alt="Download for Windows"></a>&nbsp;&nbsp;
<a href="https://jarvis-island-next.vercel.app"><img src="https://img.shields.io/badge/LANDING-jarvis--island--next-FFB23F?style=for-the-badge&logo=vercel&logoColor=FFB23F&labelColor=181411" alt="Landing page"></a>&nbsp;&nbsp;
<a href="README.ru.md"><img src="https://img.shields.io/badge/ДОКУМЕНТАЦИЯ-ПО--РУССКИ-3C372C?style=for-the-badge&labelColor=181411" alt="По-русски"></a>

<br><br>

<img src="docs/readme-hero.webp" width="860" alt="Jarvis — the island with amber eyes at the top of a laptop screen">

</div>

<p align="center">
  <a href="#description"><img src="https://img.shields.io/badge/Description-26231C?style=flat-square" alt="Description"></a>&nbsp;
  <a href="#jarvis-core"><img src="https://img.shields.io/badge/Jarvis_Core-FFB23F?style=flat-square&logo=windowsterminal&logoColor=0B0A08" alt="Jarvis Core"></a>&nbsp;
  <a href="#demo"><img src="https://img.shields.io/badge/Demo_%26_Downloads-26231C?style=flat-square" alt="Demo %26 Downloads"></a>&nbsp;
  <a href="#running"><img src="https://img.shields.io/badge/Running-26231C?style=flat-square" alt="Running"></a>&nbsp;
  <a href="#modes-and-extensions"><img src="https://img.shields.io/badge/Modes-26231C?style=flat-square" alt="Modes"></a>&nbsp;
  <a href="#testing"><img src="https://img.shields.io/badge/Testing-26231C?style=flat-square" alt="Testing"></a>&nbsp;
  <a href="#limitations"><img src="https://img.shields.io/badge/Limitations-26231C?style=flat-square" alt="Limitations"></a>&nbsp;
  <a href="#team"><img src="https://img.shields.io/badge/Team_%26_AI-26231C?style=flat-square" alt="Team %26 AI"></a>
</p>

---

## Description

You are writing in one window, the music is too loud and a timer would help. Say «Джарвис, сделай громкость 30% и поставь таймер на 25 минут» and keep your hands where they are. Jarvis lives in a small island at the top edge of the screen: it listens for its name, controls the computer and reads the result back.

Jarvis does **not** report success on trust. The volume is read back after it is set, a launched app is awaited until its window appears, a closed window is checked to be really gone. After every click or keystroke it waits for the screen to settle, sees whether anything changed and takes a fresh look before the next step. High-risk actions always ask first, Autopilot included.

| | |
|---|---|
| **Say the name** | Wake word «Джарвис», on-device recognition with TinyASR or GigaAM v4; no microphone audio leaves the computer |
| **Instant commands** | Scroll, tabs, zoom, windows, dictation, screenshot and volume with no language model |
| **Button numbers** | «Покажи номера», then «нажми семь» clicks the button (Windows) |
| **Acts and verifies** | UI Automation, screen reading, mouse and keyboard with read-back after each step |
| **Risk-aware** | Confirmation for risky actions, local audit log, **Esc** stops it |
| **Your model** | Free through Jarvis Cloud, your own API key, or fully local with Ollama / LM Studio |

| Entry point | What it is |
|---|---|
| Island | Top edge of the screen: overview, shelf, command bar, voice, reminders |
| `Ctrl+Alt+J` | Chat workspace with history, search and task plan |
| `Ctrl+Alt+K` | Voice mode (Windows) |
| Planner | Day / 4 days / week / month calendar |
| Telegram | Your own bot for the day plan, reminders and requests |

The island has two tabs, **Обзор** and **Полка**; sound settings open from the headset chip. Drop a file on the island to see what can be done with it.

## Jarvis Core

```mermaid
flowchart LR
  User["You (voice or text)"]
  Mic["On-device speech<br/>Silero VAD + TinyASR / GigaAM v4"]
  Fast["Instant commands<br/>no language model"]
  Agent["Rust agent loop<br/>tools + risk policy"]
  LLM["Model: Jarvis Cloud, your key<br/>or local Ollama / LM Studio"]
  OS["Windows / macOS<br/>UI Automation, audio, windows, input"]
  MCP["MCP servers"]

  User --> Mic --> Fast
  Fast -->|"exact phrase"| OS
  Fast -->|"anything longer"| Agent
  Agent <-->|"request / tool calls"| LLM
  Agent -->|"confirmed actions"| OS
  Agent --> MCP
  OS -->|"read back, screenshot"| Agent
```

1. **Listen.** Microphone audio goes through a high-pass filter, gain control and RNNoise, then the [Silero VAD](src-tauri/src/voice/vad.rs) and a speech recogniser that runs on your computer: [TinyASR or GigaAM v4](src-tauri/src/voice/stt.rs). Jarvis answers to its name; [intent rules](src-tauri/src/voice/intent.rs) drop the song, the game and the conversation at home.
2. **Answer instantly.** Exact phrases such as «прокрути вниз», «новая вкладка», «пауза» or «покажи номера» are [mapped straight to tools](src-tauri/src/agent/desktop.rs) with no model. Numbers, mouse and keyboard work on Windows.
3. **Think.** Everything longer goes to the [agent loop](src-tauri/src/agent/mod.rs): context (time, active window, memory), a model with tools, a risk check on the arguments, confirmation when needed, execution with a timeout and cancel.
4. **Act and verify.** While Jarvis moves the mouse or types, the screen edge glows and **Esc** stops it. It reads on-screen text with click coordinates, waits for the screen to settle and looks again.
5. **Speak.** The reply streams into speech: online voices (Дмитрий, Светлана) or Supertonic 3 on the computer. Start talking and it stops.

| Risk | What happens |
|---|---|
| Low | Runs at once |
| Moderate | Asks once per tool in a conversation; Autopilot (off by default) skips the question |
| High | Always asks, Autopilot included |

Moderate and high actions are written to a local audit log.

> **Privacy boundary.** The project has no accounts, telemetry or analytics. Speech is recognised on your computer and microphone audio is not sent anywhere, except in the optional Gemini Live mode. Without your own key, requests go through Jarvis Cloud (a Cloudflare Worker in [`cloud/`](cloud/)) to DeepSeek; it stores only daily counters. The request text, window titles and, when the task needs it, a screenshot reach the model provider. Online voices send the reply text to Microsoft. API keys stay in Windows Credential Manager or the macOS keychain. The full table is in [PRIVACY.md](PRIVACY.md).

## Demo

- **Landing:** <https://jarvis-island-next.vercel.app> with three commands to try in the browser. It is a preview and still describes 0.12.0.
- **Application:** download below or build per [Running](#running).
- **Recording:** an earlier interface; the current island has two tabs.

<div align="center">
  <img src="docs/media/demo.webp" width="860" alt="Jarvis: island, chat, file actions">
</div>

**Release v0.14.0** (SHA-256 as published by GitHub for each asset):

| # | Build | Platform | Size | File |
|---:|---|---|---:|---|
| 1 | Windows installer | Windows 10/11 x64 | 17.5 MB | <a href="https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.14.0/Jarvis-0.14.0-Setup.exe"><img src="https://img.shields.io/badge/download-Jarvis--0.14.0--Setup.exe-FFB23F?style=flat-square&logo=github&logoColor=FFB23F&labelColor=181411" alt="Jarvis-0.14.0-Setup.exe"></a> |
| 2 | Windows portable | Windows x64 + WebView2 | 49.8 MB | <a href="https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.14.0/jarvis-portable.exe"><img src="https://img.shields.io/badge/download-jarvis--portable.exe-FFB23F?style=flat-square&logo=github&logoColor=FFB23F&labelColor=181411" alt="jarvis-portable.exe"></a> |
| 3 | macOS DMG | Apple Silicon | 22.7 MB | <a href="https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.14.0/Jarvis_0.14.0_aarch64.dmg"><img src="https://img.shields.io/badge/download-Jarvis__0.14.0__aarch64.dmg-FFB23F?style=flat-square&logo=github&logoColor=FFB23F&labelColor=181411" alt="Jarvis_0.14.0_aarch64.dmg"></a> |
| 4 | macOS DMG | Intel | 24.1 MB | <a href="https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.14.0/Jarvis_0.14.0_x64.dmg"><img src="https://img.shields.io/badge/download-Jarvis__0.14.0__x64.dmg-FFB23F?style=flat-square&logo=github&logoColor=FFB23F&labelColor=181411" alt="Jarvis_0.14.0_x64.dmg"></a> |

Full SHA-256:
- `adeaacf6f5076d879f0d8c488814cbd776e4001ac47ac2153e0ad6cfcedfd98e` — `Jarvis-0.14.0-Setup.exe`
- `72bd59bdb3c1703e368f7992f4173dd7419312246ff0e53129072e85c7118759` — `jarvis-portable.exe`
- `e5a589d7ab340b9a1ce045c5111d5d17433f977113c51c323f1f93c2bfb81ea1` — `Jarvis_0.14.0_aarch64.dmg`
- `40b6258073a84cf6507d1d71bdcb1bd1035c7894d2b7f186845175f65b2bde8f` — `Jarvis_0.14.0_x64.dmg`

<sub>Check provenance of any downloaded file with <code>gh attestation verify FILE --owner Sansay411</code>.</sub>

## Installation

Download the installer and run it. It is **not yet publisher-signed**, so SmartScreen may warn you: take it only from the official release and compare the hash. Attestation is not the same thing as a publisher signature.

To build from source on Windows you need Rust (MSVC), Visual Studio Build Tools with C++ and the Windows SDK, Node.js 22 and WebView2.

```sh
npm ci
```

Speech models are not bundled: **Настройки → Голос** downloads them from GitHub releases and checks size and SHA-256.

## Running

```sh
npm run tauri dev
```

1. Say **«Джарвис»** and the request, or press `Ctrl+Alt+K` for voice mode (Windows).
2. Press `Ctrl+Alt+J` for chat, `Ctrl+Alt+A` to ask about an area of the screen, `Ctrl+Alt+V` for clipboard history.
3. Without a key Jarvis uses **Jarvis Cloud** with daily limits. In **Настройки** you can add your own key (DeepSeek, Google Gemini, Qwen, OpenAI, OpenRouter or any OpenAI-compatible address).

**Fully local.** Install Ollama, pick the offline profile and download the voice pack in the settings. After the one-time download, requests stay on the computer. Fresh web search is not available in this mode.

**Installer build.** `npm run tauri build` produces the NSIS package in `src-tauri/target/release/bundle/nsis`; update packages need the signing key described in [AGENTS.md](AGENTS.md#release). Log file: `%LOCALAPPDATA%\dev.jarvis.desktop\logs\jarvis.log`. Remove keys, names and personal paths before sharing it.

### Modes and extensions

**Planner.** Day, four days, week and month, reminders on the island, optional two-way sync with Google Calendar through your own OAuth client, and «plan my day» from your own wishes.

**Telegram.** Connect your own bot: one bound chat gets the day plan, reminders and answers, and can send requests.

**Connections and skills.** A one-click [MCP catalog](src/settings/mcpCatalog.json) with pinned versions, Home Assistant, and skills described in `SKILL.md` files.

**Memory and character.** Jarvis remembers what you told it, learns from retries that worked (can be turned off), and its manner and humour are set in the settings or by voice.

## Testing

```sh
cd src-tauri && cargo test --lib   # 582 passed, 22 ignored (live checks)
npx vitest run                     # 390 passed
npx tsc --noEmit
```

The default suites use fixtures and recorded phrases: voice intent, instant commands, risk rules, the planner, sync reconciliation and UI logic. The ignored tests need real models, a microphone, a key or a free mouse.

**Visual acceptance without the native app:** `npx vite --port 1420`, then open `/qa/notch-showcase.html` (every island state), `/qa/workspace-showcase.html` or `/qa/planner.html`. A passing fixture test is not a check on a real computer.

## Limitations

- The interface and the examples are in Russian. TinyASR understands Russian, English and Ukrainian; chat languages depend on the model.
- Windows is the main platform. On macOS the island and screen tools work, while instant mouse and keyboard commands and button numbers are Windows only.
- The Windows installer is not publisher-signed yet.
- Without a network, simple commands, timers and local recognition work; conversation needs a local model, web search needs the internet.
- Jarvis Cloud has per-device daily limits and a daily budget for the whole service; when it is exhausted, wait or add your own key.
- Speech recognition can mishear, and a model can pick a wrong step. Read the confirmation before approving it.
- The landing page lags behind the release (see [Demo](#demo)).
- Ready builds include TinyASR and are distributed under GPL-3.0-or-later.

## Team

**Артём (Sansay)** defined the product, its requirements and visual direction, and reviewed the interface through successive iterations.

**AI disclosure.** AI assistants wrote substantial parts of the code, tests, visual assets and documentation: Claude (Anthropic; see the `Co-Authored-By` trailers), Devin (Cognition), Google Stitch and OpenAI Codex (including the 3D icons and the hero image of this README). Automated tests are not an external security audit.

**Third-party code and models.** [TinyASR](https://github.com/dkaraush/tinyasr) (GPL-3.0-or-later) is vendored in `src-tauri/vendor/tinyasr`. The instant command set follows the ideas of [opensky](https://github.com/saadkamal/opensky) (MIT). GigaAM v4, Silero VAD and Supertonic 3 are downloaded separately under their authors' licences. Details: [THIRD_PARTY.md](THIRD_PARTY.md).

**Development history.** First commit on 21 October 2026, `v0.1.0` on 29 October, `v0.14.0` on 29 December. Release by release: [CHANGELOG.md](CHANGELOG.md).

[Architecture](docs/ARCHITECTURE.md) · [Design](docs/DESIGN.md) · [Voice pipeline](docs/VOICE-PERFORMANCE.md) · [Changelog](CHANGELOG.md) · [Report a bug](https://github.com/Sansay411/App_JarvisIsland/issues/new)

## Code signing policy

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

* Signed are only Windows builds made by this repository's [release workflow](.github/workflows/release.yml) on GitHub-hosted runners from a version tag. Every release is approved by hand.
* Build provenance attestations (SLSA) are generated for every release asset by [release.yml](.github/workflows/release.yml). Verify any downloaded file with `gh attestation verify FILE --owner Sansay411`.
* Committers and reviewers: [Sansay411](https://github.com/Sansay411)
* Approvers: [Sansay411](https://github.com/Sansay411)
* Privacy policy: [PRIVACY.md](PRIVACY.md). This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

<div align="center">
  <br>
  <sub>MIT License (builds: GPL-3.0-or-later) · Jarvis v0.14.0</sub>
</div>
