<p align="center"><img src="assets/logo.svg" width="128" alt=""></p>
<h1 align="center">khort</h1>
<p align="center">Send files, text and messages between Windows, Linux and Android. No cloud, no account.<br><a href="README.uk.md">Українською</a></p>
<p align="center"><a href="https://github.com/bygatodev/khort/releases/latest/download/khort-setup.exe"><img src="docs/download.png" width="380" alt="Download khort for Windows"></a><br><a href="https://github.com/bygatodev/khort/releases/latest/download/khort-portable.zip"><img src="docs/get-portable.png" width="380" alt="Download the portable version"></a> <a href="https://github.com/bygatodev/khort/releases/latest/download/khort-android.apk"><img src="docs/get-android.png" width="380" alt="Download khort for Android"></a><br><a href="https://github.com/bygatodev/khort/releases/latest/download/khort_amd64.deb"><img src="docs/get-deb.png" width="380" alt="Download khort for Ubuntu, Debian and Mint"></a> <a href="https://github.com/bygatodev/khort/releases/latest/download/khort-x86_64.AppImage"><img src="docs/get-linux.png" width="380" alt="Download khort for other Linux systems"></a></p>
<p align="center"><a href="#install">How to install</a> · <a href="https://github.com/bygatodev/khort/releases">What's new and all versions</a></p>

![khort with devices on the network](docs/devices.png)

| **Compare the code once, then PCs connect by themselves** | **Choose which files to accept** |
| --- | --- |
| ![](docs/code.png) | ![](docs/request.png) |
| **See the speed, the route and the time left** | **A small window next to the clock, and chat** |
| ![](docs/progress.png) | ![](docs/small.png) |

*Khort* (хорт, a rough "h" as in Scottish "loch") is Ukrainian for a greyhound: small, light and fast.

The interface is in English and Ukrainian. It follows the Windows language and can be switched in settings.

## What it does

- Sends files, whole folders, text and the clipboard straight from one device to another
- Finds other PCs by itself and picks the fastest route: cable, Wi-Fi, VPN or Bluetooth
- Connects PCs that are not on the same network: over Bluetooth, or over its own Wi-Fi if there is no Bluetooth
- Continues an interrupted transfer from where it stopped, checks every file
- Queues files for a PC that is off and can wake it up
- Lets you choose which files to accept, where to save them and who to trust
- Sends to several devices or a whole group at once
- Works from the Explorer context menu, with drag and drop and with keyboard shortcuts
- Gives and takes files through a browser with a QR code when the other device has no khort (this way is not encrypted)
- Sends new files from a chosen folder by itself
- “Shoot for PC”: photos and videos from the phone's camera appear on the computer at once
- In the chat you can reply to a message and edit or delete your own for both
- Both the sender and the receiver can pause a transfer
- Sends a screenshot from the clipboard, also into the chat with Ctrl+V
- Explains what is in the way when devices do not see each other
- Exchanges files through LocalSend (off by default)
- Chats with trusted devices in a separate window; a message to a device that is off waits for it
- Finds new versions and updates with one button; on Windows also by itself if you allow it, and you can go back to the previous version

