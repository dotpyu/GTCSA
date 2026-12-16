//! Bounded, allocation-free frame diagnostics for the W0 performance pass.
//!
//! The module owns no world state and never formats, allocates or writes to disk
//! while recording. A host loop records one [`FrameSample`] per *render* frame
//! (all fixed simulation steps inside that frame are attributed to it) and asks
//! for a [`Summary`] only when `--stats` (or an explicit diagnostics flag) is
//! about to print.
//!
//! The design follows the v0.2.5 patch plan (W0): rolling percentiles instead of
//! a 120-frame average, a small overwriting hitch ring for frames over
//! 50/100/200 ms, per-stage CPU timings and event counters that explain a hitch.
//!
//! Storage is two fixed-size ring buffers; recording is a handful of float adds.

use std::fmt;
use std::time::{Duration, Instant};

/// Ring capacity of frame samples (~17 s at 60 fps, ~34 s at 30 fps).
pub const FRAME_HISTORY_CAP: usize = 1024;
/// Rolling window used for p50/p95/p99 and stage percentiles.
pub const PERCENTILE_WINDOW: usize = 512;
/// Ring capacity of the hitch log. Oldest entry is overwritten.
pub const HITCH_CAP: usize = 64;

/// A frame at or above this many milliseconds is logged as a hitch.
pub const HITCH_50_MS: f32 = 50.0;
/// A frame at or above this many milliseconds is logged as a severe hitch.
pub const HITCH_100_MS: f32 = 100.0;
/// A frame at or above this many milliseconds is logged as a stall.
pub const HITCH_200_MS: f32 = 200.0;

/// CPU stages measured by the host loop. A stage may be entered more than once
/// per frame (fixed simulation runs several steps); durations accumulate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Stage {
    /// All fixed simulation steps in this frame (`step_simulation`).
    FixedSimulation,
    /// `step_ambient_traffic` / `AmbientTrafficPool::update`.
    Traffic,
    /// Bot spawning and reconciliation (`sync_gta_gang_spawns`, `sync_gta_response`).
    Bots,
    /// Vehicle registry activation and vehicle physics.
    Vehicles,
    /// City/chunk residency and streaming work.
    CityChunks,
    /// Audio listener update and `AudioSystem::update`.
    Audio,
    /// Render command encoding and queue submission.
    RenderSubmit,
    /// Profile/persist flush (`flush_gta_profile`) — event-driven disk write.
    Persist,
    /// Blocking wait on acquire/present/frame cap. Not a GPU verdict on its own.
    PresentWait,
}

impl Stage {
    /// Number of instruments stages.
    pub const COUNT: usize = 9;

    /// Every stage in report order.
    pub const ALL: [Stage; Self::COUNT] = [
        Stage::FixedSimulation,
        Stage::Traffic,
        Stage::Bots,
        Stage::Vehicles,
        Stage::CityChunks,
        Stage::Audio,
        Stage::RenderSubmit,
        Stage::Persist,
        Stage::PresentWait,
    ];

    /// Stable index into [`FrameSample::stage_ms`].
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Short label used by [`PerfDiagnostics::write_report`].
    pub const fn label(self) -> &'static str {
        match self {
            Stage::FixedSimulation => "sim",
            Stage::Traffic => "traffic",
            Stage::Bots => "bots",
            Stage::Vehicles => "vehicles",
            Stage::CityChunks => "city",
            Stage::Audio => "audio",
            Stage::RenderSubmit => "submit",
            Stage::Persist => "persist",
            Stage::PresentWait => "present",
        }
    }
}

/// Monotonic per-frame event counters. `u64` so byte counters fit and a long
/// soak cannot overflow; additions saturate instead of wrapping.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameCounters {
    /// Candidate lanes examined by `AmbientTrafficPool::try_spawn` refills.
    pub traffic_spawn_attempts: u64,
    /// Refill attempts that produced no vehicle (culled, spaced, no lane).
    pub traffic_spawn_rejections: u64,
    /// Ambient vehicles actually inserted by the pool.
    pub traffic_spawned: u64,
    /// Ambient vehicles recycled (despawned out of range or invalid lane).
    pub traffic_recycled: u64,
    /// Bots created (gang spawns, police crew, reinforcements).
    pub bots_spawned: u64,
    /// Bots removed or retired in this frame.
    pub bots_removed: u64,
    /// Registry vehicle activations (`VehicleRegistry::activate_nearby`).
    pub vehicle_activations: u64,
    /// `TextureResidency::uploads_total` delta.
    pub residency_uploads: u64,
    /// Bytes uploaded to the GPU by texture residency.
    pub residency_upload_bytes: u64,
    /// `TextureResidency::evictions_total` delta.
    pub residency_evictions: u64,
    /// Impact/FX particles created.
    pub particles_created: u64,
}

