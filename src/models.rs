//! Model catalog and hardware fit.

use crate::hwprobe::Hardware;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ModelId {
    Base,
    Small,
    Medium,
    LargeV3,
    LargeV3Turbo,
}

pub struct ModelInfo {
    pub id: ModelId,
    pub label: &'static str,
    pub file: &'static str,
    pub sha256: &'static str,
    pub size_bytes: u64,
    pub min_ram_gb: u64,
    pub min_free_disk_gb: f64,
    pub needs_gpu: bool,
    pub min_threads_without_gpu: u32,
    /// Turbo was fine-tuned on transcription only, so it does not translate to English.
    pub translates: bool,
}

pub const CATALOG: [ModelInfo; 5] = [
    ModelInfo {
        id: ModelId::Base,
        label: "Whisper Base",
        file: "ggml-base-q5_1.bin",
        sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
        size_bytes: 59_707_625,
        min_ram_gb: 2,
        min_free_disk_gb: 0.2,
        needs_gpu: false,
        min_threads_without_gpu: 1,
        translates: true,
    },
    ModelInfo {
        id: ModelId::Small,
        label: "Whisper Small",
        file: "ggml-small-q5_1.bin",
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        size_bytes: 190_085_487,
        min_ram_gb: 4,
        min_free_disk_gb: 0.5,
        needs_gpu: false,
        min_threads_without_gpu: 1,
        translates: true,
    },
    ModelInfo {
        id: ModelId::Medium,
        label: "Whisper Medium",
        file: "ggml-medium-q5_0.bin",
        sha256: "19fea4b380c3a618ec4723c3eef2eb785ffba0d0538cf43f8f235e7b3b34220f",
        size_bytes: 539_212_467,
        min_ram_gb: 8,
        min_free_disk_gb: 1.5,
        needs_gpu: false,
        min_threads_without_gpu: 8,
        translates: true,
    },
    ModelInfo {
        id: ModelId::LargeV3,
        label: "Whisper Large v3",
        file: "ggml-large-v3-q5_0.bin",
        sha256: "d75795ecff3f83b5faa89d1900604ad8c780abd5739fae406de19f23ecd98ad1",
        size_bytes: 1_081_140_203,
        min_ram_gb: 16,
        min_free_disk_gb: 2.5,
        needs_gpu: true,
        min_threads_without_gpu: u32::MAX,
        translates: true,
    },
    // Last so the tests' indexes hold; its memory need follows Large v3, which it is cut from.
    ModelInfo {
        id: ModelId::LargeV3Turbo,
        label: "Whisper Large v3 Turbo",
        file: "ggml-large-v3-turbo-q5_0.bin",
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        size_bytes: 574_041_195,
        min_ram_gb: 16,
        min_free_disk_gb: 1.5,
        needs_gpu: true,
        min_threads_without_gpu: u32::MAX,
        translates: false,
    },
];

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Fit {
    pub id: ModelId,
    pub label: String,
    pub size_mb: u64,
    pub supported: bool,
    pub recommended: bool,
    pub downloaded: bool,
    pub sha256: &'static str,
    pub translates: bool,
    pub reasons: Vec<String>,
}

pub fn info(id: ModelId) -> &'static ModelInfo {
    match id {
        ModelId::Base => &CATALOG[0],
        ModelId::Small => &CATALOG[1],
        ModelId::Medium => &CATALOG[2],
        ModelId::LargeV3 => &CATALOG[3],
        ModelId::LargeV3Turbo => &CATALOG[4],
    }
}

pub fn url(id: ModelId) -> String {
    format!(
        "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}",
        info(id).file
    )
}

// The file's Hugging Face page shows the same SHA-256 the download is checked against.
pub const PAGE_PREFIX: &str = "https://huggingface.co/ggerganov/whisper.cpp/blob/main/";

pub fn page_url(id: ModelId) -> String {
    format!("{PAGE_PREFIX}{}", info(id).file)
}

pub fn path(models_dir: &Path, id: ModelId) -> PathBuf {
    models_dir.join(info(id).file)
}

