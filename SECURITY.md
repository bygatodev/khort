# Security / Безпека

**Please do not open a public issue for a vulnerability.** Use [Report a vulnerability](https://github.com/bygatodev/khort/security/advisories/new) instead: only the author sees it. Describe the version and the steps. Fixes go into the latest version only.

**Будь ласка, не пишіть про вразливість у відкритих зверненнях.** Скористайтеся [закритим повідомленням](https://github.com/bygatodev/khort/security/advisories/new): його бачить лише автор. Вкажіть версію та кроки. Виправлення виходять лише для останньої версії.

## What khort protects against

- Reading or changing files on the way: TLS 1.3, both sides prove their keys, every file is checked with BLAKE3
- Someone in the middle at the first meeting, if both people compare the six-digit code
- Files written outside the chosen folder, dangerous names, more data than was agreed
- A fake update: every downloaded file is checked against an Ed25519 signature, older versions are refused
- Annoying strangers: repeated requests are ignored after three refusals

## What it does not protect against

- Programs already running under your Windows account
- A trusted device in the wrong hands: remove it from trusted
- A new device when the code was not compared
- LocalSend: that protocol does not verify devices, so it is off by default
- What is inside the files you accept. Windows marks them as received from the network, but scan programs before running them
