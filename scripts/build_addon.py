import re
import sys
import tomllib
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
PACKAGE = ROOT / "egret_blender"
FILES = ("__init__.py", "bake.py", "changes.py", "compression.py", "encoder.py", "export.py", "files.py", "fingerprint.py", "geometry.py", "gizmo.py", "gltf.py", "menu.py", "metadata.py", "operator.py", "overlay.py", "panel.py", "play.py", "prefab.py", "preferences.py", "probe.py", "project.py", "property.py", "reference.py", "schema.py", "system.py", "validation.py", "blender_manifest.toml")
# The full edition, on GitHub, runs KTX-Software to compress textures and runs
# the game for Play. The platform edition, for extensions.blender.org, leaves
# both out, along with every line between the full edition markers below.
EDITIONS = ("full", "platform")
FULL_ONLY = ("encoder.py", "play.py")
START = "# >>> full edition"
END = "# <<< full edition"
# What extensions.blender.org does not allow: other programs, threads and changes to sys.
# Bake Lighting runs Blender itself in the background, so bake.py may use subprocess.
FORBIDDEN = {
    "subprocess": re.compile(r"\bsubprocess\b"),
    "threading": re.compile(r"\bthreading\b"),
    "queue": re.compile(r"^\s*(import queue|from queue import)", re.MULTILINE),
    "multiprocessing": re.compile(r"\bmultiprocessing\b"),
    "sys.path": re.compile(r"\bsys\.path\b"),
    "sys.modules": re.compile(r"\bsys\.modules\b"),
    "os programs": re.compile(r"\bos\.(system|popen|startfile|exec\w*|spawn\w*)\b"),
    "KTX-Software": re.compile(r"from \.encoder\b|\bktx_path\b|KTX-Software|\btexture_compression\b"),
    "Play": re.compile(r"from \.play\b|\bGameProcess\b|\bplay_target\b|\brun_command\b"),
}
ALLOWED = {"bake.py": {"subprocess"}}


def strip_full_edition(text, name="file"):
    lines = []
    start = None
    for number, line in enumerate(text.splitlines(keepends=True), 1):
        marker = line.strip()
        if marker == START:
            if start is not None:
                raise ValueError(f"{name}:{number}: full edition block inside the one from line {start}")
            start = number
        elif marker == END:
            if start is None:
                raise ValueError(f"{name}:{number}: full edition block ends without a start")
            start = None
        elif start is None:
            lines.append(line)
    if start is not None:
        raise ValueError(f"{name}:{start}: full edition block never ends")
    return re.sub(r"\n{4,}", "\n\n\n", "".join(lines)).rstrip("\n") + "\n"


def platform_problems(name, text):
    problems = []
    if name.endswith(".py"):
        try:
            compile(text, name, "exec")
        except SyntaxError as error:
            problems.append(f"{name}:{error.lineno}: {error.msg}")
    for rule, pattern in FORBIDDEN.items():
        if rule in ALLOWED.get(name, ()):
            continue
        lines = dict.fromkeys(text.count("\n", 0, match.start()) + 1 for match in pattern.finditer(text))
        problems.extend(f"{name}:{line}: uses {rule}" for line in lines)
    return problems


def build(edition="full"):
    if edition not in EDITIONS:
        raise ValueError(f"Unknown edition {edition}, pick one of {', '.join(EDITIONS)}")
    manifest = tomllib.loads((PACKAGE / "blender_manifest.toml").read_text(encoding="utf-8"))
    version = manifest["version"].replace(".", "_")
    names = [name for name in FILES if edition == "full" or name not in FULL_ONLY]
    for path in [PACKAGE / name for name in names] + [ROOT / "LICENSE"]:
        if not path.is_file():
            raise FileNotFoundError(path)
    output = ROOT / "dist" / (f"egret_blender_{version}.zip" if edition == "full" else f"egret_blender_{edition}_{version}.zip")
    output.parent.mkdir(exist_ok=True)
    with ZipFile(output, "w", compression=ZIP_DEFLATED) as archive:
        for name in names:
            if edition == "full":
                archive.write(PACKAGE / name, arcname=name)
            else:
                archive.writestr(name, strip_full_edition((PACKAGE / name).read_text(encoding="utf-8"), name))
        archive.write(ROOT / "LICENSE", arcname="LICENSE")
    with ZipFile(output) as archive:
        assert sorted(archive.namelist()) == sorted([*names, "LICENSE"])
        assert archive.testzip() is None
        if edition == "platform":
            problems = [problem for name in names for problem in platform_problems(name, archive.read(name).decode("utf-8"))]
            if problems:
                output.unlink()
                raise ValueError("The platform edition still has code extensions.blender.org does not allow:\n" + "\n".join(problems))
    print(output)
    return output


if __name__ == "__main__":
    for edition in sys.argv[1:] or EDITIONS:
        build(edition)