pub fn delete(models_dir: &Path, id: ModelId) -> Result<(), String> {
    crate::download::delete_with_part(&path(models_dir, id))
        .map_err(|e| format!("cannot delete {}: {e}", info(id).label))
}

// Reasons a model does not fit; empty means supported.
fn reasons_against(m: &ModelInfo, hw: &Hardware, downloaded: bool) -> Vec<String> {
    let mut reasons = Vec::new();
    // Unknown RAM or disk blocks everything except the two smallest models.
    let unknown_ok = matches!(m.id, ModelId::Base | ModelId::Small);
    match hw.ram_gb {
        Some(ram) if ram < m.min_ram_gb => {
            reasons.push(format!(
                "Needs {} GB RAM, this PC has {ram} GB",
                m.min_ram_gb
            ));
        }
        None if !unknown_ok => {
            reasons.push(format!(
                "Needs {} GB RAM, this PC's RAM could not be read",
                m.min_ram_gb
            ));
        }
        _ => {}
    }
    if !downloaded {
        match hw.free_disk_gb {
            Some(disk) if disk < m.min_free_disk_gb => {
                reasons.push(format!(
                    "Needs {} GB free disk, this PC has {disk:.1} GB",
                    m.min_free_disk_gb
                ));
            }
            None if !unknown_ok => {
                reasons.push(format!(
                    "Needs {} GB free disk, free space could not be read",
                    m.min_free_disk_gb
                ));
            }
            _ => {}
        }
    }
    // Large on an integrated GPU through Vulkan is unmeasured, so Windows keeps it off for now.
    let windows = hw.os.to_lowercase().contains("windows");
    if m.needs_gpu && (!hw.gpu_accel || windows) {
        let mut reason = String::from("Needs a GPU this app can use");
        if windows {
            reason.push_str("; not yet on Windows");
        }
        reasons.push(reason);
    } else if !m.needs_gpu && !hw.gpu_accel && hw.threads < m.min_threads_without_gpu {
        reasons.push(format!(
            "Needs Apple Silicon or at least {} CPU threads, this PC has {}",
            m.min_threads_without_gpu, hw.threads
        ));
    }
    reasons
}

pub fn evaluate(hw: &Hardware, models_dir: &Path) -> Vec<Fit> {
    let mut fits = Vec::new();
    for m in CATALOG.iter() {
        let downloaded = path(models_dir, m.id).is_file();
        let reasons = reasons_against(m, hw, downloaded);
        fits.push(Fit {
            id: m.id,
            label: m.label.to_string(),
            // MiB, which matches the 181 / 514 / 1031 labels in the spec (Base is 56).
            size_mb: m.size_bytes / (1024 * 1024),
            supported: reasons.is_empty(),
            recommended: false,
            downloaded,
            sha256: m.sha256,
            translates: m.translates,
            reasons,
        });
    }
    // Last supported model under the cap wins; Turbo is skipped since it cannot translate.
    let cap = speed_cap(hw);
    if let Some(best) = fits
        .iter_mut()
        .rev()
        .find(|f| f.supported && f.translates && cap.is_none_or(|c| position(f.id) <= position(c)))
    {
        best.recommended = true;
    }
    fits
}

fn position(id: ModelId) -> usize {
    CATALOG.iter().position(|m| m.id == id).unwrap_or(0)
}

