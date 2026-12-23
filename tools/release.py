#!/usr/bin/env python3
"""Готує файли випуску в out/: опис для підпису, портативний архів, контрольні суми й текст для GitHub.
Запускати після ./build.sh: python3 tools/release.py [vX.Y.Z]"""
import hashlib, pathlib, re, sys, zipfile
ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "out"
version = re.search(r'^version = "([\d.]+)"', (ROOT / "Cargo.toml").read_text("utf-8"), re.M)[1]
setup = re.search(r'^version = "([\d.]+)"', (ROOT / "crates/setup/Cargo.toml").read_text("utf-8"), re.M)[1]
if version != setup: sys.exit(f"Версії різні: програма {version}, інсталятор {setup}")
if len(sys.argv) > 1 and sys.argv[1] != "v" + version: sys.exit(f"Мітка {sys.argv[1]}, а версія програми {version}")
if len(sys.argv) > 1 and not (ROOT / "assets/update.pub").read_text().strip(): sys.exit("Немає assets/update.pub: така версія не вміла б оновлюватись")
news = (ROOT / "assets/news.txt").read_text("utf-8").replace("\r", "").strip()
if not re.fullmatch(r"((uk|en) .+\n?)+", news): sys.exit("assets/news.txt: кожен рядок має починатися з uk або en")
exe = (OUT / "khort-setup.exe").read_bytes()
sha = lambda b: hashlib.sha256(b).hexdigest()
(OUT / "khort-setup.txt").write_text(f"khort-update 1\nversion {version}\nsize {len(exe)}\nsha256 {sha(exe)}\n{news}\n", "utf-8", newline="\n")
z = OUT / f"khort-portable-{version}.zip"
with zipfile.ZipFile(z, "w", zipfile.ZIP_DEFLATED) as a:
    a.write(OUT / "khort.exe", "khort/khort.exe")
    a.writestr("khort/khort.portable", "")
    for n in ("LICENSE", "NOTICE", "LICENSES.txt"): a.write(ROOT / n, f"khort/{n}.txt" if "." not in n else f"khort/{n}")
sums = f"{sha(exe)}  khort-setup.exe\n{sha(z.read_bytes())}  {z.name}\n"
(OUT / "SHA256SUMS.txt").write_text(sums, newline="\n")
part = lambda l: "\n".join("- " + x[3:] for x in news.split("\n") if x.startswith(l))
(OUT / "notes.md").write_text(f"""{part("en ")}

**Українською**

{part("uk ")}

| File | What it is |
| --- | --- |
| `khort-setup.exe` | Installer, no administrator rights needed |
| `{z.name}` | Runs from a folder or a USB stick, nothing to install |
| `khort-setup.sig` | Signed description, installed copies use it to update |
""", "utf-8", newline="\n")
print(f"khort {version}\n{sums}")
