#!/usr/bin/env python3
"""Готує файли випуску в out/: опис для підпису, портативний архів, контрольні суми й текст для GitHub.
Запускати після ./build.sh: python3 tools/release.py [vX.Y.Z]"""
import hashlib, pathlib, re, shutil, sys, zipfile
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
z = OUT / "khort-portable.zip"
with zipfile.ZipFile(z, "w", zipfile.ZIP_DEFLATED) as a:
    a.write(OUT / "khort.exe", "khort/khort.exe")
    a.writestr("khort/khort.portable", "")
    for n in ("LICENSE", "NOTICE", "LICENSES.txt"): a.write(ROOT / n, f"khort/{n}.txt" if "." not in n else f"khort/{n}")
# Назви без версії: посилання «latest/download» не змінюються від випуску до випуску.
def plain(src, name):
    p = OUT / src
    if p.exists(): (OUT / name).write_bytes(p.read_bytes()); more.append(name)
more = []
for a, d in (("x86_64", "amd64"), ("aarch64", "arm64")):
    plain(f"khort_{version}_{d}.deb", f"khort_{d}.deb")
    plain(f"khort-{version}-{a}.AppImage", f"khort-{a}.AppImage")
    plain(f"khort-{version}-linux-{a}.tar.gz", f"khort-linux-{a}.tar.gz")
if (OUT / "khort-android.apk").exists(): more.append("khort-android.apk")
sums = "".join(f"{sha((OUT / n).read_bytes())}  {n}\n" for n in ["khort-setup.exe", z.name, *more])
(OUT / "files.txt").write_text("\n".join(more), newline="\n")
(OUT / "SHA256SUMS.txt").write_text(sums, newline="\n")
part = lambda l: "\n".join("- " + x[3:] for x in news.split("\n") if x.startswith(l))
(OUT / "notes.md").write_text(f"""{part("en ")}

**Українською**

{part("uk ")}

| File | What it is |
| --- | --- |
| `khort-setup.exe` | Windows: installer, no administrator rights needed |
| `{z.name}` | Windows: runs from a folder or a USB stick, nothing to install |
| `khort-android.apk` | Android 8 and newer |
| `khort_amd64.deb`, `khort_arm64.deb` | Ubuntu, Debian, Mint |
| `khort-*.AppImage` | Any Linux: allow it to run and start it |
| `khort-linux-*.tar.gz` | Any Linux: unpack and run `./install.sh` |
| `khort-setup.sig`, `khort-files.sig` | Signed descriptions, installed copies use them to update |
""", "utf-8", newline="\n")
# Чиста тека для програми «Підпис»: один пароль на інсталятор, APK і список усіх файлів. Пробних і зайвих файлів тут немає.
R = OUT / "release"
shutil.rmtree(R, ignore_errors=True)
R.mkdir()
for n in ["khort-setup.exe", z.name, *more]: shutil.copy2(OUT / n, R / n)
apk = ROOT / "android/target/apk-arm64-v8a/Khort-unsigned.apk"
if apk.exists() and "khort-android.apk" not in more: shutil.copy2(apk, R / "khort-android-unsigned.apk")
(R / "release.txt").write_text(f"app khort\nversion {version}\n{news}\n", "utf-8", newline="\n")
print(f"khort {version}\n{sums}")
