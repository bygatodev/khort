<p align="center"><img src="assets/logo.svg" width="112" alt=""></p>
<h1 align="center">khort</h1>
<p align="center">Send files, text and the clipboard between Windows PCs. No cloud, no account.<br><a href="README.uk.md">Українською</a></p>
<p align="center"><a href="https://github.com/bygatodev/khort/releases/latest/download/khort-setup.exe"><img src="docs/download.png" width="380" alt="Download khort for Windows"></a><br><a href="https://github.com/bygatodev/khort/releases">What's new and all versions</a></p>

![khort with devices on the network](docs/devices.png)

| Compare the code once | Choose what to accept | Everything in a small window |
| --- | --- | --- |
| ![](docs/code.png) | ![](docs/request.png) | ![](docs/small.png) |

*Khort* (хорт) is Ukrainian for a greyhound: small, light and fast.

The interface is in English and Ukrainian. It follows the Windows language and can be switched in settings.

## What it does

- Sends files, whole folders, text and the clipboard straight from one PC to another
- Finds other PCs by itself and picks the fastest route: cable, Wi-Fi, VPN or Bluetooth
- Connects PCs that are not on the same network: over Bluetooth, or over its own Wi-Fi if there is no Bluetooth
- Continues an interrupted transfer from where it stopped, checks every file
- Queues files for a PC that is off and can wake it up
- Lets you choose which files to accept, where to save them and who to trust
- Sends to several devices or a whole group at once
- Works from the Explorer context menu, with drag and drop and with keyboard shortcuts
- Exchanges files with phones through LocalSend (off by default)
- Finds new versions and updates with one button, or by itself if you allow it

Tested on two real PCs over Wi-Fi. Direct connection without a shared network is new: if it does not work with your adapter, please [open an issue](https://github.com/bygatodev/khort/issues).

## Install

Download `khort-setup.exe` from the [latest release](https://github.com/bygatodev/khort/releases/latest) and run it. Administrator rights are not needed; Windows asks for them once if you let the installer open the firewall. Windows 10 and 11, 64-bit.

There is also a portable version: unpack the zip and run `khort.exe`.

The program is not signed yet, so Windows SmartScreen may show a warning. If you would rather not trust a ready-made file, build it from source as described below.

## Security and privacy

- Everything between PCs is encrypted with TLS 1.3, and each PC is recognised by its own key
- Before the first transfer to a new device you can compare a six-digit code on both screens. This rules out someone in the middle
- New devices always ask for permission. After three refusals in a row a stranger is ignored for five minutes
- The key, trusted devices, history and queue are encrypted for your Windows account (the portable version keeps them unencrypted next to the program)
- Clipboard contents are never written to disk
- No servers, no telemetry. The only connection to the internet is a daily check for a new version on GitHub, which can be turned off
- An update installs only if it is signed with the author's key, which is not kept on GitHub

LocalSend uses its own protocol, where devices are not verified with a code. Turn it on only on a network you trust.

Found a hole? See [SECURITY.md](SECURITY.md).

## Build

On Linux (Ubuntu, Debian or WSL) you need Rust (rustup.rs) and mingw-w64:

    rustup target add x86_64-pc-windows-gnu
    sudo apt install gcc-mingw-w64-x86-64
    bash build.sh

The result is in `out`: `khort.exe` and `khort-setup.exe`.

Tests, and a second "PC" to try things with on one computer:

    cargo test --release --workspace
    cargo run --release -p khort-core --example peer -- /tmp/peer "Home PC"

## Code

| Folder | What is inside |
| --- | --- |
| `app` | The program: interface, Windows integration, updates |
| `crates/khort-core` | Discovery, pairing, encryption, transfers, queue |
| `crates/setup` | Installer |
| `crates/key` | The author's tool that signs updates |
| `assets/news.txt` | What's new: shown in the program, in the update and in the release |
| `tools` | Third-party licences, release files |
| `vendor/eframe` | eframe with [two small changes](vendor/eframe/CHANGES.md) |

All interface text lives in `app/src/words.rs`; a test checks that nothing is left untranslated. Steps for a new version are in [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

Copyright 2026 gato. Licensed under the [Apache License 2.0](LICENSE). If you redistribute khort or a modified version, keep the attribution in [NOTICE](NOTICE). Third-party licences are in [LICENSES.txt](LICENSES.txt).