Tested on two real PCs over Wi-Fi. Direct connection without a shared network is new: if it does not work with your adapter, please [open an issue](https://github.com/bygatodev/khort/issues).

## Install

All files are in the [latest release](https://github.com/bygatodev/khort/releases/latest). Windows 10 and 11, Android 8 and newer, Linux with glibc 2.31 and newer (Ubuntu 20.04, Debian 11).

| Version | File | How |
| --- | --- | --- |
| Installer | [khort-setup.exe](https://github.com/bygatodev/khort/releases/latest/download/khort-setup.exe) | Run it. Administrator rights are not needed; Windows asks for them once if you let the installer open the firewall |
| Portable | [khort-portable.zip](https://github.com/bygatodev/khort/releases/latest/download/khort-portable.zip) | Unpack and run `khort.exe`. Settings stay in the same folder |
| Android | [khort-android.apk](https://github.com/bygatodev/khort/releases/latest/download/khort-android.apk) | Open it on the phone and allow the installation |
| Ubuntu, Debian, Mint | [khort_amd64.deb](https://github.com/bygatodev/khort/releases/latest/download/khort_amd64.deb) or [khort_arm64.deb](https://github.com/bygatodev/khort/releases/latest/download/khort_arm64.deb) | `sudo apt install ./khort_amd64.deb` |
| Any Linux | [khort-x86_64.AppImage](https://github.com/bygatodev/khort/releases/latest/download/khort-x86_64.AppImage) or [khort-aarch64.AppImage](https://github.com/bygatodev/khort/releases/latest/download/khort-aarch64.AppImage) | Make it executable and run |
| Any Linux, no AppImage | [khort-linux-x86_64.tar.gz](https://github.com/bygatodev/khort/releases/latest/download/khort-linux-x86_64.tar.gz) or [khort-linux-aarch64.tar.gz](https://github.com/bygatodev/khort/releases/latest/download/khort-linux-aarch64.tar.gz) | Unpack and run `./install.sh` |

Install khort on both devices. On the first transfer compare the code on the two screens, and that is all the setup there is.

The program is not signed with a paid certificate yet, so SmartScreen may show a warning. If you would rather not trust a ready-made file, build it from source as described below.

## Controls

| Action | How |
| --- | --- |
| Send files | Drop them on a device, or right-click them in Explorer |
| Send what is selected in Explorer | Ctrl+Alt+S |
| Send the clipboard from any program | Ctrl+Alt+V |
| Open khort | Ctrl+Alt+K |
| Send copied files or text from the khort window | Ctrl+V |
| Trust, rename, group, wake up | The ••• button next to a device |

The three global shortcuts can be changed or removed in settings.

## Updates

Once a day the program asks GitHub whether there is a new version. This is its only connection to the internet: nothing about you, your files or your devices is sent. You can turn the check off in settings, or let khort install updates by itself while its window is hidden (Windows, AppImage and the per-user Linux install). On Android and for `.deb` the system asks you first. A downloaded file is installed only if it is signed with the author's key, which is not kept on GitHub.

## Security

- Everything between PCs is encrypted with TLS 1.3, and each PC is recognised by its own key
- Before the first transfer to a new device you can compare a six-digit code on both screens. This rules out someone in the middle
- New devices always ask for permission. After three refusals in a row a stranger is ignored for five minutes
- The key, trusted devices, history and queue are encrypted for your Windows account (the portable version keeps them unencrypted next to the program). On Linux other users of the computer cannot open them, on Android they are encrypted with a key from the system store
- Clipboard contents are never written to disk
- Protected mode: only trusted devices see this one, and its port gives strangers no answer at all. New devices are added with a one-time code from the screen, or by showing up nearby for a few minutes
- Chat history stays on the two devices, encrypted like the rest of the data. It can disappear after a day or when the chat is closed
- Forgetting a device takes effect at once: its transfers stop and it can no longer recognise you on the network
- Companies can require protected mode: `HKLM\Software\Policies\khort`, DWORD `SafeMode` = 1 on Windows, or `safe_mode` in managed settings on Android
- No servers and no telemetry

LocalSend uses its own protocol, where devices are not verified with a code. Turn it on only on a network you trust.

Found a hole? See [SECURITY.md](SECURITY.md).

## Build

On Linux (Ubuntu, Debian or WSL) you need Rust (rustup.rs) and mingw-w64:

    rustup target add x86_64-pc-windows-gnu
    sudo apt install gcc-mingw-w64-x86-64
    bash build.sh

The result is in `out`: `khort.exe` and `khort-setup.exe`. Linux packages are built by `linux/build.sh`, the Android app by `android/build.sh`, a Mac app by `mac/build.sh` on a Mac; the requirements are written at the top of each script.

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
