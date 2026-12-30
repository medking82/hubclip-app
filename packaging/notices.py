#!/usr/bin/env python3
"""Writes THIRD-PARTY.txt: what the packages contain besides HubClip's own code,
with every licence text. Run it after a dependency, Rust or the AppImage's
starter changes; `crates/core/build.rs` refuses a release that it does not fit.

usage: packaging/notices.py [--check]
"""
import html
import json
import pathlib
import re
import subprocess
import sys
import tomllib

root = pathlib.Path(__file__).resolve().parent.parent
extra = root / "packaging/notices"
out = root / "THIRD-PARTY.txt"
# Which program each system's package is built from.
builds = [
    ("Cargo.toml", "hubclip", "x86_64-unknown-linux-gnu"),
    ("linux/Cargo.toml", "hubclip-window", "x86_64-unknown-linux-gnu"),
    ("Cargo.toml", "hubclip", "aarch64-apple-darwin"),
    ("Cargo.toml", "hubclip-ffi", "aarch64-apple-darwin"),
    ("Cargo.toml", "hubclip", "x86_64-pc-windows-msvc"),
    ("Cargo.toml", "hubclip-windows", "x86_64-pc-windows-msvc"),
]
# These crates carry no licence file. The texts are from their own repositories.
missing = {"void": "void.txt"} | {
    name: "MPL-2.0.txt"
    for name in (
        "uniffi uniffi_bindgen uniffi_core uniffi_internal_macros uniffi_macros "
        "uniffi_meta uniffi_parse_rs uniffi_pipeline uniffi_udl"
    ).split()
}
# What packaging/linux/appimage.sh puts in front of the AppImage. Its hash there
# belongs to this list: look at the starter's own build files when it changes.
starter = "https://github.com/AppImage/type2-runtime/tree/fedfad51acc2860b2916a1eef32ba4a500ff31ef"
appimage = [
    ("AppImage type2-runtime (fedfad5)", "MIT", starter, "type2-runtime.txt"),
    ("libfuse 3.15.0, changed by the starter's patches/libfuse/mount.c.diff", "LGPL-2.1-only",
     "https://github.com/libfuse/libfuse/releases/tag/fuse-3.15.0", "libfuse.txt"),
    ("squashfuse 0.5.2", "BSD-2-Clause", "https://github.com/vasi/squashfuse/tree/0.5.2", "squashfuse.txt"),
    ("musl, from Alpine Linux 3.21", "MIT", "https://git.musl-libc.org/cgit/musl", "musl.txt"),
    ("zstd, from Alpine Linux 3.21", "BSD-3-Clause", "https://github.com/facebook/zstd", "zstd.txt"),
    ("zlib, from Alpine Linux 3.21", "Zlib", "https://zlib.net", "zlib.txt"),
    ("mimalloc, from Alpine Linux 3.21", "MIT", "https://github.com/microsoft/mimalloc", "mimalloc.txt"),
]
wanted = re.compile(r"(licen[cs]e|copying|copyright|notice|unlicense)", re.I)
code = {".rs", ".py", ".html", ".go", ".c", ".h", ".pl", ".sh", ".toml"}

texts: dict[str, int] = {}


def number(text: str) -> int:
    lines = [line.rstrip() for line in text.replace("\r\n", "\n").replace("\f", "\n").split("\n")]
    return texts.setdefault("\n".join(lines).strip("\n"), len(texts) + 1)


def licence_files(folder: pathlib.Path) -> list[pathlib.Path]:
    return sorted(
        path
        for path in folder.rglob("*")
        if path.is_file()
        and path.suffix.lower() not in code
        and (wanted.match(path.name) or re.fullmatch(r"licen[cs]es", path.parent.name, re.I))
    )


def entry(name: str, licence: str, source: str, numbers: list[int], more=()) -> str:
    listed = ", ".join(map(str, sorted(set(numbers))))
    return "\n".join([name, f"  Licence: {licence}", f"  Source: {source}", *more, f"  Texts: {listed}"])


def crates() -> tuple[dict, set[str]]:
    used = {}
    known = {
        f"{p['name']} {p['version']}"
        for lock in ("Cargo.lock", "linux/Cargo.lock")
        for p in tomllib.loads((root / lock).read_text())["package"]
        if "source" in p
    }
    for manifest, program, target in builds:
        run = ["cargo", "metadata", "--locked", "--format-version", "1", "--manifest-path", str(root / manifest)]
        data = json.loads(subprocess.run([*run, "--filter-platform", target], check=True, capture_output=True).stdout)
        packages = {p["id"]: p for p in data["packages"]}
        nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
        todo, seen = [p["id"] for p in data["packages"] if p["name"] == program and not p["source"]], set()
        assert todo, program
        while todo:
            here = todo.pop()
            if here in seen:
                continue
            seen.add(here)
            package = packages[here]
            if package["source"]:
                used[f"{package['name']} {package['version']}"] = package
            # Build scripts can leave their own code in the result; tests cannot.
            todo += [d["pkg"] for d in nodes[here]["deps"] if any(k["kind"] != "dev" for k in d["dep_kinds"])]
    return used, known - set(used)


