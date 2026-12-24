//! GPU capability classification and runtime frame-budget guard for adaptive glass quality.
//!
//! Low-end mobile GPUs (e.g. Mali-G52 MC2, 1-core Mali-G57 MP1, Adreno 610, PowerVR GE8320)
//! and software renderers can run flat UI at 90–120 Hz effortlessly on Cortex-A75+, but lack
//! the fragment fillrate for full multi-pass refractive Liquid Glass. `GlassTier` lets the
//! renderer scale cleanly across three visual tiers:
//! - `Full`: complete Liquid Glass (adaptive capture, 9-tap Gaussian blur, optical refraction,
//!   8-tap Vogel frost, specular rim, press glow).
//! - `Lite`: 1/8-res scissored capture + 5-tap blur + single-tap frosted glass with the exact
//!   same specular rim, bevel, and press glow (~5–8× cheaper than `Full`).
//! - `Fake`: zero offscreen captures and zero blurs — translucent specular glass with a soft
//!   vertical sheen, directional rim light, bevel, and press glow inside the single main pass.

/// Effective rendering tier for Modern Liquid Glass surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum GlassTier {
    /// Zero offscreen passes and zero blurs: translucent specular glass in the main pass.
    Fake = 0,
    /// Ultra-lite 1/8-res scissored blur + 1-tap frosted sample + specular rim & press glow.
    Lite = 1,
    /// Complete Liquid Glass (adaptive capture, 9-tap blur, optical refraction, Vogel frost).
    #[default]
    Full = 2,
}

impl GlassTier {
    pub fn as_str(self) -> &'static str {
        match self {
            GlassTier::Fake => "fast",
            GlassTier::Lite => "lite",
            GlassTier::Full => "full",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "fast" | "fake" => Some(GlassTier::Fake),
            "lite" => Some(GlassTier::Lite),
            "full" => Some(GlassTier::Full),
            _ => None,
        }
    }

    /// Next lighter tier when sustained scrolling misses the display's refresh budget.
    pub fn step_down(self) -> Option<Self> {
        match self {
            GlassTier::Full => Some(GlassTier::Lite),
            GlassTier::Lite => Some(GlassTier::Fake),
            GlassTier::Fake => None,
        }
    }
}

/// Extracts the first 3-digit integer appearing at or after `needle` in a lowercase string.
fn parse_model_num(lower: &str, needle: &str) -> Option<u32> {
    let idx = lower.find(needle)?;
    let rest = &lower[idx + needle.len()..];
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() && !bytes[i].is_ascii_digit() {
        i += 1;
    }
    let start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == start {
        return None;
    }
    rest[start..i].parse::<u32>().ok()
}

/// Classifies a GPU from `wgpu::AdapterInfo` metadata at startup.
///
/// Conservative toward quality on unknown hardware (`Full`), relying on [AutoTierGuard] to
/// step down cleanly if an unrecognized chip or hidden 1-core Mali variant cannot hold its
/// refresh rate during sustained scrolling.
pub fn classify_gpu(name: &str, is_cpu: bool, is_discrete: bool) -> GlassTier {
    if is_cpu {
        return GlassTier::Fake;
    }
    if is_discrete {
        return GlassTier::Full;
    }
    let l = name.to_ascii_lowercase();

    // Software rasterizers that some drivers report as Other/Integrated.
    if l.contains("swiftshader")
        || l.contains("llvmpipe")
        || l.contains("lavapipe")
        || l.contains("basic render")
        || l.contains("softpipe")
    {
        return GlassTier::Fake;
    }

    // Apple Silicon (iOS A-series / macOS M-series) easily holds full Liquid Glass at 120 Hz.
    if l.contains("apple") {
        return GlassTier::Full;
    }

    // Ultra-low-end mobile / embedded GPUs.
    if l.contains("powervr")
        || l.contains("rogue")
        || l.contains("img ")
        || l.contains("bxm")
        || l.contains("vivante")
        || l.contains("videocore")
        || l.contains("v3d")
    {
        return GlassTier::Fake;
    }

    // Qualcomm Adreno: 620+/7xx/8xx handle Full; 520..=540 & 610..=619 -> Lite; <520 -> Fake.
    if l.contains("adreno") {
        if let Some(n) = parse_model_num(&l, "adreno") {
            if n < 520 {
                return GlassTier::Fake;
            }
            if (520..=540).contains(&n) || (610..=619).contains(&n) {
                return GlassTier::Lite;
            }
            return GlassTier::Full;
        }
        return GlassTier::Full;
    }

    // ARM Immortalis (flagship ray-tracing tier) always runs Full.
    if l.contains("immortalis") {
        return GlassTier::Full;
    }

    // ARM Mali:
    // - Mali-400/450, Mali-Txxx, Mali-G31, Mali-G51, or explicit MP1/MC1 G52/G57 -> Fake
    // - Mali-G52, Mali-G57, Mali-G68, Mali-G71, Mali-G72 -> Lite (runtime guard drops 1-core G57 to Fake)
    // - Mali-G76/G77/G78/G610/G615/G710/G715/G720/G925 -> Full
    if l.contains("mali") {
        if l.contains("mali-4") || l.contains("mali 4") || l.contains("mali-t") || l.contains("mali t") {
            return GlassTier::Fake;
        }
        if let Some(g) = parse_model_num(&l, "g") {
            if g <= 51 {
                return GlassTier::Fake;
            }
            let single_core = l.contains("mp1") || l.contains("mc1");
            if matches!(g, 52 | 57) && single_core {
                return GlassTier::Fake;
            }
            if matches!(g, 52 | 57 | 68 | 71 | 72) {
                return GlassTier::Lite;
            }
            return GlassTier::Full;
        }
        return GlassTier::Lite;
    }

    // Intel integrated GPUs: Iris / Xe / Arc / UHD 7xx -> Full; older HD / UHD 6xx -> Lite.
    if l.contains("intel") {
        if l.contains("iris") || l.contains("arc") || l.contains("xe") {
            return GlassTier::Full;
        }
        if let Some(n) = parse_model_num(&l, "uhd") {
            return if n >= 700 { GlassTier::Full } else { GlassTier::Lite };
        }
        if l.contains("hd graphics") || l.contains("uhd graphics") {
            return GlassTier::Lite;
        }
        return GlassTier::Full;
    }

    // Modern AMD integrated GPUs (Radeon Vega / RDNA).
    if l.contains("radeon") || l.contains("nvidia") || l.contains("geforce") {
        return GlassTier::Full;
    }

    GlassTier::Full
}

