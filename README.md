<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand-light.svg">
  <img src="assets/brand.svg" width="340" alt="Jarvis">
</picture>

**A voice agent in a small desktop island that does the thing on your computer and checks that it happened.**

Desktop AI Agent · Windows &amp; macOS

<p>
  <a href="https://github.com/Sansay411/App_JarvisIsland/releases/latest"><img src="https://img.shields.io/github/v/release/Sansay411/App_JarvisIsland?style=flat-square&color=FFB23F&labelColor=181411&logo=github&logoColor=FFB23F" alt="Latest release"></a>
  <a href="https://github.com/Sansay411/App_JarvisIsland/releases"><img src="https://img.shields.io/github/downloads/Sansay411/App_JarvisIsland/total?style=flat-square&color=FFB23F&labelColor=181411" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/Windows-10_%7C_11_x64-FFB23F?style=flat-square&labelColor=181411" alt="Windows 10 and 11 x64">
  <a href="https://github.com/Sansay411/App_JarvisIsland/actions/workflows/ci.yml"><img src="https://github.com/Sansay411/App_JarvisIsland/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <img src="https://img.shields.io/badge/telemetry-0-FFB23F?style=flat-square&labelColor=181411" alt="0 telemetry">
  <img src="https://img.shields.io/badge/license-MIT-3C372C?style=flat-square&labelColor=181411" alt="MIT license">
</p>

<a href="https://github.com/Sansay411/App_JarvisIsland/releases/latest"><img src="https://img.shields.io/badge/DOWNLOAD_WINDOWS-LATEST-FFB23F?style=for-the-badge&logo=github&logoColor=FFB23F&labelColor=181411" alt="Download for Windows"></a>&nbsp;&nbsp;
<a href="https://jarvis-island-next.vercel.app"><img src="https://img.shields.io/badge/LANDING-jarvis--island--next-FFB23F?style=for-the-badge&logo=vercel&logoColor=FFB23F&labelColor=181411" alt="Landing page"></a>&nbsp;&nbsp;
<a href="https://t.me/desk_voice"><img src="https://img.shields.io/badge/TELEGRAM-CHANNEL-FFB23F?style=for-the-badge&logo=telegram&logoColor=FFB23F&labelColor=181411" alt="Telegram"></a>&nbsp;&nbsp;
<a href="README.ru.md"><img src="https://img.shields.io/badge/ДОКУМЕНТАЦИЯ-ПО--РУССКИ-3C372C?style=for-the-badge&labelColor=181411" alt="По-русски"></a>

<br><br>

<img src="docs/readme-hero.webp" width="860" alt="Jarvis — the island with amber eyes at the top of a laptop screen">

</div>

<p align="center">
  <a href="#what-it-does"><b>What it does</b></a> · <a href="#download"><b>Download</b></a> · <a href="#how-it-works"><b>How it works</b></a> · <a href="#privacy"><b>Privacy</b></a> · <a href="#development"><b>Development</b></a>
</p>

## What it does

Say **«Джарвис»** and what you need. Jarvis does it in the window you are working in, then checks that it really happened.

<table>
<tr>
<td width="33%" valign="top">

**🎙 Listens for its name**<br>
Speech is recognised on your computer.

</td>
<td width="33%" valign="top">

**⚡ Answers at once**<br>
Volume, scrolling, tabs, windows and screenshots need no language model.

</td>
<td width="33%" valign="top">

**🖱 Controls the computer**<br>
Finds buttons, clicks, types and looks again after every step.

</td>
</tr>
<tr>
<td width="33%" valign="top">

**📅 Plans the day**<br>
Calendar, reminders, timers and Google Calendar sync.

</td>
<td width="33%" valign="top">

**🔌 Connects services**<br>
MCP servers, Home Assistant, Telegram bot and your own skills.

</td>
<td width="33%" valign="top">

**🧠 Any model**<br>
Your own ChatGPT or Gemini account, your own API key, fully local with Ollama, or Jarvis Cloud by subscription.

</td>
</tr>
</table>

<div align="center">

<img src="docs/screens/voice.webp" width="600" alt="Voice"><br><sub>Voice</sub><br><br>
<img src="docs/screens/files.webp" width="600" alt="Drop a file on the island"><br><sub>Drop a file on the island</sub><br><br>
<img src="docs/screens/event.webp" width="600" alt="Calendar reminder"><br><sub>Calendar reminder</sub><br><br>

</div>

<table>
<tr>
<td width="50%" align="center" valign="top"><img src="docs/screens/chat.webp" width="400" alt="Multi-step task with a plan"><br><sub>Multi-step task with a plan</sub></td>
<td width="50%" align="center" valign="top"><img src="docs/screens/confirm.webp" width="400" alt="Risky actions ask first"><br><sub>Risky actions ask first</sub></td>
</tr>
</table>

## Download

<!-- downloads:start -->
Latest release: **v0.15.1**, 31 December 2026

