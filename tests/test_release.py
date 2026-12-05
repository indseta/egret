import importlib.util
import pathlib
import tomllib
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("egret_release_notes", ROOT / "scripts" / "release_notes.py")
release_notes = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release_notes)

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


class TestCrate(unittest.TestCase):
    def test_crate_is_ready_for_crates_io(self):
        package = tomllib.loads((ROOT / "egret_bevy" / "Cargo.toml").read_text(encoding="utf-8"))["package"]
        self.assertEqual((package["name"], package["repository"], package["readme"]), ("egret", "https://github.com/indseta/egret", "README.md"))
        self.assertTrue(package["description"] and len(package["keywords"]) <= 5)
        self.assertIn("LICENSE", package["include"])


class TestReleaseNotes(unittest.TestCase):
    def test_notes_hold_the_version_section(self):
        notes = release_notes.notes("0.5.0", CHANGELOG)
        self.assertTrue(notes.startswith("Download egret_blender_0_5_0.zip for the Blender addon. The Bevy importer is the [egret crate](https://crates.io/crates/egret), and egret_bevy_0_5_0.zip"))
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
        self.assertEqual(release_notes.notes("0.4.1", CHANGELOG), "Download egret_blender_0_4_1.zip for the Blender addon. The Bevy importer is the [egret crate](https://crates.io/crates/egret), and egret_bevy_0_4_1.zip holds its source with the viewer example. See the README for installation.\n")


if __name__ == "__main__":
    unittest.main()