/// Runtime frame-budget safety net for `Auto` glass quality.
///
/// Watches steady scrolling frames (ignoring the first 12 frames of every scroll so mobile GPU
/// DVFS clock ramp-up never causes a false downgrade, and ignoring >80 ms one-off I/O spikes).
/// If ≥35% of 90 steady scrolling frames exceed `1.28 × refresh_period`, steps down one tier.
#[derive(Clone, Debug)]
pub struct AutoTierGuard {
    tier: GlassTier,
    budget_ms: f32,
    warmup: u32,
    steady: u32,
    missed: u32,
}

impl AutoTierGuard {
    const WARMUP_FRAMES: u32 = 12;
    const WINDOW_FRAMES: u32 = 90;
    const MISS_PCT: u32 = 35;
    const BUDGET_SLACK: f32 = 1.28;
    const MAX_SAMPLE_MS: f32 = 80.0;

    pub fn new(initial: GlassTier, refresh_hz: f32) -> Self {
        Self {
            tier: initial,
            budget_ms: Self::hz_to_budget(refresh_hz),
            warmup: 0,
            steady: 0,
            missed: 0,
        }
    }

    fn hz_to_budget(refresh_hz: f32) -> f32 {
        let hz = if refresh_hz.is_finite() && refresh_hz >= 24.0 { refresh_hz.min(360.0) } else { 60.0 };
        1000.0 / hz
    }

    pub fn set_refresh_hz(&mut self, refresh_hz: f32) {
        self.budget_ms = Self::hz_to_budget(refresh_hz);
    }

    pub fn set_tier(&mut self, tier: GlassTier) {
        self.tier = tier;
        self.warmup = 0;
        self.steady = 0;
        self.missed = 0;
    }

    pub fn tier(&self) -> GlassTier {
        self.tier
    }

