# Development

`egret_blender/` holds the Blender extension and `egret_bevy/` the Rust crate.

```sh
pip install numpy
python -m unittest discover -s tests
python scripts/build_addon.py
cargo test --manifest-path egret_bevy/Cargo.toml
```

`build_addon.py` writes two zips to `dist/`: `egret_blender_<version>.zip`, the full build, and `egret_blender_platform_<version>.zip` for extensions.blender.org. The platform build leaves out `encoder.py`, `play.py` and every line between `# >>> full edition` and `# <<< full edition`, then fails if what is left runs other programs, uses threads or changes `sys.path` or `sys.modules`. Only `bake.py` may start a process, to run Blender itself. Put code that runs KTX-Software or the game between those markers.

The Blender tests install the built addon into Blender's `bpy` module, build a sample scene and export it. `EGRET_EDITION=platform` runs them against the platform build, skipping the texture compression and Play tests. `bpy` only installs on the Python version its Blender ships with (3.11 for 4.2, 3.13 for 5.1 and later):

```sh
pip install bpy==4.2.23
python tests/blender/run.py
```

The importer tests load `egret_bevy/tests/assets/sample_scene.glb` and its compressed copies `sample_scene_etc1s.glb`, `sample_scene_uastc.glb` and `sample_scene_automatic.glb`, plus the `props/windmill.glb` prop that the sample scene references and the `props/lamp_post.glb` and `props/lantern.glb` prefabs it writes, which `python tests/blender/sample_scene.py` regenerates (it needs KTX-Software). The Blender tests fail if they no longer match a fresh export. The sample scene takes two of its components from `egret_bevy/tests/assets/egret_schema.json`, which `EGRET_WRITE_SCHEMA=1 cargo test --manifest-path egret_bevy/Cargo.toml --test schema` writes from the test crate's types. The texture compression tests are skipped when KTX-Software is missing, unless `EGRET_REQUIRE_KTX=1` is set.

The rendering tests compare compressed and uncompressed scenes on a real GPU and check that light probes and fog show up. They are skipped by default. Run them with `cargo test --manifest-path egret_bevy/Cargo.toml -- --include-ignored`. On Linux without a GPU, Mesa's `mesa-vulkan-drivers` package provides one in software. Set `EGRET_RENDER_OUTPUT` to a folder to save the renders.

## Releases

The addon and importer share one version, kept in `egret_blender/blender_manifest.toml`, `egret_blender/__init__.py` and `egret_bevy/Cargo.toml`, and a test checks they match. When CI passes on `main` and the version has no release yet, it publishes a GitHub release with both addon builds and the importer source, with that version's section of [CHANGELOG.md](../CHANGELOG.md) as its notes.

The crate is published on crates.io as [egret](https://crates.io/crates/egret). After the GitHub release, run `cargo publish` in `egret_bevy/` with the same version. `cargo package --list` shows the files that go in: the sources, the viewer example, the README and the MIT license, without the tests and their assets.

CI runs one Linux job on pull requests and pushes to `main`: the unit tests, the Blender 4.2 and 5.2 tests with KTX-Software against both builds, and the importer and GPU rendering tests. Changes to only Markdown files or `LICENSE` skip it. macOS and Windows are not tested in CI.