// ponytail: thread count stands in for CPU speed; a one-off timing on first run would be exact.
/// Without a usable GPU, speed decides: a 4-thread CPU takes 4 to 6 s for 11 s of speech with Small, 1 to 1.5 s with Base.
fn speed_cap(hw: &Hardware) -> Option<ModelId> {
    match (hw.gpu_accel, hw.threads) {
        (true, _) => None,
        (false, threads) if threads >= 8 => Some(ModelId::Small),
        (false, _) => Some(ModelId::Base),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hwprobe::Hardware;
    fn hw(ram: Option<u64>, threads: u32, gpu: bool, disk: Option<f64>) -> Hardware {
        Hardware {
            os: "x".into(),
            arch: if gpu {
                "aarch64".into()
            } else {
                "x86_64".into()
            },
            cpu: "c".into(),
            threads,
            ram_gb: ram,
            gpu: "-".into(),
            gpu_accel: gpu,
            free_disk_gb: disk,
            cpu_missing: Vec::new(),
        }
    }
    fn fits(h: &Hardware) -> Vec<Fit> {
        evaluate(h, &std::env::temp_dir().join("lstt-no-models"))
    }
    #[test]
    fn m4_pro_gets_large_recommended() {
        let f = fits(&hw(Some(24), 12, true, Some(400.0)));
        assert!(f.iter().all(|x| x.supported));
        assert_eq!(
            f.iter()
                .filter(|x| x.recommended)
                .map(|x| x.id)
                .collect::<Vec<_>>(),
            vec![ModelId::LargeV3]
        );
    }
    #[test]
    fn windows_8gb_quad_core_gets_base_recommended_and_small_still_offered() {
        let f = fits(&hw(Some(8), 4, false, Some(100.0)));
        assert!(f[0].supported && f[0].recommended);
        assert!(f[1].supported && !f[1].recommended);
        assert!(!f[2].supported && f[2].reasons.iter().any(|r| r.contains("8 CPU threads")));
        assert!(!f[3].supported && f[3].reasons.iter().any(|r| r.contains("16 GB RAM")));
        assert!(f[3].reasons.iter().any(|r| r.contains("GPU")));
    }
    #[test]
    fn windows_gpu_lifts_medium_but_not_large() {
        let mut h = hw(Some(32), 4, true, Some(400.0));
        h.os = "Windows".into();
        let f = fits(&h);
        assert!(
            f[2].supported,
            "a Vulkan GPU replaces the 8-thread CPU floor for Medium"
        );
        assert!(
            !f[3].supported
                && f[3]
                    .reasons
                    .iter()
                    .any(|r| r.contains("not yet on Windows"))
        );
    }
    #[test]
    fn mac_gpu_still_gets_large() {
        let mut h = hw(Some(24), 12, true, Some(400.0));
        h.os = "macOS".into();
        assert!(fits(&h)[2].supported);
    }
    #[test]
    fn low_disk_blocks_download() {
        let f = fits(&hw(Some(32), 16, true, Some(1.0)));
        assert!(!f[3].supported && f[3].reasons.iter().any(|r| r.contains("free disk")));
    }
    #[test]
    fn unknown_ram_is_not_treated_as_zero() {
        let f = fits(&hw(None, 8, true, Some(100.0)));
        assert!(
            f[1].supported,
            "small must stay usable when RAM could not be read"
        );
    }
    #[test]
    fn urls_are_pinned_https_huggingface() {
        for m in CATALOG.iter() {
            assert!(
                url(m.id).starts_with("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/")
            );
            assert_eq!(m.sha256.len(), 64);
        }
    }
    #[test]
    fn pages_are_the_same_files_on_huggingface() {
        for m in CATALOG.iter() {
            assert_eq!(page_url(m.id), format!("{PAGE_PREFIX}{}", m.file));
            assert_eq!(url(m.id).replace("/resolve/", "/blob/"), page_url(m.id));
        }
    }
    #[test]
    fn delete_removes_only_that_model() {
        let dir = std::env::temp_dir().join(format!("lstt-delete-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(path(&dir, ModelId::Small), b"x").unwrap();
        std::fs::write(path(&dir, ModelId::Medium), b"x").unwrap();
        delete(&dir, ModelId::Medium).unwrap();
        assert!(path(&dir, ModelId::Small).is_file());
        assert!(!path(&dir, ModelId::Medium).exists());
        assert!(delete(&dir, ModelId::Medium).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn delete_also_clears_a_cancelled_downloads_part_file() {
        let dir = std::env::temp_dir().join(format!("lstt-delete-part-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join(format!("{}.part", info(ModelId::Medium).file));
        std::fs::write(&part, b"half").unwrap();
        delete(&dir, ModelId::Medium).unwrap();
        assert!(!part.exists());
        std::fs::write(path(&dir, ModelId::Small), b"x").unwrap();
        std::fs::write(
            dir.join(format!("{}.part", info(ModelId::Small).file)),
            b"y",
        )
        .unwrap();
        delete(&dir, ModelId::Small).unwrap();
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn unknown_ram_and_disk_block_medium_and_large() {
        let f = fits(&hw(None, 12, true, None));
        assert!(f[1].supported && !f[2].supported && !f[3].supported);
    }
    #[test]
    fn downloaded_model_skips_disk_check_and_is_flagged() {
        let dir = std::env::temp_dir().join(format!("lstt-have-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(path(&dir, ModelId::Small), b"x").unwrap();
        let f = evaluate(&hw(Some(8), 4, false, Some(0.1)), &dir);
        assert!(f[1].downloaded && f[1].supported);
        assert!(!f[2].downloaded);
    }
    #[test]
    fn size_mb_matches_spec_labels() {
        let f = fits(&hw(Some(24), 12, true, Some(400.0)));
        assert_eq!(
            f.iter().map(|x| x.size_mb).collect::<Vec<_>>(),
            vec![56, 181, 514, 1031, 547]
        );
    }
    #[test]
    fn info_finds_each_catalog_entry_by_its_own_id() {
        for m in CATALOG.iter() {
            assert_eq!(info(m.id).id, m.id);
        }
    }
    #[test]
    fn base_fits_a_2_gb_pc_that_small_does_not() {
        let f = fits(&hw(Some(2), 2, false, Some(10.0)));
        assert!(f[0].supported && f[0].recommended && f[0].id == ModelId::Base);
        assert!(!f[1].supported && f[1].reasons.iter().any(|r| r.contains("4 GB RAM")));
    }
    #[test]
    fn unknown_ram_keeps_base_usable() {
        assert!(fits(&hw(None, 2, false, None))[0].supported);
    }
    #[test]
    fn a_fast_cpu_without_gpu_gets_small_not_medium() {
        let f = fits(&hw(Some(32), 16, false, Some(400.0)));
        assert!(f[2].supported && !f[2].recommended, "Medium stays offered");
        assert!(f[1].recommended && f[1].id == ModelId::Small);
    }
    #[test]
    fn a_gpu_still_gets_the_largest_supported() {
        let f = fits(&hw(Some(16), 4, true, Some(400.0)));
        assert!(f[3].supported && f[3].recommended);
    }
    #[test]
    fn turbo_follows_large_v3_fit_but_is_never_recommended() {
        let f = fits(&hw(Some(24), 12, true, Some(400.0)));
        assert!(f[4].id == ModelId::LargeV3Turbo && f[4].supported && !f[4].recommended);
        assert!(!f[4].translates && f.iter().take(4).all(|x| x.translates));
        let small = fits(&hw(Some(8), 12, true, Some(400.0)));
        assert!(!small[4].supported && small[4].reasons.iter().any(|r| r.contains("16 GB RAM")));
        let mut win = hw(Some(32), 4, true, Some(400.0));
        win.os = "Windows".into();
        assert!(fits(&win)[4]
            .reasons
            .iter()
            .any(|r| r.contains("not yet on Windows")));
    }
    #[test]
    fn turbo_id_is_large_v3_turbo_on_the_wire() {
        let id = serde_json::to_value(ModelId::LargeV3Turbo).unwrap();
        assert_eq!(id, "large-v3-turbo");
        let back: ModelId = serde_json::from_value(id).unwrap();
        assert_eq!(back, ModelId::LargeV3Turbo);
    }
    #[test]
    fn turbo_alone_on_a_tight_disk_is_still_not_recommended() {
        let f = fits(&hw(Some(24), 12, true, Some(2.0)));
        assert!(!f[3].supported && f[4].supported && !f[4].recommended);
        assert!(f[2].recommended);
    }
}
