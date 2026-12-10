use bevy::{image::CompressedImageFormats, prelude::*, tasks::AsyncComputeTaskPool};
use serde_json::{Map, Value, json, value::{RawValue, to_raw_value}};
use std::collections::{BTreeMap, HashMap};
use super::{mipmap::{Usage, mipmapped}, transcode::transcode};

const EXTENSION: &str = "KHR_texture_basisu";
const PLAIN_TYPES: [&str; 2] = ["image/png", "image/jpeg"];
const KTX2_TYPE: &str = "image/ktx2";
const HEADER_LENGTH: usize = 12;
const CHUNK_HEADER_LENGTH: usize = 8;
const JSON_CHUNK: u32 = 0x4E4F534A;
const BIN_CHUNK: u32 = 0x004E4942;
const ALIGNMENT: usize = 16;
const NO_MIPMAP_FILTERS: [u64; 2] = [9728, 9729];
const NORMAL_SLOTS: [&str; 2] = ["normalTexture", "clearcoatNormalTexture"];
// The textures Bevy's glTF loader reads as linear rather than sRGB.
const LINEAR_SLOTS: [&str; 7] = ["normalTexture", "occlusionTexture", "metallicRoughnessTexture", "anisotropyTexture", "thicknessTexture", "clearcoatTexture", "clearcoatRoughnessTexture"];

struct Glb<'a> {
    json: &'a [u8],
    binary: &'a [u8],
}

struct Sections {
    textures: Vec<Value>,
    images: Vec<Value>,
    views: Vec<Value>,
    appended: Vec<Vec<u8>>,
    binary_length: usize,
}

impl Sections {
    fn append(&mut self, data: Vec<u8>) -> usize {
        self.views.push(json!({"buffer": 0, "byteOffset": self.binary_length, "byteLength": data.len()}));
        self.binary_length = (self.binary_length + data.len()).next_multiple_of(ALIGNMENT);
        self.appended.push(data);
        return self.views.len() - 1;
    }
}

/// A plain texture that gets mipmaps, and the textures that use it.
struct MipmapJob {
    image: usize,
    usage: Usage,
    cutoff: Option<f32>,
    textures: Vec<usize>,
}

/// Rewrites a GLB so that Bevy's glTF loader can read it with mipmaps:
/// `KHR_texture_basisu` textures become KTX2 textures in a format the GPU
/// supports, and PNG and JPEG textures become uncompressed KTX2 textures with
/// every mip level. `None` when the GLB needs neither.
pub async fn rewrite_glb(bytes: &[u8], formats: CompressedImageFormats) -> Result<Option<Vec<u8>>, BevyError> {
    let Some(glb) = split_glb(bytes) else { return Ok(None); };
    let basisu = contains(glb.json, EXTENSION);
    if !basisu && !PLAIN_TYPES.iter().any(|kind| contains(glb.json, kind)) {
        return Ok(None);
    }
    let mut root: BTreeMap<String, Box<RawValue>> = serde_json::from_slice(glb.json).map_err(|error| format!("Invalid glTF JSON: {error}"))?;
    let mut sections = Sections {
        textures: section(&root, "textures")?,
        images: section(&root, "images")?,
        views: section(&root, "bufferViews")?,
        appended: Vec::new(),
        binary_length: glb.binary.len().next_multiple_of(ALIGNMENT),
    };
    let transcoded = basisu && transcode_basisu(&mut root, &mut sections, glb.binary, formats).await?;
    let mipmapped = add_mipmaps(&root, &mut sections, glb.binary).await?;
    if !transcoded && !mipmapped {
        return Ok(None);
    }
    let mut buffers = section(&root, "buffers")?;
    buffers.first_mut().and_then(Value::as_object_mut).ok_or("Missing glTF buffer")?.insert("byteLength".into(), json!(sections.binary_length));
    set_section(&mut root, "textures", &sections.textures)?;
    set_section(&mut root, "images", &sections.images)?;
    set_section(&mut root, "bufferViews", &sections.views)?;
    set_section(&mut root, "buffers", &buffers)?;
    return Ok(Some(write_glb(&root, glb.binary, &sections.appended, sections.binary_length)?));
}