def crate(name: str, package: dict) -> str:
    folder = pathlib.Path(package["manifest_path"]).parent
    files = licence_files(folder)
    if not files:
        files = [extra / missing[package["name"]]]
    licence = package["license"] or sys.exit(f"{name} names no licence")
    source = f"https://crates.io/crates/{package['name']}/{package['version']}"
    if "MPL-2.0" in licence:
        source += f" (complete source code: https://static.crates.io/crates/{package['name']}/{package['name']}-{package['version']}.crate)"
    return entry(name, licence, source, [number(f.read_text(errors="replace")) for f in files])


def rust() -> tuple[str, list[str]]:
    version = subprocess.run(["rustc", "--version"], check=True, capture_output=True, text=True).stdout.split()[1]
    home = subprocess.run(["rustc", "--print", "sysroot"], check=True, capture_output=True, text=True).stdout.strip()
    folder = pathlib.Path(home) / "share/doc/rust"
    page = (folder / "COPYRIGHT-library.html").read_text()

    def plain(part: str) -> str:
        part = html.unescape(re.sub(r"<[^>]*>", "", part))
        return "\n".join(line.strip() for line in part.split("\n") if line.strip())

    heads = list(re.finditer(r"<h3[^>]*>(.*?)</h3>", page, re.S))
    start = heads[0].start()
    intro = page[page.index("<h2", page.index("Table of Contents") + 20) : start]
    found = [f"The Rust standard library {version}\n" + "\n".join("  " + l for l in plain(intro).split("\n"))]
    # The folder also has the licences of the compiler, which is in no package.
    named = " ".join(re.findall(r"License: (.*)", plain(re.sub(r"<pre[^>]*>.*?</pre>", "", page, flags=re.S))))
    common = [number(f.read_text()) for f in licence_files(folder / "licenses") if f.stem in named]
    assert common, "Rust came without its licences; run rustup component add rust-docs"
    found[0] += "\n  Texts: " + ", ".join(map(str, sorted(set(common))))
    for head, after in zip(heads, [*heads[1:], None]):
        part = page[head.end() : after.start() if after else len(page)]
        numbers = [number(html.unescape(t)) for t in re.findall(r"<pre[^>]*>(.*?)</pre>", part, re.S)]
        rest = plain(re.sub(r"<pre[^>]*>.*?</pre>", "", part, flags=re.S))
        licence = re.search(r"License: (.*)", rest)
        source = re.search(r"URL: (.*)", rest)
        name = plain(head[1]).lstrip("📦 ")
        found.append(entry(name, licence[1], source[1], numbers or common))
    return version, found


def write() -> str:
    used, unused = crates()
    listed = [crate(name, used[name]) for name in sorted(used)]
    version, library = rust()
    starters = [entry(name, licence, source, [number((extra / file).read_text())]) for name, licence, source, file in appimage]
    line = "=" * 78
    parts = [
        "HubClip contains software by other people.\n\n"
        "HubClip itself is under the GNU General Public License, version 3 only; see\n"
        "LICENSE. The parts below are under their own licences. One list serves the Mac,\n"
        "Ubuntu and Windows packages, so some parts are not in every package, and a few\n"
        "only help to build it. The numbers lead to the full texts at the end.\n\n"
        "packaging/notices.py writes this file.",
        f"{line}\nRust packages\n{line}",
        *listed,
        f"{line}\nThe Rust standard library and what it was built with\n{line}",
        *library,
        f"{line}\nThe starter of the AppImage, on Ubuntu only\n{line}",
        "HubClip uses this program unchanged. How it was built, with the changes to\n"
        f"libfuse, is in {starter}\n"
        "The release page of each HubClip version also has the source code of the\n"
        "starter and of libfuse, as HubClip-AppImage-starter-source.tar.gz.",
        *starters,
        f"{line}\nTexts\n{line}",
        *(f"----- Text {n} -----\n\n{text}" for text, n in texts.items()),
        f"{line}\nNamed in Cargo.lock, but in no package\n{line}",
        "\n".join(sorted(unused)),
        f"Rust {version}",
    ]
    return "\n\n".join(parts) + "\n"


text = write()
if "--check" in sys.argv[1:]:
    if not out.exists() or out.read_text() != text:
        sys.exit("THIRD-PARTY.txt is out of date; run packaging/notices.py")
else:
    out.write_text(text)
    print(f"THIRD-PARTY.txt: {len(texts)} texts, {len(text.encode())} bytes")
