import importlib.util
import pathlib
import tomllib
import unittest
from zipfile import ZipFile

ROOT = pathlib.Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("egret_release_notes", ROOT / "scripts" / "release_notes.py")
release_notes = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release_notes)
spec = importlib.util.spec_from_file_location("egret_build_addon", ROOT / "scripts" / "build_addon.py")
build_addon = importlib.util.module_from_spec(spec)
spec.loader.exec_module(build_addon)

ADDON_TAGS = {"3D View", "Add Curve", "Add Mesh", "Animation", "Bake", "Camera", "Compositing", "Development", "Game Engine", "Geometry Nodes", "Grease Pencil", "Import-Export", "Lighting", "Material", "Modeling", "Mesh", "Node", "Object", "Paint", "Pipeline", "Physics", "Render", "Rigging", "Scene", "Sculpt", "Sequencer", "System", "Text Editor", "Tracking", "User Interface", "UV"}
CHANGELOG = "# Changelog\n\n## 0.5.0 (2026-10-24)\n\n### Added\n\n- Play\n\n## 0.4.0 (2026-10-23)\n\n- Lightmaps\n"


class TestLicenses(unittest.TestCase):
    def test_addon_is_gpl(self):
        manifest = tomllib.loads((ROOT / "egret_blender" / "blender_manifest.toml").read_text(encoding="utf-8"))
        self.assertEqual(manifest["license"], ["SPDX:GPL-3.0-or-later"])
        self.assertIn("GNU GENERAL PUBLIC LICENSE", (ROOT / "LICENSE").read_text(encoding="utf-8"))

    def test_importer_is_mit(self):
        cargo = tomllib.loads((ROOT / "egret_bevy" / "Cargo.toml").read_text(encoding="utf-8"))
        self.assertEqual(cargo["package"]["license"], "MIT")
        self.assertTrue((ROOT / "egret_bevy" / "LICENSE").read_text(encoding="utf-8").startswith("MIT License\n"))


class TestManifest(unittest.TestCase):
    def test_manifest_passes_the_extensions_platform_checks(self):
        manifest = tomllib.loads((ROOT / "egret_blender" / "blender_manifest.toml").read_text(encoding="utf-8"))
        texts = [manifest["tagline"], *manifest.get("permissions", {}).values()]
        self.assertTrue(all(0 < len(text) <= 64 and text[-1].isalnum() for text in texts), texts)
        self.assertLessEqual(set(manifest["tags"]), ADDON_TAGS)

    def test_manifest_declares_the_clipboard_it_uses(self):
        manifest = tomllib.loads((ROOT / "egret_blender" / "blender_manifest.toml").read_text(encoding="utf-8"))
        uses_clipboard = any("window_manager.clipboard" in path.read_text(encoding="utf-8") for path in (ROOT / "egret_blender").glob("*.py"))
        self.assertEqual("clipboard" in manifest.get("permissions", {}), uses_clipboard)


