#!/usr/bin/env python3
"""Every launcher in a package finds its icon in that package.

    python3 packaging/linux/check-icons.py <root>

<root> is an installed tree: `make -C packaging/linux install DESTDIR=<root>`, or an unpacked
.deb or .rpm. Each .desktop under <root>/usr/share/applications (and the file managers' Send to
iPhone menu) names an icon; a name must be in the hicolor theme at 48x48 (where launchers look
first) or as a scalable one, and a path must exist. An AUR package that left the apps' icons out
showed Notes, Photos and the rest with a blank icon in every launcher, and nothing said so.
"""

import sys
from pathlib import Path

USAGE = "python3 packaging/linux/check-icons.py <root>"


def icon_of(entry: Path) -> str | None:
    in_entry = False
    for line in entry.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line.startswith("["):
            in_entry = line == "[Desktop Entry]"
        elif in_entry and line.startswith("Icon="):
            return line.removeprefix("Icon=").strip()
    return None


def found(root: Path, share: Path, icon: str) -> bool:
    if icon.startswith("/"):
        return (root / icon.lstrip("/")).is_file()
    theme = share / "icons" / "hicolor"
    return any(
        (theme / size / "apps" / f"{icon}.{ext}").is_file()
        for size, ext in (("48x48", "png"), ("scalable", "svg"))
    )


def main() -> int:
    if len(sys.argv) != 2:
        print(USAGE, file=sys.stderr)
        return 2
    root = Path(sys.argv[1])
    shares = [p for p in (root / "usr" / "share", root / "app" / "share") if p.is_dir()]
    if not shares:
        print(f"no usr/share under {root}", file=sys.stderr)
        return 2
    missing, checked = [], 0
    for share in shares:
        entries = sorted((share / "applications").glob("*.desktop"))
        entries += sorted((share / "kio" / "servicemenus").glob("*.desktop"))
        for entry in entries:
            icon = icon_of(entry)
            if icon is None:
                continue
            checked += 1
            if not found(root, share, icon):
                missing.append(f"{entry.relative_to(root)}: Icon={icon}")
    if not checked:
        print(f"no launchers with an icon under {root}", file=sys.stderr)
        return 1
    if missing:
        print("Launchers whose icon isn't in the package:", file=sys.stderr)
        for line in missing:
            print(f"  {line}", file=sys.stderr)
        return 1
    print(f"{checked} launchers, each with its icon")
    return 0


if __name__ == "__main__":
    sys.exit(main())
