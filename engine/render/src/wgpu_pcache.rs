//! The driver's pipeline cache in a file: where the adapter has
//! wgpu's `PIPELINE_CACHE` feature (Vulkan) the device asks for it, the cache is made from the file's bytes (a stale
//! or foreign file is ignored by the driver: `fallback`), the mesh pipelines are made with it, and
//! [`crate::WgpuRenderer::save_pipeline_cache`] writes it back (a temporary file renamed over the old one). Where the
//! backend has none (DX12, Metal, GL) nothing is written; those drivers keep their own shader caches. It holds
//! compiled shaders only, never content; deleting it costs one slower first race.

use std::path::{Path, PathBuf};

/// An open cache and the file it came from.
pub(super) struct PipelineFile {
    pub(super) cache: wgpu::PipelineCache,
    key: String,
    file: PathBuf,
}

/// The features a device should ask for: `PIPELINE_CACHE` when a file is named and the adapter has it.
pub(super) fn features(adapter: &wgpu::Adapter, file: Option<&Path>) -> wgpu::Features {
    if file.is_some() {
        adapter.features() & wgpu::Features::PIPELINE_CACHE
    } else {
        wgpu::Features::empty()
    }
}

/// The cache for `device` from `file` (None: no file named, or the backend has no such cache).
pub(super) fn open(device: &wgpu::Device, info: &wgpu::AdapterInfo, file: Option<&Path>) -> Option<PipelineFile> {
    let file = file?;
    if !device.features().contains(wgpu::Features::PIPELINE_CACHE) {
        return None;
    }
    let key = wgpu::util::pipeline_cache_key(info)?;
    let data = std::fs::read(file)
        .ok()
        .filter(|d| d.len() > key.len() && d.starts_with(key.as_bytes()));
    // SAFETY: the bytes after the key are what `PipelineCache::get_data` returned on an adapter with this key
    // (written by `save` below); with `fallback` the driver ignores data it does not take.
    let cache = unsafe {
        device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
            label: Some("pipelines"),
            data: data.as_ref().map(|d| &d[key.len()..]),
            fallback: true,
        })
    };
    Some(PipelineFile {
        cache,
        key,
        file: file.to_path_buf(),
    })
}

impl PipelineFile {
    /// Writes the cache back; the bytes written (None: the driver gave nothing, or the write failed).
    pub(super) fn save(&self) -> Option<usize> {
        let data = self.cache.get_data()?;
        let mut out = self.key.clone().into_bytes();
        out.extend_from_slice(&data);
        if let Some(d) = self.file.parent() {
            std::fs::create_dir_all(d).ok()?;
        }
        let tmp = self.file.with_extension("bin.tmp");
        std::fs::write(&tmp, &out).ok()?;
        std::fs::rename(&tmp, &self.file).ok()?;
        Some(out.len())
    }
}
