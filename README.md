# Egret

Egret is a Blender addon for adding Bevy components to objects and exporting them as GLB files, plus `egret`, a Rust crate that turns the GLB's components back into components in Bevy.

Requires Blender 4.2+, Bevy 0.20.1 and Avian 0.8.

## Install the addon

The addon comes in two builds with the same components, previews and export:

- `egret_blender_<version>.zip` also has [texture compression](docs/texture_compression.md), which runs KTX-Software, and [Play](docs/play.md), which runs your game.
- `egret_blender_platform_<version>.zip` is the build for [Blender Extensions](https://extensions.blender.org), which leaves those two out, since extensions there may not run other programs.

1. Download one of them from the [latest release](https://github.com/indseta/egret/releases/latest).
2. In Blender, open **Edit > Preferences > Get Extensions**, then **Install from Disk...** and pick the ZIP.
3. Enable **Egret** if it isn't enabled already.
4. Find it under **Properties > Object > Components**, **3D Viewport > N > Egret** or **3D Viewport > Object > Egret**.

## Add the Bevy crate

1. Add [egret](https://crates.io/crates/egret) to your game:

```sh
cargo add egret
```

2. Register the plugin and spawn the exported scene:

```rust
use avian3d::prelude::*;
use bevy::prelude::*;
use egret::EgretPlugin;

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_plugins(PhysicsPlugins::default());
    app.add_plugins(EgretPlugin);
    app.add_systems(Startup, setup);
    app.run();
}

fn setup(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.spawn(WorldAssetRoot(asset_server.load("scene.glb#Scene0")));
}
```

3. To start gameplay once a scene is complete, observe `BlenderSceneReady`. It fires on the `WorldAssetRoot` entity after Egret has added everything, including mesh colliders, joints, lightmaps, probes and referenced scenes, and again whenever the scene reloads:

```rust
commands.spawn(WorldAssetRoot(asset_server.load("scene.glb#Scene0"))).observe(|ready: On<BlenderSceneReady>| info!("{} is ready", ready.entity));
```

Egret's warnings start with the Blender object's name, such as `crate: Invalid mass`, and it warns once when a scene comes from a newer addon than itself.

## Usage

1. Select an object, press **Add Component** and pick a component, or start typing to search.
2. Export the scene with **File > Export > Bevy glTF (.glb)**, Blender's glTF export with the Bevy settings added. After that, **Export Again** writes the same file with the same settings, without the file dialog. To export a single prop, tick **Include > Limit to > Selected Objects**.
3. Put the GLB in your game's `assets/` folder and load it as above. With your game's folder as the **Game Project** in **3D Viewport > N > Egret > Export**, exports start in its `assets` folder, and in the full build **Play** exports and runs the game in one click.

Turn on **Export on Save** and enable Bevy's `file_watcher` feature, and the running game reloads the scene every time you save the .blend file.

| Component | In Bevy |
| --- | --- |
| Collider | Avian cuboid, sphere, capsule, cylinder, cone, convex hull or triangle mesh collider, with friction, restitution, collision layers and events |
| Rigid Body | Avian static, dynamic or kinematic body with mass, damping, locked axes and a starting velocity |
| Joint | Avian fixed, hinge, slider or ball joint between two bodies |
| Visibility Range | `VisibilityRange` for levels of detail |
| Shadows | `NotShadowCaster` and `NotShadowReceiver` |
| Light | Shadow, volumetric and baked settings for glTF lights, and `RectLight` for area lights |
| Lightmap, Reflection Probe, Irradiance Volume | Baked lighting, rendered by Cycles in the background |
| Fog Volume | `FogVolume` |
| Audio Player | `AudioPlayer` with `PlaybackSettings` |
| Animation | Plays an action when the scene loads |
| Scene Reference | Spawns another exported scene at the object |
| Navigation | `NavigationWalkable` and `NavigationObstacle` tags for a navmesh crate |
| Custom Component | Any of your game's components, as JSON or with typed fields read from your game |

The World properties add **Bevy Sky** and **Bevy Ambient Light**, and **Bevy Prefab** turns a collection into a prefab with its own GLB.

## Guides

- [Components](docs/components.md): physics, rendering, audio, animation, scene references, navigation and the viewport previews
- [Custom components](docs/custom_components.md): your game's own components, from its code or defined by hand
- [Lighting](docs/lighting.md): lights, ambient light, the sky, fog, light probes and baked lighting
- [Exporting](docs/exporting.md): props with levels of detail, export options, Export Again, hot reload, prefabs and the checks
- [Texture compression](docs/texture_compression.md): KTX2 textures embedded in the GLB
- [Play and the viewer](docs/play.md): run your game from Blender, or open any scene in the crate's viewer
- [Development](docs/development.md): tests, CI and releases

What changed in each version is in the [changelog](CHANGELOG.md). The [crate README](egret_bevy/README.md) lists what each component becomes in Bevy.

## License

The Blender addon is GPL-3.0-or-later, see [LICENSE](LICENSE). The `egret` crate is MIT, see [egret_bevy/LICENSE](egret_bevy/LICENSE), so games that use it can have any license.
