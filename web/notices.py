"""Writes web/THIRD-PARTY-NOTICES.txt from the crates built into the web demo.

usage, from the folder of the module: python3 -I web/notices.py

The list comes from `cargo tree`, the texts from the cargo registry on this
computer. Build the demo once before, so that the sources are there.
"""

import os
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUTPUT = ROOT / "web" / "THIRD-PARTY-NOTICES.txt"
REGISTRY = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry" / "src"
OWN = "zec-swap"
RULE = "-" * 72


def crates() -> list[tuple[str, str, str]]:
    """Name, version and licence expression of every crate in the build."""
    tree = subprocess.run(
        ["cargo", "tree", "-p", "zec-swap-web", "--target", "wasm32-unknown-unknown",
         "-e", "normal,no-proc-macro", "--prefix", "none", "-f", "{p}|{l}"],
        cwd=ROOT, capture_output=True, text=True, check=True,
    ).stdout
    found: set[tuple[str, str, str]] = set()
    for line in tree.splitlines():
        package, licence = line.removesuffix(" (*)").split("|")
        name, version = package.split()[:2]
        if not name.startswith(OWN):
            found.add((name, version.removeprefix("v"), licence))
    return sorted(found)


def source(name: str, version: str) -> Path:
    for index in sorted(REGISTRY.iterdir()):
        folder = index / f"{name}-{version}"
        if folder.is_dir():
            return folder
    raise SystemExit(f"no source of {name} {version}: build the demo first")


def licence_file(folder: Path, names: tuple[str, ...]) -> str | None:
    for name in names:
        file = folder / name
        if file.is_file():
            return file.read_text(encoding="utf-8").strip("\n")
    return None


def split_mit(text: str) -> tuple[list[str], str]:
    """Copyright lines and the terms, which start at the permission sentence."""
    start = text.index("Permission is hereby granted")
    head = [line.strip() for line in text[:start].splitlines()]
    return [line for line in head if line.lower().startswith("copyright")], text[start:].strip()


def authors(folder: Path) -> str:
    manifest = (folder / "Cargo.toml").read_text(encoding="utf-8")
    found = re.search(r"^authors\s*=\s*\[(.*?)\]", manifest, re.M | re.S)
    return ", ".join(re.findall(r'"([^"]+)"', found.group(1))) if found else "not named"


def main() -> None:
    # Terms with the same words are printed once, however they are wrapped.
    mit: dict[str, tuple[str, list[str]]] = {}
    whole: list[tuple[str, str]] = []
    bare: list[str] = []
    free: list[str] = []
    for name, version, licence in crates():
        folder = source(name, version)
        title = f"{name} {version} ({licence})"
        choices = re.split(r"\s+OR\s+|/|\s+AND\s+|[()]", licence)
        if "MIT-0" in choices:
            free.append(title)
        elif "MIT" in choices:
            text = licence_file(folder, ("LICENSE-MIT", "LICENSE"))
            if text is None:
                bare.append(f"{title}\n  Authors named in its manifest: {authors(folder)}")
            else:
                lines, terms = split_mit(text)
                key = " ".join(terms.split()).lower()
                entry = mit.setdefault(key, (terms, []))
                entry[1].append("\n".join([title, *("  " + line for line in lines)]))
        elif licence == "BSD-3-Clause":
            text = licence_file(folder, ("LICENSE",))
            if text is None:
                raise SystemExit(f"no licence file in {name} {version}")
            whole.append((title, text))
        else:
            raise SystemExit(f"{name} {version}: no rule for the licence {licence}")
        if "Unicode-3.0" in choices:
            text = licence_file(folder, ("LICENSE-UNICODE",))
            if text is None:
                raise SystemExit(f"no Unicode licence in {name} {version}")
            whole.append((f"{title}, the Unicode data", text))

    parts = [
        "Third-party notices of the web demo\n\n"
        "The WebAssembly file of this page is built from the crates below. Where a\n"
        "crate offers a choice that includes MIT, it is used under MIT."
    ]
    ordered = sorted(mit.values(), key=lambda entry: -len(entry[1]))
    for terms, titles in ordered:
        parts.append("MIT licence\n\n" + "\n".join(titles) + "\n\n" + terms)
    if bare:
        parts.append(
            "MIT licence, packages that carry no licence file\n\n" + "\n".join(bare)
            + "\n\n" + ordered[0][0]
        )
    for title, text in whole:
        parts.append(f"{title}\n\n{text}")
    sdk = (ROOT / "zec-swap" / "LICENSE-ONE-CLICK-SDK").read_text(encoding="utf-8").strip("\n")
    parts.append(
        "NEAR one-click-sdk-typescript, whose signature check zec-swap follows\n\n" + sdk
    )
    if free:
        parts.append("Used under MIT-0, which asks for no notice\n\n" + "\n".join(free))
    OUTPUT.write_text(f"\n\n{RULE}\n\n".join(parts) + "\n", encoding="utf-8")
    print(f"written: {OUTPUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