async fn transcode_basisu(root: &mut BTreeMap<String, Box<RawValue>>, sections: &mut Sections, binary: &[u8], formats: CompressedImageFormats) -> Result<bool, BevyError> {
    let mut sources = Vec::new();
    for texture in &mut sections.textures {
        let Some(source) = texture.pointer(&format!("/extensions/{EXTENSION}/source")).and_then(Value::as_u64) else { continue; };
        texture["source"] = json!(source);
        if !sources.contains(&source) {
            sources.push(source);
        }
    }
    if sources.is_empty() {
        return Ok(false);
    }
    let mut payloads: Vec<(u64, Vec<u8>)> = Vec::new();
    for &source in &sources {
        let image = sections.images.get(source as usize).ok_or_else(|| format!("Missing Basis Universal image {source}"))?;
        let Some(view) = image.get("bufferView").and_then(Value::as_u64) else {
            return Err(format!("Basis Universal image {source} is not embedded in the GLB binary chunk").into());
        };
        if !payloads.iter().any(|(existing, _)| *existing == view) {
            payloads.push((view, view_data(&sections.views, binary, view).ok_or_else(|| format!("Invalid buffer view {view} for Basis Universal image {source}"))?.to_vec()));
        }
    }
    let transcoded = run_all(payloads.iter().map(|(_, data)| {
        let data = data.clone();
        return move || transcode(&data, formats);
    }).collect()).await;
    for ((view, _), result) in payloads.iter().zip(transcoded) {
        let data = result.map_err(|error| format!("Could not transcode Basis Universal texture in buffer view {view}: {error}"))?;
        let new_view = sections.append(data);
        for image in &mut sections.images {
            if image.get("bufferView").and_then(Value::as_u64) == Some(*view) {
                image["bufferView"] = json!(new_view);
            }
        }
    }
    let mut required = section(root, "extensionsRequired")?;
    required.retain(|name| name != EXTENSION);
    if required.is_empty() {
        root.remove("extensionsRequired");
    } else {
        set_section(root, "extensionsRequired", &required)?;
    }
    return Ok(true);
}

async fn add_mipmaps(root: &BTreeMap<String, Box<RawValue>>, sections: &mut Sections, binary: &[u8]) -> Result<bool, BevyError> {
    let jobs = mipmap_jobs(root, sections)?;
    if jobs.is_empty() {
        return Ok(false);
    }
    let results = run_all(jobs.iter().map(|job| {
        let image = &sections.images[job.image];
        let mime_type = image.get("mimeType").and_then(Value::as_str).unwrap_or_default().to_string();
        let data = image.get("bufferView").and_then(Value::as_u64).and_then(|view| view_data(&sections.views, binary, view)).unwrap_or_default().to_vec();
        let (usage, cutoff) = (job.usage, job.cutoff);
        return move || mipmapped(&data, &mime_type, usage, cutoff);
    }).collect()).await;
    let mut changed = false;
    for (job, result) in jobs.iter().zip(results) {
        let Some(data) = result? else { continue; };
        let view = sections.append(data);
        let mut image = Map::new();
        image.insert("bufferView".into(), json!(view));
        image.insert("mimeType".into(), json!(KTX2_TYPE));
        if let Some(name) = sections.images[job.image].get("name") {
            image.insert("name".into(), name.clone());
        }
        sections.images.push(Value::Object(image));
        for &texture in &job.textures {
            sections.textures[texture]["source"] = json!(sections.images.len() - 1);
        }
        changed = true;
    }
    return Ok(changed);
}

/// The PNG and JPEG textures that materials sample with mipmaps, one job for
/// each image, usage and alpha cutoff, since each becomes its own KTX2 file.
fn mipmap_jobs(root: &BTreeMap<String, Box<RawValue>>, sections: &Sections) -> Result<Vec<MipmapJob>, BevyError> {
    let materials = section(root, "materials")?;
    let samplers = section(root, "samplers")?;
    let mut usages: HashMap<usize, Usage> = HashMap::new();
    for material in &materials {
        for (slot, index) in texture_slots(material) {
            let usage = if NORMAL_SLOTS.contains(&slot.as_str()) { Usage::Normal } else if LINEAR_SLOTS.contains(&slot.as_str()) { Usage::Data } else { Usage::Color };
            let entry = usages.entry(index).or_insert(usage);
            if usage != Usage::Color && *entry != Usage::Normal {
                *entry = usage;
            }
        }
    }
    let cutoffs = alpha_cutoffs(&materials);
    let mut jobs: Vec<MipmapJob> = Vec::new();
    for (index, texture) in sections.textures.iter().enumerate() {
        let Some(&usage) = usages.get(&index) else { continue; };
        let Some(image) = texture.get("source").and_then(Value::as_u64).map(|image| image as usize) else { continue; };
        let Some(entry) = sections.images.get(image) else { continue; };
        if !entry.get("mimeType").and_then(Value::as_str).is_some_and(|kind| PLAIN_TYPES.contains(&kind)) || entry.get("bufferView").is_none() {
            continue;
        }
        let sampler = texture.get("sampler").and_then(Value::as_u64).and_then(|sampler| samplers.get(sampler as usize));
        if sampler.and_then(|sampler| sampler.get("minFilter")).and_then(Value::as_u64).is_some_and(|filter| NO_MIPMAP_FILTERS.contains(&filter)) {
            continue;
        }
        let cutoff = if usage == Usage::Color { cutoffs.get(&index).copied().flatten() } else { None };
        match jobs.iter_mut().find(|job| job.image == image && job.usage == usage && job.cutoff == cutoff) {
            Some(job) => job.textures.push(index),
            None => jobs.push(MipmapJob { image, usage, cutoff, textures: vec![index] }),
        }
    }
    return Ok(jobs);
}