| Platform | Download | Size |
|---|---|---|
| Windows 10/11, installer | [Jarvis-0.15.1-Setup.exe](https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.15.1/Jarvis-0.15.1-Setup.exe) | 21.4 MB |
| Windows, portable | [jarvis-portable.exe](https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.15.1/jarvis-portable.exe) | 63.6 MB |
| macOS, Apple Silicon | [Jarvis_0.15.1_aarch64.dmg](https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.15.1/Jarvis_0.15.1_aarch64.dmg) | 28.0 MB |
| macOS, Intel | [Jarvis_0.15.1_x64.dmg](https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.15.1/Jarvis_0.15.1_x64.dmg) | 29.7 MB |

[Checksums](https://github.com/Sansay411/App_JarvisIsland/releases/download/v0.15.1/SHA256SUMS.txt) · [All releases](https://github.com/Sansay411/App_JarvisIsland/releases)
<!-- downloads:end -->

The Windows installer is not publisher-signed yet, so SmartScreen may warn you. Take it only from this repository.

**Then:** install, say «Джарвис» (or press `Ctrl+Alt+K` on Windows), and open chat with `Ctrl+Alt+J`. No key or account is needed to start.

## What's new

<!-- news:start -->
**v0.15.1** · 31 December 2026 · [Full notes](https://github.com/Sansay411/App_JarvisIsland/releases/tag/v0.15.1)

<details>
<summary>Earlier releases</summary>

- [**v0.15.0**](https://github.com/Sansay411/App_JarvisIsland/releases/tag/v0.15.0), 31 December 2026
- [**v0.14.0**](https://github.com/Sansay411/App_JarvisIsland/releases/tag/v0.14.0), 29 December 2026
- [**v0.13.0**](https://github.com/Sansay411/App_JarvisIsland/releases/tag/v0.13.0), 28 December 2026
- [**v0.12.0**](https://github.com/Sansay411/App_JarvisIsland/releases/tag/v0.12.0), 8 December 2026
- [**v0.11.2**](https://github.com/Sansay411/App_JarvisIsland/releases/tag/v0.11.2), 6 December 2026

</details>
<!-- news:end -->

## How it works

```mermaid
flowchart LR
  A["🎙 You"] --> B["Speech recognition<br/>on your computer"]
  B --> C{"Exact command?"}
  C -->|yes| E["⚡ Action"]
  C -->|no| D["🧠 Model + tools"]
  D --> E
  E --> F["✅ Check the result"]
```

## Privacy

- No accounts, telemetry or analytics.
- Microphone audio stays on the computer, except in the optional Gemini Live mode.
- With a Jarvis Cloud subscription, requests go through it to DeepSeek; it stores only daily counters and until when the access code is paid.
- Risky actions always ask first, and **Esc** stops Jarvis while it controls the mouse.

The full list of what is sent and where: [PRIVACY.md](PRIVACY.md).

## Development

Tauri 2, Rust, React and TypeScript. Windows needs Rust (MSVC), Visual Studio Build Tools, Node.js 22 and WebView2.

```sh
npm ci
npm run tauri dev
```

```sh
npx tsc --noEmit && npx vitest run
cd src-tauri && cargo test --lib
```

[Architecture](docs/ARCHITECTURE.md) · [Design](docs/DESIGN.md) · [Voice pipeline](docs/VOICE-PERFORMANCE.md) · [Changelog](CHANGELOG.md) · [Report a bug](https://github.com/Sansay411/App_JarvisIsland/issues/new)

<details>
<summary><b>Limitations</b></summary>

- The interface and voice commands are in Russian.
- Windows is the main platform; instant mouse and keyboard commands are Windows only.
- Conversation without a network needs a local model.
- Jarvis Cloud is paid (Telegram Stars, in @desk_voice_bot) and has daily limits. Web search with most other models goes through it too.
- Speech recognition can mishear and a model can pick a wrong step: read the confirmation.

</details>

## Community

* News and releases (in Russian): [@desk_voice](https://t.me/desk_voice)
* Bot: [@desk_voice_bot](https://t.me/desk_voice_bot)

## Code signing policy

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

* Signed are only Windows builds made by this repository's [release workflow](.github/workflows/release.yml) on GitHub-hosted runners from a version tag. Every release is approved by hand.
* Build provenance attestations (SLSA) are generated for every release asset. Verify any downloaded file with `gh attestation verify FILE --owner Sansay411`.
* Committers and reviewers: [Sansay411](https://github.com/Sansay411). Approvers: [Sansay411](https://github.com/Sansay411).
* Privacy policy: [PRIVACY.md](PRIVACY.md). This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

## Authors and license

**Артём (Sansay)**: product and design. Much of the code, visuals and docs was written with AI assistants (Claude, Devin, Google Stitch, OpenAI Codex).

Source code: [MIT](LICENSE). Ready builds include TinyASR and are distributed under GPL-3.0-or-later, see [THIRD_PARTY.md](THIRD_PARTY.md).