    /// Feeds one presented frame interval (`frame_ms`) and whether the user is actively dragging
    /// or coasting (`scrolling`). Returns `Some(new_tier)` when the guard steps down.
    pub fn observe(&mut self, frame_ms: f32, scrolling: bool) -> Option<GlassTier> {
        if !scrolling {
            self.warmup = 0;
            return None;
        }
        if self.tier == GlassTier::Fake {
            return None;
        }
        if !frame_ms.is_finite() || frame_ms <= 0.0 || frame_ms > Self::MAX_SAMPLE_MS {
            return None;
        }
        if self.warmup < Self::WARMUP_FRAMES {
            self.warmup += 1;
            return None;
        }
        self.steady += 1;
        if frame_ms > self.budget_ms * Self::BUDGET_SLACK {
            self.missed += 1;
        }
        if self.steady < Self::WINDOW_FRAMES {
            return None;
        }
        let stepped = if self.missed * 100 >= self.steady * Self::MISS_PCT {
            if let Some(next) = self.tier.step_down() {
                self.tier = next;
                Some(next)
            } else {
                None
            }
        } else {
            None
        };
        self.steady = 0;
        self.missed = 0;
        if stepped.is_some() {
            self.warmup = 0;
        }
        stepped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_mobile_and_desktop_gpus() {
        // Software / CPU renderers
        assert_eq!(classify_gpu("Microsoft Basic Render Driver", true, false), GlassTier::Fake);
        assert_eq!(classify_gpu("llvmpipe (LLVM 15.0)", true, false), GlassTier::Fake);
        assert_eq!(classify_gpu("SwiftShader Device", false, false), GlassTier::Fake);

        // Discrete desktop GPUs
        assert_eq!(classify_gpu("NVIDIA GeForce RTX 3080", false, true), GlassTier::Full);
        assert_eq!(classify_gpu("AMD Radeon RX 6800", false, true), GlassTier::Full);

        // Apple Silicon
        assert_eq!(classify_gpu("Apple M2", false, false), GlassTier::Full);
        assert_eq!(classify_gpu("Apple A18 Pro GPU", false, false), GlassTier::Full);

        // Qualcomm Adreno
        assert_eq!(classify_gpu("Adreno (TM) 530", false, false), GlassTier::Lite);
        assert_eq!(classify_gpu("Adreno (TM) 540", false, false), GlassTier::Lite);
        assert_eq!(classify_gpu("Adreno (TM) 740", false, false), GlassTier::Full);
        assert_eq!(classify_gpu("Adreno (TM) 610", false, false), GlassTier::Lite);
        assert_eq!(classify_gpu("Adreno (TM) 619", false, false), GlassTier::Lite);
        assert_eq!(classify_gpu("Adreno (TM) 506", false, false), GlassTier::Fake);

        // ARM Mali & PowerVR
        assert_eq!(classify_gpu("Mali-G52 MC2", false, false), GlassTier::Lite);
        assert_eq!(classify_gpu("Mali-G57", false, false), GlassTier::Lite);
        assert_eq!(classify_gpu("Mali-G57 MP1", false, false), GlassTier::Fake);
        assert_eq!(classify_gpu("Mali-G31", false, false), GlassTier::Fake);
        assert_eq!(classify_gpu("Mali-T880", false, false), GlassTier::Fake);
        assert_eq!(classify_gpu("Mali-G78 MP14", false, false), GlassTier::Full);
        assert_eq!(classify_gpu("Mali-G715", false, false), GlassTier::Full);
        assert_eq!(classify_gpu("Immortalis-G715", false, false), GlassTier::Full);
        assert_eq!(classify_gpu("PowerVR Rogue GE8320", false, false), GlassTier::Fake);

        // Intel iGPU
        assert_eq!(classify_gpu("Intel(R) UHD Graphics 620", false, false), GlassTier::Lite);
        assert_eq!(classify_gpu("Intel(R) Iris(R) Xe Graphics", false, false), GlassTier::Full);
    }

    #[test]
    fn guard_ignores_dvfs_warmup_and_outliers() {
        let mut g = AutoTierGuard::new(GlassTier::Full, 120.0);
        // 10 slow DVFS warmup frames every scroll should never downgrade.
        for _ in 0..20 {
            for _ in 0..10 {
                assert_eq!(g.observe(22.0, true), None);
            }
            for _ in 0..30 {
                assert_eq!(g.observe(8.35, true), None);
            }
            // One-off 120 ms page decode spike ignored.
            assert_eq!(g.observe(120.0, true), None);
            assert_eq!(g.observe(8.35, false), None);
        }
        assert_eq!(g.tier(), GlassTier::Full);
    }

    #[test]
    fn guard_steps_down_on_sustained_missed_budget() {
        let mut g = AutoTierGuard::new(GlassTier::Full, 120.0);
        // Warmup
        for _ in 0..12 {
            assert_eq!(g.observe(16.0, true), None);
        }
        // 90 steady frames at ~16 ms on a 120 Hz screen -> steps down to Lite.
        let mut stepped = None;
        for _ in 0..90 {
            if let Some(t) = g.observe(16.0, true) {
                stepped = Some(t);
            }
        }
        assert_eq!(stepped, Some(GlassTier::Lite));
        assert_eq!(g.tier(), GlassTier::Lite);

        // Still struggling in Lite -> steps down to Fake.
        for _ in 0..12 {
            assert_eq!(g.observe(15.0, true), None);
        }
        let mut stepped2 = None;
        for _ in 0..90 {
            if let Some(t) = g.observe(15.0, true) {
                stepped2 = Some(t);
            }
        }
        assert_eq!(stepped2, Some(GlassTier::Fake));
        assert_eq!(g.tier(), GlassTier::Fake);
    }
}
