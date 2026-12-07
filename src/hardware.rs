//! Hardware detection: picks sensible engine defaults for the machine,
//! so the app stays fast on weak laptops and uses all cores on strong ones.

#[derive(Debug, Clone)]
pub struct HardwareProfile {
    pub logical_cores: usize,
    pub avx2: bool,
    pub bmi2: bool,
    pub sse41: bool,
    pub popcnt: bool,
    pub avx512: bool,
}

impl HardwareProfile {
    pub fn detect() -> Self {
        let logical_cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        #[cfg(target_arch = "x86_64")]
        {
            HardwareProfile {
                logical_cores,
                avx2: std::arch::is_x86_feature_detected!("avx2"),
                bmi2: std::arch::is_x86_feature_detected!("bmi2"),
                sse41: std::arch::is_x86_feature_detected!("sse4.1"),
                popcnt: std::arch::is_x86_feature_detected!("popcnt"),
                avx512: std::arch::is_x86_feature_detected!("avx512f")
                    && std::arch::is_x86_feature_detected!("avx512bw"),
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            HardwareProfile {
                logical_cores,
                avx2: false,
                bmi2: false,
                sse41: false,
                popcnt: false,
                avx512: false,
            }
        }
    }

    /// Number of parallel review workers (one engine instance each).
    /// Keeps one core free for the UI.
    pub fn default_workers(&self) -> usize {
        self.logical_cores.saturating_sub(1).clamp(1, 16)
    }

    /// True for machines with 2 cores or less: use shallower defaults.
    pub fn is_low_end(&self) -> bool {
        self.logical_cores <= 2 || !self.popcnt
    }

    /// Best matching official Stockfish Windows build name for this CPU.
    pub fn stockfish_variant(&self) -> &'static str {
        if self.avx2 && self.bmi2 {
            "x86-64-bmi2"
        } else if self.avx2 {
            "x86-64-avx2"
        } else if self.sse41 && self.popcnt {
            "x86-64-sse41-popcnt"
        } else {
            "x86-64"
        }
    }

    pub fn summary(&self) -> String {
        let mut feats = Vec::new();
        if self.avx512 {
            feats.push("AVX-512");
        }
        if self.avx2 {
            feats.push("AVX2");
        }
        if self.bmi2 {
            feats.push("BMI2");
        }
        if self.sse41 {
            feats.push("SSE4.1");
        }
        if self.popcnt {
            feats.push("POPCNT");
        }
        format!(
            "{} logical cores | {} | {}",
            self.logical_cores,
            if feats.is_empty() { "baseline x86-64".to_string() } else { feats.join(" ") },
            if self.is_low_end() { "low-end profile" } else { "standard profile" }
        )
    }
}
