# Texture compression

The exporter can compress textures to KTX2 and embed them in the GLB, so the scene stays one file but is smaller on disk and in GPU memory.

Texture compression is in the full build, `egret_blender_<version>.zip`. The build for Blender Extensions leaves it out, since extensions there may not run other programs such as KTX-Software. Its exports keep PNG and JPEG textures, which `EgretPlugin` gives [mipmaps](#mipmaps-without-compression) while loading.

1. Install [KTX-Software](https://github.com/KhronosGroup/KTX-Software/releases) 4.4 or newer. The addon looks for `ktx` on your `PATH` and in the default install folders (`C:\Program Files\KTX-Software\bin`, `/usr/local/bin`, `/opt/homebrew/bin`). If it lives elsewhere, set its path under **Edit > Preferences > Add-ons > Egret > Texture Compression**, which also shows the version it found. KTX-Software is only needed to export, not to run your game.
2. In **File > Export > Bevy glTF (.glb)**, open **Bevy > Texture Compression** and pick a mode:
   - **Disabled** (default): ordinary PNG and JPEG textures.
   - **ETC1S**: smallest files, lower quality.
   - **UASTC**: best quality, larger files. **Supercompression** shrinks them on disk.
   - **Automatic**: UASTC for normal maps, metallic-roughness, occlusion and textures set to Closest interpolation, ETC1S for other color textures.

A 4K texture takes 10 to 25 seconds to encode. Blender stays usable meanwhile: the status bar shows how many textures are done, and its **X** button cancels the export and keeps the previous file. Exports started from a script still finish before the call returns. The exporter encodes up to four textures at once at a lower CPU priority and caches the results in the add-on's user folder (up to 2 GB), so later exports only encode textures that changed. Leave compression Disabled while you iterate for the fastest exports.

Base color, normal, metallic-roughness, occlusion and emissive textures are converted with mipmaps and stored with the `KHR_texture_basisu` glTF extension. Samplers, UV maps, texture transforms, alpha modes and color spaces are kept, and a texture shared by several materials is stored once. Textures whose size is not a multiple of 4 pixels are scaled up to one, and the export warns when it does. Your Blender images are not changed.

Base color textures of alpha clipped materials, the ones exported with alpha mode Mask such as leaves, grass or fences, get mipmaps of their own. Each smaller level keeps the share of pixels at or above the material's alpha threshold that the full-size texture has, so the cut-outs keep their shape with distance instead of growing or shrinking by up to half, as they do with ordinary mipmaps. The color of transparent pixels does not bleed into the edges. A texture that a Blended material also uses, or that Mask materials with different thresholds share, keeps ordinary mipmaps.

Loading needs no extra code. `EgretPlugin` registers a GLB loader that converts the textures to a format the GPU supports (ASTC, BC7 or ETC2, otherwise uncompressed RGBA) and passes the file on to Bevy's glTF loader, so `asset_server.load("scene.glb#Scene0")` works the same for compressed and ordinary scenes. Each texture is converted in its own task on Bevy's `AsyncComputeTaskPool`. It relies on Bevy's default `ktx2` feature; `basis-universal` is not needed.

## Mipmaps without compression

Bevy 0.20 loads PNG and JPEG textures without mipmaps, so distant textures shimmer and read more memory than they need. `EgretPlugin` builds every mip level for them while it loads a `.glb` file, on Bevy's `AsyncComputeTaskPool`, and hands them to Bevy as uncompressed KTX2 textures:

- Color textures are averaged in linear light, normal maps as unit vectors, and metallic-roughness, occlusion and other data textures as plain values.
- Base color textures of alpha clipped materials keep the share of pixels at or above the alpha threshold at every level, as compressed ones do.
- Textures whose glTF sampler turns mipmaps off, 16-bit images and images Bevy cannot decode are left as they are.

This happens for every `.glb` file the game loads, also ones Egret did not export. A texture takes about a third more GPU memory with its mipmaps.

## Limitations

- Bevy logs `Duplicate AssetLoader registered for Asset type bevy_gltf::assets::Gltf with extensions ["glb"]` once at startup. That is the plugin's loader taking over `.glb` files, and the advice about `.meta` files in the warning does not apply.
- Without the plugin, Bevy 0.20 cannot load compressed scenes, because it does not support `KHR_texture_basisu`.
- Only `.glb` files with embedded textures are handled.
- ETC1S smears per-pixel detail such as pixel art. Use UASTC or Automatic for those textures.