class TestEditions(unittest.TestCase):
    def test_full_edition_blocks_are_left_out(self):
        text = "a\n# >>> full edition\nb\n    # <<< full edition\n\n\n\n\nc\n# >>> full edition\nd\n# <<< full edition\n\n"
        self.assertEqual(build_addon.strip_full_edition(text), "a\n\n\nc\n")

    def test_unbalanced_blocks_stop_the_build(self):
        for text in ("# >>> full edition\na\n", "a\n# <<< full edition\n", "# >>> full edition\n# >>> full edition\n# <<< full edition\n"):
            with self.assertRaises(ValueError, msg=text):
                build_addon.strip_full_edition(text)

    def test_every_source_strips_cleanly(self):
        for name in build_addon.FILES:
            if name not in build_addon.FULL_ONLY:
                build_addon.strip_full_edition((ROOT / "egret_blender" / name).read_text(encoding="utf-8"), name)

    def test_platform_check_finds_what_the_platform_forbids(self):
        source = "import threading\nimport subprocess\nsys.modules['x'] = None\nfrom .play import GameProcess\n"
        self.assertEqual(build_addon.platform_problems("x.py", source), ["x.py:2: uses subprocess", "x.py:1: uses threading", "x.py:3: uses sys.modules", "x.py:4: uses Play"])
        self.assertEqual(build_addon.platform_problems("bake.py", "import subprocess\n"), [])
        self.assertEqual([problem.split(": ")[0] for problem in build_addon.platform_problems("x.py", "def broken(:\n")], ["x.py:1"])

    def test_platform_zip_leaves_out_texture_compression_and_play(self):
        with ZipFile(build_addon.build("platform")) as archive:
            names = set(archive.namelist())
            texts = {name: archive.read(name).decode("utf-8") for name in names}
        self.assertTrue({"__init__.py", "bake.py", "blender_manifest.toml", "LICENSE"} <= names)
        self.assertFalse({"encoder.py", "play.py"} & names)
        self.assertFalse([name for name, text in texts.items() if build_addon.START in text or build_addon.END in text])
        self.assertEqual(texts["blender_manifest.toml"], (ROOT / "egret_blender" / "blender_manifest.toml").read_text(encoding="utf-8"))

    def test_full_zip_keeps_every_file(self):
        with ZipFile(build_addon.build("full")) as archive:
            self.assertEqual(sorted(archive.namelist()), sorted([*build_addon.FILES, "LICENSE"]))


class TestCrate(unittest.TestCase):
    def test_crate_is_ready_for_crates_io(self):
        package = tomllib.loads((ROOT / "egret_bevy" / "Cargo.toml").read_text(encoding="utf-8"))["package"]
        self.assertEqual((package["name"], package["repository"], package["readme"]), ("egret", "https://github.com/indseta/egret", "README.md"))
        self.assertTrue(package["description"] and len(package["keywords"]) <= 5)
        self.assertIn("LICENSE", package["include"])


class TestReleaseNotes(unittest.TestCase):
    def test_notes_hold_the_version_section(self):
        notes = release_notes.notes("0.5.0", CHANGELOG)
        self.assertTrue(notes.startswith("Download egret_blender_0_5_0.zip for the Blender addon. egret_blender_platform_0_5_0.zip is the build for extensions.blender.org, without texture compression and Play. The Bevy importer is the [egret crate](https://crates.io/crates/egret), and egret_bevy_0_5_0.zip"))
        self.assertIn("### Added\n\n- Play", notes)
        self.assertNotIn("Lightmaps", notes)

    def test_last_section_runs_to_the_end(self):
        self.assertTrue(release_notes.notes("0.4.0", CHANGELOG).endswith("\n\n- Lightmaps\n"))

    def test_links_point_at_the_release_tag(self):
        notes = release_notes.notes("0.5.0", "## 0.5.0\n\n- See [Play](docs/play.md), [Viewer](docs/play.md#viewer), [Bevy](https://bevy.org) and [below](#upgrading)\n")
        self.assertIn("[Play](https://github.com/indseta/egret/blob/egret_0_5_0/docs/play.md)", notes)
        self.assertIn("[Viewer](https://github.com/indseta/egret/blob/egret_0_5_0/docs/play.md#viewer)", notes)
        self.assertIn("[Bevy](https://bevy.org) and [below](#upgrading)", notes)

    def test_version_without_section_gets_download_line(self):
        self.assertEqual(release_notes.notes("0.4.1", CHANGELOG), "Download egret_blender_0_4_1.zip for the Blender addon. egret_blender_platform_0_4_1.zip is the build for extensions.blender.org, without texture compression and Play. The Bevy importer is the [egret crate](https://crates.io/crates/egret), and egret_bevy_0_4_1.zip holds its source with the viewer example. See the README for installation.\n")


if __name__ == "__main__":
    unittest.main()
