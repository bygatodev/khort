#!/usr/bin/env python3
"""Збирає LICENSES.txt: ліцензії всіх бібліотек, що входять у khort для Windows, Linux, Android і Mac та в інсталятор.
Запускати після зміни залежностей: python3 tools/licenses.py"""
import json, pathlib, subprocess, sys
ROOT = pathlib.Path(__file__).resolve().parent.parent
found = {}
W = "x86_64-pc-windows-gnu"
for manifest, start, target in (("Cargo.toml", "khort", W), ("crates/setup/Cargo.toml", "khort-setup", W), ("Cargo.toml", "khort", "x86_64-unknown-linux-gnu"), ("Cargo.toml", "khort", "aarch64-apple-darwin"), ("android/Cargo.toml", "khort-android", "aarch64-linux-android")):
    m = json.loads(subprocess.run(["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target, "--manifest-path", ROOT / manifest], check=True, capture_output=True).stdout)
    packages = {p["id"]: p for p in m["packages"]}
    nodes = {n["id"]: n for n in m["resolve"]["nodes"]}
    todo, seen = [i for i, p in packages.items() if p["name"] == start], set()
    while todo:
        i = todo.pop()
        if i in seen: continue
        seen.add(i)
        # Лише те, що потрапляє у програму: без засобів збірки, тестів і процедурних макросів.
        if any("proc-macro" in t["kind"] for t in packages[i]["targets"]): continue
        found[packages[i]["name"], packages[i]["version"]] = packages[i]
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
texts, bare = {}, []
for (name, version), p in sorted(found.items()):
    if name.startswith("khort"): continue
    here = pathlib.Path(p["manifest_path"]).parent
    files = [f for f in sorted(here.rglob("*")) if f.is_file() and f.suffix.lower() not in (".rs", ".py", ".svg", ".png", ".html") and f.name.lower().startswith(("license", "licence", "copying", "notice", "unlicense", "copyright", "ofl"))]
    # Коли можна вибрати, беремо MIT: повний текст Apache-2.0 лежить у файлі LICENSE.
    mit = [f for f in files if "mit" in f.name.lower()]
    if mit and " OR " in (p["license"] or "").replace("/", " OR "): files = [f for f in files if "apache" not in f.name.lower()]
    # Бібліотеки egui викладено без файлу ліцензії, він спільний для всіх.
    if not files and "emilk/egui" in (p["repository"] or ""): files = [ROOT / "vendor/eframe/LICENSE-MIT"]
    if not files: bare.append(p)
    for f in files: texts.setdefault(f.read_text("utf-8", "replace").replace("\r", "").strip(), []).append(f"{name} {version}")
out = ["khort використовує відкриті бібліотеки. Нижче їхні ліцензії.\nkhort uses open-source libraries. Their licences are below.\n"]
out.append("=== Шрифт / Font: Inter (SIL OFL 1.1) ===\n" + (ROOT / "assets/OFL.txt").read_text("utf-8").strip() + "\n")
for t, names in sorted(texts.items(), key=lambda x: x[1][0].lower()): out.append("=== " + ", ".join(dict.fromkeys(names)) + " ===\n" + t + "\n")
if bare:
    out.append("=== Без окремого файлу ліцензії / No separate licence file ===\n" + "\n".join(f"{p['name']} {p['version']}: {p['license']}, {', '.join(p['authors']) or 'authors: see repository'}, {p['repository'] or ''}" for p in bare) + "\n")
(ROOT / "LICENSES.txt").write_text("\n".join(out), "utf-8", newline="\n")
print(len(found), "бібліотек;", "без файлу:", ", ".join(f"{p['name']} ({p['license']})" for p in bare))
print("ліцензії:", ", ".join(sorted({p["license"] or "?" for p in found.values()})))
