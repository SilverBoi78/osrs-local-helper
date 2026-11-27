//! What the computer has to run models with, and how much memory a model
//! can use. Works on Linux, Windows and macOS through `sysinfo`.

use serde::Serialize;

/// Binary gigabytes, the unit GPU and RAM sizes are sold in (a "16 GB" card).
const GB: f64 = 1024.0 * 1024.0 * 1024.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuInfo {
    pub name: String,
    pub vendor: Option<String>,
    /// Dedicated video memory in GB. `None` when shared with the system
    /// (Apple Silicon, most integrated GPUs) or unknown.
    pub vram_gb: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Accelerator {
    /// A graphics card with its own memory.
    DedicatedGpu,
    /// Apple Silicon: the GPU shares fast unified memory.
    UnifiedMemory,
    /// No usable GPU found; models run on the processor.
    Cpu,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub gpus: Vec<GpuInfo>,
    pub ram_gb: f64,
    pub accelerator: Accelerator,
    /// Memory a model can use, in GB.
    pub budget_gb: f64,
    /// One plain sentence for the UI, e.g. "AMD Radeon RX 9070 XT with 16 GB".
    pub summary: String,
}

/// Dedicated cards smaller than this are treated as integrated graphics.
const MIN_DEDICATED_GB: f64 = 3.0;

/// Look at the GPUs and memory in this computer.
pub fn detect() -> Hardware {
    let ram_gb = sysinfo::System::new()
        .map(|mut sys| {
            sys.refresh_memory();
            sys.total_memory() as f64 / GB
        })
        .unwrap_or_default();

    let gpus = sysinfo::Gpus::new_with_refreshed_list()
        .map(|list| {
            list.iter()
                .map(|g| GpuInfo {
                    name: friendly_name(g.vendor(), g.model().unwrap_or("Unknown GPU")),
                    vendor: g.vendor().map(str::to_string),
                    vram_gb: g.total_memory().map(|b| b as f64 / GB),
                })
                .collect()
        })
        .unwrap_or_default();

    let apple_silicon = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    classify(gpus, ram_gb, apple_silicon)
}

/// Decide the memory budget. Split out from [`detect`] so it can be tested.
pub fn classify(gpus: Vec<GpuInfo>, ram_gb: f64, apple_silicon: bool) -> Hardware {
    let best = gpus
        .iter()
        .filter(|g| g.vram_gb.is_some_and(|v| v >= MIN_DEDICATED_GB))
        .max_by(|a, b| {
            a.vram_gb
                .partial_cmp(&b.vram_gb)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .cloned();

    let (accelerator, budget_gb, summary) = if let Some(gpu) = best {
        let vram = gpu.vram_gb.unwrap_or_default();
        (
            Accelerator::DedicatedGpu,
            vram,
            format!("{} with {} GB", gpu.name, round_gb(vram)),
        )
    } else if apple_silicon {
        // macOS lets the GPU use roughly two thirds of unified memory.
        let name = gpus
            .first()
            .map(|g| g.name.clone())
            .unwrap_or_else(|| "Apple Silicon".into());
        (
            Accelerator::UnifiedMemory,
            ram_gb * 0.65,
            format!("{name} with {} GB unified memory", round_gb(ram_gb)),
        )
    } else {
        // On the processor, keep models small so answers stay usable.
        let budget = if ram_gb >= 16.0 { 4.0 } else { 0.0 };
        (
            Accelerator::Cpu,
            budget,
            format!(
                "No dedicated GPU found; models will run on the processor ({} GB RAM)",
                round_gb(ram_gb)
            ),
        )
    };

    Hardware {
        gpus,
        ram_gb,
        accelerator,
        budget_gb,
        summary,
    }
}

/// Turn PCI database names like "Navi 48 [Radeon RX 9070/9070 XT/9070 GRE]"
/// into "AMD Radeon RX 9070/9070 XT/9070 GRE". NVIDIA and Apple names are
/// already readable and pass through.
pub fn friendly_name(vendor: Option<&str>, model: &str) -> String {
    let model = model.trim();
    let product = match (model.find('['), model.rfind(']')) {
        (Some(start), Some(end)) if start < end => &model[start + 1..end],
        _ => model,
    };
    let brand = vendor.map(str::to_ascii_lowercase).and_then(|v| {
        if v.contains("amd") || v.contains("advanced micro") {
            Some("AMD")
        } else if v.contains("nvidia") {
            Some("NVIDIA")
        } else if v.contains("intel") {
            Some("Intel")
        } else {
            None
        }
    });
    match brand {
        Some(b)
            if !product
                .to_ascii_lowercase()
                .starts_with(&b.to_ascii_lowercase()) =>
        {
            format!("{b} {product}")
        }
        _ => product.to_string(),
    }
}

fn round_gb(gb: f64) -> u64 {
    // Marketing sizes: 15.9 GiB-ish readings should say 16.
    gb.round() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu(name: &str, vram: Option<f64>) -> GpuInfo {
        GpuInfo {
            name: name.into(),
            vendor: None,
            vram_gb: vram,
        }
    }

    #[test]
    fn dedicated_gpu_sets_the_budget() {
        let hw = classify(
            vec![
                gpu("AMD Radeon iGPU", Some(0.5)),
                gpu("AMD Radeon RX 9070 XT", Some(17.1)),
            ],
            32.0,
            false,
        );
        assert_eq!(hw.accelerator, Accelerator::DedicatedGpu);
        assert_eq!(hw.summary, "AMD Radeon RX 9070 XT with 17 GB");
        assert!(hw.budget_gb > 16.0);
    }

    #[test]
    fn apple_silicon_uses_unified_memory() {
        let hw = classify(vec![gpu("Apple M3 Pro", None)], 36.0, true);
        assert_eq!(hw.accelerator, Accelerator::UnifiedMemory);
        assert!((hw.budget_gb - 23.4).abs() < 0.01);
    }

    #[test]
    fn no_gpu_falls_back_to_cpu() {
        let hw = classify(vec![gpu("Intel UHD Graphics", None)], 16.0, false);
        assert_eq!(hw.accelerator, Accelerator::Cpu);
        assert_eq!(hw.budget_gb, 4.0);
        assert_eq!(classify(vec![], 8.0, false).budget_gb, 0.0);
    }

    #[test]
    fn names_are_tidied() {
        let amd = "Advanced Micro Devices, Inc. [AMD/ATI]";
        assert_eq!(
            friendly_name(Some(amd), "Navi 48 [Radeon RX 9070/9070 XT/9070 GRE]"),
            "AMD Radeon RX 9070/9070 XT/9070 GRE"
        );
        assert_eq!(
            friendly_name(Some("NVIDIA Corporation"), "NVIDIA GeForce RTX 4070"),
            "NVIDIA GeForce RTX 4070"
        );
        assert_eq!(friendly_name(None, "Apple M3 Pro"), "Apple M3 Pro");
    }

    /// Prints what this machine reports. Run with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn show_this_machine() {
        println!("{:#?}", detect());
    }
}