/// Instantaneous per-frame gauges (cheap `u32` snapshots, no scanning).
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameGauges {
    /// Active ambient traffic vehicles.
    pub traffic_vehicles: u32,
    /// Live bots.
    pub bots_alive: u32,
    /// Resident/streamed city chunks.
    pub chunks_resident: u32,
    /// Particles alive in the effect systems.
    pub particles_alive: u32,
    /// World draw commands submitted.
    pub world_draws: u32,
    /// Draw commands that survived culling.
    pub visible_draws: u32,
}

/// Monotonic counters addressable by [`PerfDiagnostics::add`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counter {
    TrafficSpawnAttempts,
    TrafficSpawnRejections,
    TrafficSpawned,
    TrafficRecycled,
    BotsSpawned,
    BotsRemoved,
    VehicleActivations,
    ResidencyUploads,
    ResidencyUploadBytes,
    ResidencyEvictions,
    ParticlesCreated,
}

/// Instantaneous gauges addressable by [`PerfDiagnostics::set_gauge`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gauge {
    TrafficVehicles,
    BotsAlive,
    ChunksResident,
    ParticlesAlive,
    WorldDraws,
    VisibleDraws,
}

/// One render frame. `stage_ms` sums every entry into that stage in this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameSample {
    /// Monotonic render-frame index since the last [`PerfDiagnostics::reset_window`].
    pub frame_index: u64,
    /// Wall-clock frame time (the value the host already computes per frame).
    pub frame_ms: f32,
    /// Fixed simulation steps executed inside this frame.
    pub sim_steps: u16,
    /// Per-stage CPU milliseconds, indexed by [`Stage::index`].
    pub stage_ms: [f32; Stage::COUNT],
    /// Event counters at the end of this frame.
    pub counters: FrameCounters,
    /// Instantaneous gauges at the end of this frame.
    pub gauges: FrameGauges,
}

impl FrameSample {
    /// Stage duration in milliseconds.
    pub fn stage(&self, stage: Stage) -> f32 {
        self.stage_ms[stage.index()]
    }

    /// True when the frame crossed the hitch threshold.
    pub fn is_hitch(&self) -> bool {
        self.frame_ms >= HITCH_50_MS
    }
}

/// Distribution of one value series over the rolling window.
#[derive(Clone, Copy, Debug, Default)]
pub struct Distribution {
    /// Samples considered (bounded by [`PERCENTILE_WINDOW`]).
    pub samples: usize,
    pub mean_ms: f32,
    pub p50_ms: f32,
    pub p95_ms: f32,
    pub p99_ms: f32,
    pub max_ms: f32,
}

/// Per-stage distribution for the rolling window.
#[derive(Clone, Copy, Debug, Default)]
pub struct StageDistribution {
    pub mean_ms: f32,
    pub p95_ms: f32,
    pub max_ms: f32,
}

/// Snapshot produced on demand for `--stats`/diagnostics output.
#[derive(Clone, Copy, Debug, Default)]
pub struct Summary {
    /// Frames recorded since the last reset.
    pub frames: u64,
    /// Rolling frame-time distribution.
    pub window: Distribution,
    /// Rolling per-stage distribution, indexed by [`Stage::index`].
    pub stages: [StageDistribution; Stage::COUNT],
    /// Frames at or above 50 ms.
    pub over_50: u64,
    /// Frames at or above 100 ms.
    pub over_100: u64,
    /// Frames at or above 200 ms.
    pub over_200: u64,
    /// Worst frame in the rolling window.
    pub worst: Option<FrameSample>,
    /// Counter totals over the rolling window.
    pub counters: FrameCounters,
}