/// Every `{"index": n}` texture reference in a material, with the name of its slot.
fn texture_slots(value: &Value) -> Vec<(String, usize)> {
    let mut slots = Vec::new();
    if let Value::Object(map) = value {
        for (key, child) in map {
            match child.get("index").and_then(Value::as_u64) {
                Some(index) if key.ends_with("Texture") => slots.push((key.clone(), index as usize)),
                _ => slots.extend(texture_slots(child)),
            }
        }
    }
    return slots;
}

/// The alpha cutoff of each base color texture that only alpha masked
/// materials with the same cutoff use.
fn alpha_cutoffs(materials: &[Value]) -> HashMap<usize, Option<f32>> {
    let mut cutoffs: HashMap<usize, Option<f32>> = HashMap::new();
    for material in materials {
        let Some(index) = material.pointer("/pbrMetallicRoughness/baseColorTexture/index").and_then(Value::as_u64) else { continue; };
        let cutoff = match material.get("alphaMode").and_then(Value::as_str) {
            Some("MASK") => Some(material.get("alphaCutoff").and_then(Value::as_f64).unwrap_or(0.5) as f32),
            Some("BLEND") => None,
            _ => continue,
        };
        let entry = cutoffs.entry(index as usize).or_insert(cutoff);
        if *entry != cutoff {
            *entry = None;
        }
    }
    return cutoffs;
}

fn contains(bytes: &[u8], text: &str) -> bool {
    return bytes.windows(text.len()).any(|window| window == text.as_bytes());
}

fn section(root: &BTreeMap<String, Box<RawValue>>, key: &str) -> Result<Vec<Value>, BevyError> {
    let Some(raw) = root.get(key) else { return Ok(Vec::new()); };
    return Ok(serde_json::from_str(raw.get()).map_err(|error| format!("Invalid glTF {key}: {error}"))?);
}

fn set_section(root: &mut BTreeMap<String, Box<RawValue>>, key: &str, values: &[Value]) -> Result<(), BevyError> {
    root.insert(key.to_string(), to_raw_value(values).map_err(|error| format!("Could not write glTF {key}: {error}"))?);
    return Ok(());
}

fn split_glb(bytes: &[u8]) -> Option<Glb<'_>> {
    if bytes.len() < HEADER_LENGTH + CHUNK_HEADER_LENGTH || &bytes[..4] != b"glTF" || read_u32(bytes, 4)? != 2 {
        return None;
    }
    let length = (read_u32(bytes, 8)? as usize).min(bytes.len());
    let mut json = None;
    let mut binary: &[u8] = &[];
    let mut offset = HEADER_LENGTH;
    while offset + CHUNK_HEADER_LENGTH <= length {
        let chunk_length = read_u32(bytes, offset)? as usize;
        let chunk_type = read_u32(bytes, offset + 4)?;
        let end = (offset + CHUNK_HEADER_LENGTH).checked_add(chunk_length)?;
        let chunk = bytes.get(offset + CHUNK_HEADER_LENGTH..end)?;
        if chunk_type == JSON_CHUNK && json.is_none() {
            json = Some(chunk);
        } else if chunk_type == BIN_CHUNK && binary.is_empty() {
            binary = chunk;
        }
        offset = end;
    }
    return Some(Glb { json: json?, binary });
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    return Some(u32::from_le_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?));
}

fn view_data<'a>(views: &[Value], binary: &'a [u8], view: u64) -> Option<&'a [u8]> {
    let view = views.get(view as usize)?;
    if view.get("buffer").and_then(Value::as_u64) != Some(0) {
        return None;
    }
    let start = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let length = view.get("byteLength").and_then(Value::as_u64)? as usize;
    return binary.get(start..start.checked_add(length)?);
}

/// Runs each piece of work in its own task on Bevy's `AsyncComputeTaskPool`
/// and awaits them, so a loading thread never blocks on them.
#[cfg(not(target_arch = "wasm32"))]
async fn run_all<T: Send + 'static>(work: Vec<impl FnOnce() -> T + Send + 'static>) -> Vec<T> {
    let pool = AsyncComputeTaskPool::get();
    let tasks: Vec<_> = work.into_iter().map(|work| pool.spawn(async move { return work(); })).collect();
    let mut results = Vec::with_capacity(tasks.len());
    for task in tasks {
        results.push(task.await);
    }
    return results;
}

#[cfg(target_arch = "wasm32")]
async fn run_all<T: Send + 'static>(work: Vec<impl FnOnce() -> T + Send + 'static>) -> Vec<T> {
    return work.into_iter().map(|work| work()).collect();
}

