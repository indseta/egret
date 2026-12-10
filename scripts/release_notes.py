from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
REPOSITORY = "https://github.com/indseta/egret"


def section(changelog, version):
    lines = []
    found = False
    for line in changelog.splitlines():
        if line.startswith("## "):
            if found:
                break
            found = line.split()[1:2] == [version]
            continue
        if found:
            lines.append(line)
    return "\n".join(lines).strip()


def notes(version, changelog):
    name = version.replace(".", "_")
    download = f"Download egret_blender_{name}.zip for the Blender addon. egret_blender_platform_{name}.zip is the build for extensions.blender.org, without texture compression and Play. The Bevy importer is the [egret crate](https://crates.io/crates/egret), and egret_bevy_{name}.zip holds its source with the viewer example. See the README for installation."
    changes = re.sub(r"\]\((?!https?://|#)([^)]+)\)", rf"]({REPOSITORY}/blob/egret_{name}/\1)", section(changelog, version))
    return f"{download}\n\n{changes}\n" if changes else f"{download}\n"


if __name__ == "__main__":
    print(notes(sys.argv[1], (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")), end="")