/// Bounded frame profiler. See the module docs for the recording contract.
pub struct PerfDiagnostics {
    enabled: bool,
    frames: u64,
    history: [FrameSample; FRAME_HISTORY_CAP],
    history_len: usize,
    history_cursor: usize,
    hitches: [FrameSample; HITCH_CAP],
    hitch_len: usize,
    hitch_cursor: usize,
    over_50: u64,
    over_100: u64,
    over_200: u64,
    window_gauges: FrameGauges,
    current: FrameSample,
    open_stage: Option<(Stage, Instant)>,
}

impl PerfDiagnostics {
    /// Builds a profiler. `enabled == false` makes every recording call a no-op,
    /// so the release build pays only one branch per call site.
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            frames: 0,
            history: [FrameSample::default(); FRAME_HISTORY_CAP],
            history_len: 0,
            history_cursor: 0,
            hitches: [FrameSample::default(); HITCH_CAP],
            hitch_len: 0,
            hitch_cursor: 0,
            over_50: 0,
            over_100: 0,
            over_200: 0,
            window_gauges: FrameGauges::default(),
            current: FrameSample::default(),
            open_stage: None,
        }
    }

    /// Enables or disables recording. Disabling keeps the window intact.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.open_stage = None;
        }
    }

    /// Whether recording is active.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Drops the rolling window and hitch ring, keeping the enabled flag.
    /// Call after startup/warm-up so cold-start uploads do not skew percentiles.
    pub fn reset_window(&mut self) {
        self.frames = 0;
        self.history = [FrameSample::default(); FRAME_HISTORY_CAP];
        self.history_len = 0;
        self.history_cursor = 0;
        self.hitches = [FrameSample::default(); HITCH_CAP];
        self.hitch_len = 0;
        self.hitch_cursor = 0;
        self.over_50 = 0;
        self.over_100 = 0;
        self.over_200 = 0;
        self.window_gauges = FrameGauges::default();
        self.current = FrameSample::default();
        self.open_stage = None;
    }

    /// Starts a frame. `frame_ms` is the host's measured wall-clock frame time.
    /// Per-frame counters restart at zero; gauges keep their last value.
    pub fn begin_frame(&mut self, frame_ms: f32) {
        if !self.enabled {
            return;
        }
        self.current = FrameSample {
            frame_index: self.frames,
            frame_ms: if frame_ms.is_finite() {
                frame_ms.max(0.0)
            } else {
                0.0
            },
            gauges: self.window_gauges,
            ..FrameSample::default()
        };
        self.open_stage = None;
    }

    /// Commits the current frame into the history ring and the hitch ring. An
    /// unclosed stage is recorded into this frame instead of being dropped.
    pub fn end_frame(&mut self) {
        if !self.enabled {
            return;
        }
        self.stage_end();
        self.current.gauges = self.window_gauges;
        let sample = self.current;
        self.history[self.history_cursor] = sample;
        self.history_cursor = (self.history_cursor + 1) % FRAME_HISTORY_CAP;
        if self.history_len < FRAME_HISTORY_CAP {
            self.history_len += 1;
        }
        if sample.frame_ms >= HITCH_50_MS {
            self.hitches[self.hitch_cursor] = sample;
            self.hitch_cursor = (self.hitch_cursor + 1) % HITCH_CAP;
            if self.hitch_len < HITCH_CAP {
                self.hitch_len += 1;
            }
            if sample.frame_ms >= HITCH_100_MS {
                self.over_100 = self.over_100.saturating_add(1);
                if sample.frame_ms >= HITCH_200_MS {
                    self.over_200 = self.over_200.saturating_add(1);
                }
            }
            self.over_50 = self.over_50.saturating_add(1);
        }
        self.frames = self.frames.saturating_add(1);
    }

    /// Opens a stage. Nested stages are not supported; an already open stage is
    /// closed first so a missing `stage_end` cannot inflate a later stage.
    pub fn stage_begin(&mut self, stage: Stage) {
        if !self.enabled {
            return;
        }
        self.stage_end();
        self.open_stage = Some((stage, Instant::now()));
    }

    /// Closes the currently open stage, if any.
    pub fn stage_end(&mut self) {
        let Some((stage, started)) = self.open_stage.take() else {
            return;
        };
        self.record_stage(stage, started.elapsed());
    }

    /// Adds an already measured duration to a stage.
    pub fn record_stage(&mut self, stage: Stage, elapsed: Duration) {
        if !self.enabled {
            return;
        }
        let ms = elapsed.as_secs_f64() as f32 * 1000.0;
        if ms.is_finite() {
            self.current.stage_ms[stage.index()] += ms.max(0.0);
        }
    }

    /// Sets the number of fixed simulation steps attributed to this frame.
    pub fn set_sim_steps(&mut self, steps: u16) {
        if self.enabled {
            self.current.sim_steps = steps;
        }
    }

    /// Adds to a monotonic counter.
    pub fn add(&mut self, counter: Counter, n: u64) {
        if !self.enabled || n == 0 {
            return;
        }
        let slot = match counter {
            Counter::TrafficSpawnAttempts => &mut self.current.counters.traffic_spawn_attempts,
            Counter::TrafficSpawnRejections => &mut self.current.counters.traffic_spawn_rejections,
            Counter::TrafficSpawned => &mut self.current.counters.traffic_spawned,
            Counter::TrafficRecycled => &mut self.current.counters.traffic_recycled,
            Counter::BotsSpawned => &mut self.current.counters.bots_spawned,
            Counter::BotsRemoved => &mut self.current.counters.bots_removed,
            Counter::VehicleActivations => &mut self.current.counters.vehicle_activations,
            Counter::ResidencyUploads => &mut self.current.counters.residency_uploads,
            Counter::ResidencyUploadBytes => &mut self.current.counters.residency_upload_bytes,
            Counter::ResidencyEvictions => &mut self.current.counters.residency_evictions,
            Counter::ParticlesCreated => &mut self.current.counters.particles_created,
        };
        *slot = slot.saturating_add(n);
    }

    /// Sets an instantaneous gauge for the next `end_frame`.
    pub fn set_gauge(&mut self, gauge: Gauge, value: u32) {
        if !self.enabled {
            return;
        }
        match gauge {
            Gauge::TrafficVehicles => self.window_gauges.traffic_vehicles = value,
            Gauge::BotsAlive => self.window_gauges.bots_alive = value,
            Gauge::ChunksResident => self.window_gauges.chunks_resident = value,
            Gauge::ParticlesAlive => self.window_gauges.particles_alive = value,
            Gauge::WorldDraws => self.window_gauges.world_draws = value,
            Gauge::VisibleDraws => self.window_gauges.visible_draws = value,
        }
        self.current.gauges = self.window_gauges;
    }

    /// Frames recorded since construction or the last reset.
    pub fn frames_recorded(&self) -> u64 {
        self.frames
    }

    /// Most recent committed frame, or the frame in progress when none finished.
    pub fn latest(&self) -> FrameSample {
        if self.history_len == 0 {
            return self.current;
        }
        let last = if self.history_cursor == 0 {
            FRAME_HISTORY_CAP - 1
        } else {
            self.history_cursor - 1
        };
        self.history[last]
    }

    /// Number of samples currently in the rolling window.
    pub fn window_len(&self) -> usize {
        self.history_len
    }

    /// Number of samples retained in the hitch ring.
    pub fn hitch_len(&self) -> usize {
        self.hitch_len
    }

    /// Hitch ring entry, `0` = oldest retained sample.
    pub fn hitch_at(&self, index: usize) -> Option<FrameSample> {
        if index >= self.hitch_len {
            return None;
        }
        let oldest = if self.hitch_len == HITCH_CAP {
            self.hitch_cursor
        } else {
            0
        };
        Some(self.hitches[(oldest + index) % HITCH_CAP])
    }

    /// `[>=50 ms, >=100 ms, >=200 ms]` frame counts since the last reset.
    pub fn hitch_counts(&self) -> [u64; 3] {
        [self.over_50, self.over_100, self.over_200]
    }

    /// Rolling-window sample, `0` = oldest retained frame.
    pub fn sample_at(&self, index: usize) -> Option<FrameSample> {
        if index >= self.history_len {
            return None;
        }
        let oldest = if self.history_len == FRAME_HISTORY_CAP {
            self.history_cursor
        } else {
            0
        };
        Some(self.history[(oldest + index) % FRAME_HISTORY_CAP])
    }

    fn window_count(&self) -> usize {
        self.history_len.min(PERCENTILE_WINDOW)
    }

    /// Copies the newest `n` frame times into `scratch` (ascending frames) and
    /// sorts them ascending. No allocation: the caller owns the stack buffer.
    fn sorted_frame_ms(&self, scratch: &mut [f32; PERCENTILE_WINDOW]) -> usize {
        let n = self.window_count();
        for (i, slot) in scratch[..n].iter_mut().enumerate() {
            let offset = n - 1 - i;
            *slot = self
                .sample_at(self.history_len - 1 - offset)
                .map_or(0.0, |s| s.frame_ms);
        }
        scratch[..n].sort_unstable_by(|a, b| a.total_cmp(b));
        n
    }

    fn sorted_stage_ms(&self, stage: Stage, scratch: &mut [f32; PERCENTILE_WINDOW]) -> usize {
        let n = self.window_count();
        for (i, slot) in scratch[..n].iter_mut().enumerate() {
            let offset = n - 1 - i;
            *slot = self
                .sample_at(self.history_len - 1 - offset)
                .map_or(0.0, |s| s.stage(stage));
        }
        scratch[..n].sort_unstable_by(|a, b| a.total_cmp(b));
        n
    }

    /// Nearest-rank percentile of an ascending slice. `p` is in `0..=100`.
    fn percentile(sorted: &[f32], p: f32) -> f32 {
        if sorted.is_empty() {
            return 0.0;
        }
        let rank = ((p / 100.0) * sorted.len() as f32).ceil() as usize;
        sorted[rank.saturating_sub(1).min(sorted.len() - 1)]
    }

    /// Builds the report snapshot. Cost is a handful of bounded sorts, so only
    /// call it when output is about to be printed.
    pub fn summary(&self) -> Summary {
        let mut summary = Summary {
            frames: self.frames,
            over_50: self.over_50,
            over_100: self.over_100,
            over_200: self.over_200,
            ..Summary::default()
        };
        let mut scratch = [0.0f32; PERCENTILE_WINDOW];
        let n = self.sorted_frame_ms(&mut scratch);
        summary.window.samples = n;
        if n > 0 {
            let sorted = &scratch[..n];
            let sum: f32 = sorted.iter().sum();
            summary.window.mean_ms = sum / n as f32;
            summary.window.p50_ms = Self::percentile(sorted, 50.0);
            summary.window.p95_ms = Self::percentile(sorted, 95.0);
            summary.window.p99_ms = Self::percentile(sorted, 99.0);
            summary.window.max_ms = sorted[n - 1];
        }
        for stage in Stage::ALL {
            let n = self.sorted_stage_ms(stage, &mut scratch);
            if n == 0 {
                continue;
            }
            let sorted = &scratch[..n];
            let sum: f32 = sorted.iter().sum();
            let slot = &mut summary.stages[stage.index()];
            slot.mean_ms = sum / n as f32;
            slot.p95_ms = Self::percentile(sorted, 95.0);
            slot.max_ms = sorted[n - 1];
        }
        // Worst frame in the window and counter totals over the same window.
        let window = self.window_count();
        for offset in 0..window {
            let Some(sample) = self.sample_at(self.history_len - 1 - offset) else {
                break;
            };
            if summary
                .worst
                .is_none_or(|worst| sample.frame_ms > worst.frame_ms)
            {
                summary.worst = Some(sample);
            }
            let total = &mut summary.counters;
            total.traffic_spawn_attempts += sample.counters.traffic_spawn_attempts;
            total.traffic_spawn_rejections += sample.counters.traffic_spawn_rejections;
            total.traffic_spawned += sample.counters.traffic_spawned;
            total.traffic_recycled += sample.counters.traffic_recycled;
            total.bots_spawned += sample.counters.bots_spawned;
            total.bots_removed += sample.counters.bots_removed;
            total.vehicle_activations += sample.counters.vehicle_activations;
            total.residency_uploads += sample.counters.residency_uploads;
            total.residency_upload_bytes += sample.counters.residency_upload_bytes;
            total.residency_evictions += sample.counters.residency_evictions;
            total.particles_created += sample.counters.particles_created;
        }
        summary
    }

    /// Writes a multi-line report. Performs formatting (never allocation) and is
    /// meant for the `--stats` interval or an explicit diagnostics dump only.
    pub fn write_report(&self, out: &mut impl fmt::Write) -> fmt::Result {
        let s = self.summary();
        writeln!(
            out,
            "[perf] frames={} window={} mean={:.2} p50={:.2} p95={:.2} p99={:.2} max={:.2}",
            s.frames,
            s.window.samples,
            s.window.mean_ms,
            s.window.p50_ms,
            s.window.p95_ms,
            s.window.p99_ms,
            s.window.max_ms
        )?;
        write!(out, "[perf] stages-mean")?;
        for stage in Stage::ALL {
            write!(
                out,
                " {}={:.2}",
                stage.label(),
                s.stages[stage.index()].mean_ms
            )?;
        }
        writeln!(out)?;
        write!(out, "[perf] stages-p95 ")?;
        for stage in Stage::ALL {
            write!(
                out,
                " {}={:.2}",
                stage.label(),
                s.stages[stage.index()].p95_ms
            )?;
        }
        writeln!(out)?;
        match s.worst {
            Some(worst) => {
                write!(
                    out,
                    "[perf] hitches >50ms={} >100ms={} >200ms={} worst={:.2}ms@frame{}",
                    s.over_50, s.over_100, s.over_200, worst.frame_ms, worst.frame_index
                )?;
                for stage in Stage::ALL {
                    write!(out, " {}={:.2}", stage.label(), worst.stage(stage))?;
                }
                writeln!(
                    out,
                    " steps={} traffic={} bots={} draws={}/{}",
                    worst.sim_steps,
                    worst.gauges.traffic_vehicles,
                    worst.gauges.bots_alive,
                    worst.gauges.visible_draws,
                    worst.gauges.world_draws
                )?;
            }
            None => writeln!(
                out,
                "[perf] hitches >50ms={} >100ms={} >200ms={} worst=none",
                s.over_50, s.over_100, s.over_200
            )?,
        }
        writeln!(
            out,
            "[perf] counters spawn_attempts={} spawn_rejected={} spawned={} recycled={} bots+={} bots-={} vehicles_on={} uploads={} upload_bytes={} evictions={} particles={}",
            s.counters.traffic_spawn_attempts,
            s.counters.traffic_spawn_rejections,
            s.counters.traffic_spawned,
            s.counters.traffic_recycled,
            s.counters.bots_spawned,
            s.counters.bots_removed,
            s.counters.vehicle_activations,
            s.counters.residency_uploads,
            s.counters.residency_upload_bytes,
            s.counters.residency_evictions,
            s.counters.particles_created
        )?;
        let gauges = self.latest().gauges;
        writeln!(
            out,
            "[perf] gauges traffic={} bots={} chunks={} particles={} draws={}/{}",
            gauges.traffic_vehicles,
            gauges.bots_alive,
            gauges.chunks_resident,
            gauges.particles_alive,
            gauges.visible_draws,
            gauges.world_draws
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_frames(perf: &mut PerfDiagnostics, count: usize, frame_ms: f32) {
        for _ in 0..count {
            perf.begin_frame(frame_ms);
            perf.end_frame();
        }
    }

    #[test]
    fn history_is_bounded_and_keeps_newest_samples() {
        let mut perf = PerfDiagnostics::new(true);
        for i in 0..(FRAME_HISTORY_CAP * 2 + 7) {
            perf.begin_frame(i as f32);
            perf.end_frame();
        }
        assert_eq!(perf.frames_recorded() as usize, FRAME_HISTORY_CAP * 2 + 7);
        assert_eq!(perf.window_len(), FRAME_HISTORY_CAP);
        let newest = perf.sample_at(FRAME_HISTORY_CAP - 1).expect("newest");
        assert_eq!(newest.frame_ms, (FRAME_HISTORY_CAP * 2 + 6) as f32);
        let oldest = perf.sample_at(0).expect("oldest");
        assert_eq!(oldest.frame_ms, (FRAME_HISTORY_CAP + 7) as f32);
        assert!(perf.sample_at(FRAME_HISTORY_CAP).is_none());
    }

    #[test]
    fn percentiles_use_nearest_rank() {
        let mut perf = PerfDiagnostics::new(true);
        for i in 1..=100 {
            perf.begin_frame(i as f32);
            perf.end_frame();
        }
        let s = perf.summary();
        assert_eq!(s.window.samples, 100);
        assert_eq!(s.window.p50_ms, 50.0);
        assert_eq!(s.window.p95_ms, 95.0);
        assert_eq!(s.window.p99_ms, 99.0);
        assert_eq!(s.window.max_ms, 100.0);
        assert!((s.window.mean_ms - 50.5).abs() < 0.01);
    }

    #[test]
    fn percentiles_only_cover_the_rolling_window() {
        let mut perf = PerfDiagnostics::new(true);
        push_frames(&mut perf, FRAME_HISTORY_CAP, 16.0);
        push_frames(&mut perf, PERCENTILE_WINDOW, 40.0);
        let s = perf.summary();
        assert_eq!(s.window.samples, PERCENTILE_WINDOW);
        assert_eq!(s.window.p50_ms, 40.0);
        assert_eq!(s.window.p99_ms, 40.0);
        assert_eq!(s.window.max_ms, 40.0);
    }

    #[test]
    fn empty_profiler_reports_zero_without_panicking() {
        let perf = PerfDiagnostics::new(true);
        let s = perf.summary();
        assert_eq!(s.window.samples, 0);
        assert_eq!(s.window.p99_ms, 0.0);
        assert!(s.worst.is_none());
        let mut out = String::new();
        perf.write_report(&mut out).expect("report");
        assert!(out.contains("worst=none"));
    }

    #[test]
    fn hitch_ring_is_bounded_and_drops_oldest() {
        let mut perf = PerfDiagnostics::new(true);
        push_frames(&mut perf, HITCH_CAP * 3, 250.0);
        assert_eq!(perf.hitch_len(), HITCH_CAP);
        assert_eq!(
            perf.hitch_counts(),
            [
                HITCH_CAP as u64 * 3,
                HITCH_CAP as u64 * 3,
                HITCH_CAP as u64 * 3
            ]
        );
        let oldest = perf.hitch_at(0).expect("oldest hitch");
        assert_eq!(oldest.frame_index, (HITCH_CAP * 2) as u64);
        let newest = perf.hitch_at(HITCH_CAP - 1).expect("newest hitch");
        assert_eq!(newest.frame_index, (HITCH_CAP * 3 - 1) as u64);
        assert!(perf.hitch_at(HITCH_CAP).is_none());
    }

    #[test]
    fn hitch_thresholds_classify_frames() {
        let mut perf = PerfDiagnostics::new(true);
        for ms in [49.9, 50.0, 99.9, 100.0, 199.9, 200.0, 250.0] {
            perf.begin_frame(ms);
            perf.end_frame();
        }
        assert_eq!(perf.hitch_counts(), [6, 4, 2]);
        assert_eq!(perf.hitch_len(), 6);
    }

    #[test]
    fn disabled_profiler_records_nothing() {
        let mut perf = PerfDiagnostics::new(false);
        perf.begin_frame(200.0);
        perf.record_stage(Stage::Traffic, Duration::from_millis(5));
        perf.add(Counter::BotsSpawned, 3);
        perf.set_gauge(Gauge::BotsAlive, 4);
        perf.end_frame();
        assert_eq!(perf.frames_recorded(), 0);
        assert_eq!(perf.window_len(), 0);
        assert_eq!(perf.hitch_len(), 0);
        assert_eq!(perf.summary().counters.bots_spawned, 0);
    }

    #[test]
    fn stages_accumulate_within_a_frame_and_reset_next_frame() {
        let mut perf = PerfDiagnostics::new(true);
        perf.begin_frame(16.0);
        perf.record_stage(Stage::FixedSimulation, Duration::from_millis(2));
        perf.record_stage(Stage::FixedSimulation, Duration::from_millis(3));
        perf.record_stage(Stage::Audio, Duration::from_millis(1));
        perf.end_frame();
        let first = perf.sample_at(0).expect("first frame");
        assert!((first.stage(Stage::FixedSimulation) - 5.0).abs() < 1e-3);
        assert!((first.stage(Stage::Audio) - 1.0).abs() < 1e-3);
        perf.begin_frame(16.0);
        perf.end_frame();
        let second = perf.sample_at(1).expect("second frame");
        assert_eq!(second.stage(Stage::FixedSimulation), 0.0);
    }

    #[test]
    fn open_stage_is_closed_before_the_next_one_starts() {
        let mut perf = PerfDiagnostics::new(true);
        perf.begin_frame(16.0);
        perf.stage_begin(Stage::Bots);
        perf.stage_begin(Stage::Traffic);
        perf.stage_end();
        perf.end_frame();
        let sample = perf.sample_at(0).expect("frame");
        assert!(sample.stage(Stage::Traffic) >= 0.0);
        assert!(sample.stage(Stage::Bots) >= 0.0);
    }

    #[test]
    fn counters_reset_each_frame_while_gauges_persist() {
        let mut perf = PerfDiagnostics::new(true);
        perf.begin_frame(16.0);
        perf.add(Counter::BotsSpawned, 2);
        perf.set_gauge(Gauge::BotsAlive, 7);
        perf.end_frame();
        perf.begin_frame(16.0);
        perf.end_frame();
        let first = perf.sample_at(0).expect("first frame");
        let second = perf.sample_at(1).expect("second frame");
        assert_eq!(first.counters.bots_spawned, 2);
        assert_eq!(second.counters.bots_spawned, 0, "counters are per-frame");
        assert_eq!(second.gauges.bots_alive, 7, "gauges keep their last value");
        assert_eq!(perf.summary().counters.bots_spawned, 2);
    }

    #[test]
    fn counters_saturate_instead_of_wrapping() {
        let mut perf = PerfDiagnostics::new(true);
        perf.begin_frame(16.0);
        perf.add(Counter::ResidencyUploadBytes, u64::MAX);
        perf.add(Counter::ResidencyUploadBytes, 10);
        perf.end_frame();
        assert_eq!(
            perf.sample_at(0)
                .expect("frame")
                .counters
                .residency_upload_bytes,
            u64::MAX
        );
    }

    #[test]
    fn gauges_and_step_count_are_snapshotted() {
        let mut perf = PerfDiagnostics::new(true);
        perf.begin_frame(16.0);
        perf.set_sim_steps(3);
        perf.set_gauge(Gauge::TrafficVehicles, 12);
        perf.set_gauge(Gauge::WorldDraws, 400);
        perf.add(Counter::TrafficSpawnRejections, 2);
        perf.end_frame();
        let sample = perf.sample_at(0).expect("frame");
        assert_eq!(sample.sim_steps, 3);
        assert_eq!(sample.gauges.traffic_vehicles, 12);
        assert_eq!(sample.gauges.world_draws, 400);
        assert_eq!(sample.counters.traffic_spawn_rejections, 2);
    }

    #[test]
    fn worst_frame_carries_stage_and_counter_attribution() {
        let mut perf = PerfDiagnostics::new(true);
        perf.begin_frame(16.0);
        perf.set_gauge(Gauge::BotsAlive, 6);
        perf.end_frame();
        perf.begin_frame(220.0);
        perf.record_stage(Stage::Traffic, Duration::from_millis(180));
        perf.add(Counter::TrafficSpawnAttempts, 48);
        perf.set_gauge(Gauge::BotsAlive, 9);
        perf.end_frame();
        let worst = perf.summary().worst.expect("worst frame");
        assert_eq!(worst.frame_ms, 220.0);
        assert_eq!(worst.counters.traffic_spawn_attempts, 48);
        assert!((worst.stage(Stage::Traffic) - 180.0).abs() < 1e-2);
        assert_eq!(worst.gauges.bots_alive, 9);
        assert_eq!(perf.hitch_at(0).expect("hitch").frame_ms, 220.0);
    }

    #[test]
    fn reset_window_clears_samples_and_hitches() {
        let mut perf = PerfDiagnostics::new(true);
        push_frames(&mut perf, 10, 300.0);
        perf.reset_window();
        assert_eq!(perf.frames_recorded(), 0);
        assert_eq!(perf.window_len(), 0);
        assert_eq!(perf.hitch_len(), 0);
        assert_eq!(perf.hitch_counts(), [0, 0, 0]);
    }

    #[test]
    fn report_contains_every_stage_and_gauges() {
        let mut perf = PerfDiagnostics::new(true);
        perf.begin_frame(120.0);
        perf.set_gauge(Gauge::BotsAlive, 2);
        perf.set_gauge(Gauge::ChunksResident, 5);
        perf.end_frame();
        let mut out = String::new();
        perf.write_report(&mut out).expect("report");
        for stage in Stage::ALL {
            assert!(
                out.contains(stage.label()),
                "missing stage {}",
                stage.label()
            );
        }
        assert!(out.contains("p99="));
        assert!(out.contains(">100ms=1"));
        assert!(out.contains("chunks=5"));
    }
}