fn write_glb(root: &BTreeMap<String, Box<RawValue>>, binary: &[u8], appended: &[Vec<u8>], binary_length: usize) -> Result<Vec<u8>, BevyError> {
    let mut json = serde_json::to_vec(root).map_err(|error| format!("Could not write glTF JSON: {error}"))?;
    json.resize(json.len().next_multiple_of(4), b' ');
    let total = HEADER_LENGTH + CHUNK_HEADER_LENGTH + json.len() + CHUNK_HEADER_LENGTH + binary_length;
    let mut bytes = Vec::with_capacity(total);
    bytes.extend_from_slice(b"glTF");
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&(total as u32).to_le_bytes());
    bytes.extend_from_slice(&(json.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&JSON_CHUNK.to_le_bytes());
    bytes.extend_from_slice(&json);
    bytes.extend_from_slice(&(binary_length as u32).to_le_bytes());
    bytes.extend_from_slice(&BIN_CHUNK.to_le_bytes());
    let binary_start = bytes.len();
    bytes.extend_from_slice(binary);
    for data in appended {
        bytes.resize(binary_start + (bytes.len() - binary_start).next_multiple_of(ALIGNMENT), 0);
        bytes.extend_from_slice(data);
    }
    bytes.resize(total, 0);
    return Ok(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sections(gltf: &Value) -> (BTreeMap<String, Box<RawValue>>, Sections) {
        let root: BTreeMap<String, Box<RawValue>> = serde_json::from_value(gltf.clone()).expect("glTF JSON");
        let sections = Sections { textures: section(&root, "textures").expect("textures"), images: section(&root, "images").expect("images"), views: Vec::new(), appended: Vec::new(), binary_length: 0 };
        return (root, sections);
    }

    #[test]
    fn plain_textures_get_jobs_by_usage_and_cutoff() {
        let (root, sections) = sections(&json!({
            "textures": [{"source": 0}, {"source": 1}, {"source": 1, "sampler": 0}, {"source": 2}, {"source": 3}, {"source": 0}],
            "samplers": [{"magFilter": 9729, "minFilter": 9729}],
            "images": [{"mimeType": "image/png", "bufferView": 0}, {"mimeType": "image/png", "bufferView": 1}, {"mimeType": "image/jpeg", "bufferView": 2}, {"mimeType": "image/ktx2", "bufferView": 3}],
            "materials": [
                {"normalTexture": {"index": 0}, "pbrMetallicRoughness": {"baseColorTexture": {"index": 1}}},
                {"alphaMode": "MASK", "alphaCutoff": 0.25, "occlusionTexture": {"index": 1}, "pbrMetallicRoughness": {"baseColorTexture": {"index": 3}, "metallicRoughnessTexture": {"index": 2}}},
                {"pbrMetallicRoughness": {"baseColorTexture": {"index": 4}}, "emissiveTexture": {"index": 5}},
            ],
        }));
        let jobs: Vec<_> = mipmap_jobs(&root, &sections).expect("jobs").into_iter().map(|job| (job.image, job.usage, job.cutoff, job.textures)).collect();
        assert_eq!(jobs, [(0, Usage::Normal, None, vec![0]), (1, Usage::Data, None, vec![1]), (2, Usage::Color, Some(0.25), vec![3]), (0, Usage::Color, None, vec![5])]);
    }

    #[test]
    fn shared_base_colors_keep_one_cutoff_or_none() {
        let material = |mode: &str, cutoff: f64| json!({"alphaMode": mode, "alphaCutoff": cutoff, "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}});
        assert_eq!(alpha_cutoffs(&[material("MASK", 0.5), material("MASK", 0.5)]), HashMap::from([(0, Some(0.5))]));
        assert_eq!(alpha_cutoffs(&[material("MASK", 0.5), material("MASK", 0.3)]), HashMap::from([(0, None)]));
        assert_eq!(alpha_cutoffs(&[material("MASK", 0.5), material("BLEND", 0.5)]), HashMap::from([(0, None)]));
        assert_eq!(alpha_cutoffs(&[material("OPAQUE", 0.5)]), HashMap::new());
    }

    #[test]
    fn glbs_without_plain_or_basisu_textures_stay_as_they_are() {
        let json = br#"{"asset":{"version":"2.0"}}  "#;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"glTF");
        bytes.extend_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(&((HEADER_LENGTH + CHUNK_HEADER_LENGTH + json.len()) as u32).to_le_bytes());
        bytes.extend_from_slice(&(json.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&JSON_CHUNK.to_le_bytes());
        bytes.extend_from_slice(json);
        assert!(bevy::tasks::block_on(rewrite_glb(&bytes, CompressedImageFormats::NONE)).expect("rewrite").is_none());
    }
}
