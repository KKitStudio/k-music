// SPDX-License-Identifier: GPL-3.0
//! v0.19.0 b 级：音频特征驱动的智能均衡器。
//!
//! 设计要点：
//! - 特征文件是 `.mt/eq-features/` 下的旁路缓存，不进 DB、不改 schema，缺失或损坏不影响播放。
//! - 同一身份（歌手 + 曲名 + 时长秒桶，见 `duplicates::identity_key`）的不同清晰度版本共用一份。
//! - 代表性采样：时长 ≥ 90s 取 10% / 50% / 80% 三个位置各 10s；短曲或时长未知取前 30s。
//! - 顺序解码到最后一个窗口结束即停，避免整曲解码；窗口内加窗 FFT 聚合到现有 10 段 EQ 频段。

use anyhow::{anyhow, Result};
use rustfft::num_complex::Complex;
use rustfft::FftPlanner;
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::f32::consts::PI;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use symphonia::core::audio::{SampleBuffer, SignalSpec};
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

const MAGIC: &[u8; 4] = b"EQF1";
const VERSION: u8 = 1;
const BAND_COUNT: usize = 10;
const FFT_SIZE: usize = 4096;
const WINDOW_SECS: f64 = 10.0;
const SHORT_SONG_SECS: f64 = 90.0;
const SHORT_WINDOW_SECS: f64 = 30.0;

/// 10 段 EQ 的频段边界（Hz），与前端 `EQ_BAND_LABELS` 的中心频率对齐。
const BAND_EDGES: [f64; BAND_COUNT + 1] = [
    0.0, 115.0, 240.0, 455.0, 800.0, 2000.0, 4500.0, 9000.0, 13000.0, 15000.0, 24000.0,
];

/// 目标频谱倾斜（相对 dB）：低频微抬、高频按听感缓降。
/// v0.24.6：由「主导项」降为轻微偏好——权重从与特征并列下调，避免所有曲被拉向同一曲线。
const TARGET_TILT: [f32; BAND_COUNT] = [1.0, 0.5, 0.0, -0.3, -0.5, -0.5, -0.8, -1.2, -1.5, -1.8];
/// 每首歌真实频谱倾斜（band_energy_db，已相对全局均值）的权重。
/// v0.24.6：保留原 0.6 强度，与固定偏好解耦并去掉二次去均值，
/// 让不同曲的频谱差异真正体现在 10 段增益上（旧实现所有曲趋同）。
const FEATURE_WEIGHT: f32 = 0.6;
/// 固定听感偏好的权重（v0.24.6 从与特征并列的 0.6 降为 0.2，不再主导）。
const TILT_WEIGHT: f32 = 0.2;
const GAIN_LIMIT: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqFeatureFile {
    pub version: u8,
    /// 10 段平均能量，单位 dB（已减全局均值，仅保留频谱倾斜）。
    pub band_energy_db: [f32; BAND_COUNT],
    pub rms: f32,
    pub centroid: f32,
    pub rolloff: f32,
    pub zcr: f32,
    /// 三个采样窗口之间的最大频段偏差，越大表示曲内变化越明显。
    pub variation: f32,
}

impl Default for EqFeatureFile {
    fn default() -> Self {
        Self {
            version: VERSION,
            band_energy_db: [0.0; BAND_COUNT],
            rms: 0.0,
            centroid: 0.0,
            rolloff: 0.0,
            zcr: 0.0,
            variation: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct EqAnalysisStatus {
    pub running: bool,
    pub done: u32,
    pub skipped: u32,
    pub failed: u32,
    pub pending: usize,
    pub current: String,
}

impl Default for EqAnalysisStatus {
    fn default() -> Self {
        Self {
            running: false,
            done: 0,
            skipped: 0,
            failed: 0,
            pending: 0,
            current: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct EqAnalysisJob {
    pub identity: String,
    pub file_path: PathBuf,
    pub duration_secs: Option<u64>,
    pub display: String,
    /// 库登记的真实容器扩展名（v0.23.17）；传给 symphonia 作 hint，
    /// 避免错扩展名误导探测。构造处从 TrackView.format 取。
    pub format_hint: Option<String>,
}

#[derive(Default)]
struct EqAnalysisInner {
    jobs: VecDeque<EqAnalysisJob>,
    status: EqAnalysisStatus,
    /// 正在分析的身份：priority 入队据此跳过，避免重复分析。
    current_identity: String,
    /// reanalyze 代次：旧 worker 的 finish 不得污染新一轮计数。
    generation: u64,
}

/// 后台分析队列：单 worker 消费，`begin/finish` 保证同时只有一首在分析。
#[derive(Clone, Default)]
pub struct EqAnalysisQueue {
    inner: Arc<Mutex<EqAnalysisInner>>,
}

impl EqAnalysisQueue {
    /// 入队：普通枚举只追加；priority 把已排队的同身份移到队首，正在分析的跳过。
    pub fn enqueue(&self, jobs: Vec<EqAnalysisJob>, priority: bool) {
        self.enqueue_inner(jobs, priority, false);
    }

    /// v1.0.0：强制重建专用——允许与 current_identity 相同的 job 入队并置队首。
    /// 普通补算仍走 enqueue 保留「跳过正在分析的同身份」语义，避免重复分析当前曲。
    pub fn enqueue_force(&self, jobs: Vec<EqAnalysisJob>) {
        self.enqueue_inner(jobs, true, true);
    }

    fn enqueue_inner(&self, jobs: Vec<EqAnalysisJob>, priority: bool, force: bool) {
        let mut inner = self.inner.lock().unwrap();
        let mut jobs = jobs;
        if priority { jobs.reverse(); }
        for job in jobs {
            if !force && job.identity == inner.current_identity {
                continue;
            }
            if let Some(pos) = inner.jobs.iter().position(|j| j.identity == job.identity) {
                if priority {
                    let existing = inner.jobs.remove(pos).unwrap();
                    inner.jobs.push_front(existing);
                }
                // 非 priority：已排队则保留原位，绝不 remove 后不回填。
                continue;
            }
            if priority { inner.jobs.push_front(job); }
            else { inner.jobs.push_back(job); }
        }
        inner.status.pending = inner.jobs.len();
    }

    /// 「重新分析全部」：递增代次、清空待办并重置计数。
    pub fn reset(&self, jobs: Vec<EqAnalysisJob>) {
        let mut inner = self.inner.lock().unwrap();
        inner.generation = inner.generation.wrapping_add(1);
        inner.jobs = jobs.into_iter().collect();
        inner.status = EqAnalysisStatus::default();
        inner.status.pending = inner.jobs.len();
        inner.current_identity.clear();
    }

    /// 每次启动/扫描/导入补漏时快照已有特征数，替代累加避免虚高。
    pub fn set_skipped(&self, n: u32) {
        self.inner.lock().unwrap().status.skipped = n;
    }

    pub fn begin(&self) -> Option<(EqAnalysisJob, u64)> {
        let mut inner = self.inner.lock().unwrap();
        if inner.status.running {
            return None;
        }
        let job = inner.jobs.pop_front()?;
        inner.status.running = true;
        inner.status.current = job.display.clone();
        inner.current_identity = job.identity.clone();
        inner.status.pending = inner.jobs.len();
        Some((job, inner.generation))
    }

    /// 只有同代次 worker 的结果才计入；reanalyze 后旧任务直接丢弃。
    pub fn finish(&self, ok: bool, generation: u64) {
        let mut inner = self.inner.lock().unwrap();
        if generation != inner.generation {
            return;
        }
        if ok {
            inner.status.done += 1;
        } else {
            inner.status.failed += 1;
        }
        inner.status.running = false;
        inner.status.current.clear();
        inner.current_identity.clear();
        inner.status.pending = inner.jobs.len();
    }

    pub fn is_current(&self, generation: u64) -> bool {
        self.inner.lock().unwrap().generation == generation
    }

    pub fn status(&self) -> EqAnalysisStatus {
        let mut inner = self.inner.lock().unwrap();
        inner.status.pending = inner.jobs.len();
        inner.status.clone()
    }
}

/// FNV-1a 64 位哈希，零依赖；输出 16 位小写十六进制。
pub fn identity_hash(artist: &str, title: &str, duration_ms: Option<i64>) -> String {
    let key = crate::duplicates::identity_key(artist, title, duration_ms);
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in key.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{:016x}", hash)
}

/// v1.3.11：特征目录清单缓存——1 次目录枚举替代每首 2 次 `.bin`/`.failed` stat。
/// 目录 mtime 在新增/重命名/删除特征文件时必变，据此自动失效；写路径也会显式失效。
struct FeatureIndexCache {
    root: PathBuf,
    dir_mtime_secs: i64,
    features: Arc<HashSet<String>>,
    failures: Arc<HashSet<String>>,
}

static FEATURE_INDEX_CACHE: OnceLock<Mutex<Option<FeatureIndexCache>>> = OnceLock::new();

fn eq_features_dir(library_root: &Path) -> PathBuf {
    library_root.join(".mt").join("eq-features")
}

fn dir_mtime_secs(dir: &Path) -> i64 {
    fs::metadata(dir)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 返回当前已存在的特征身份集合与失败标记身份集合（按目录缓存）。
pub fn feature_index(library_root: &Path) -> (Arc<HashSet<String>>, Arc<HashSet<String>>) {
    let dir = eq_features_dir(library_root);
    let mtime = dir_mtime_secs(&dir);
    let cache = FEATURE_INDEX_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some(entry) = guard.as_ref() {
            if entry.root == library_root && entry.dir_mtime_secs == mtime {
                return (Arc::clone(&entry.features), Arc::clone(&entry.failures));
            }
        }
    }
    let mut features = HashSet::new();
    let mut failures = HashSet::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
            if let Some(id) = name.strip_suffix(".bin") {
                features.insert(id.to_string());
            } else if let Some(id) = name.strip_suffix(".failed") {
                failures.insert(id.to_string());
            }
        }
    }
    let (features, failures) = (Arc::new(features), Arc::new(failures));
    if let Ok(mut guard) = cache.lock() {
        *guard = Some(FeatureIndexCache {
            root: library_root.to_path_buf(),
            dir_mtime_secs: mtime,
            features: Arc::clone(&features),
            failures: Arc::clone(&failures),
        });
    }
    (features, failures)
}

/// 写特征 / 写失败 / 重分析 / 切库后显式失效清单缓存。
pub fn invalidate_feature_cache() {
    if let Some(cache) = FEATURE_INDEX_CACHE.get() {
        if let Ok(mut guard) = cache.lock() {
            *guard = None;
        }
    }
}

/// 特征文件路径：`<曲库>/.mt/eq-features/<hash>.bin`。
pub fn feature_path(library_root: &Path, identity: &str) -> PathBuf {
    library_root.join(".mt").join("eq-features").join(format!("{}.bin", identity))
}

/// 失败标记路径：文件内容为简短原因，存在即跳过，避免每轮冷启动重试。
pub fn failure_path(library_root: &Path, identity: &str) -> PathBuf {
    library_root.join(".mt").join("eq-features").join(format!("{}.failed", identity))
}

/// 原子写特征文件：先写临时文件再 rename，避免播放读到半成品。
pub fn write_feature(library_root: &Path, identity: &str, feature: &EqFeatureFile) -> Result<()> {
    let dir = library_root.join(".mt").join("eq-features");
    fs::create_dir_all(&dir)?;
    let target = feature_path(library_root, identity);
    let tmp = target.with_extension("tmp");
    let mut bytes = Vec::with_capacity(64);
    bytes.extend_from_slice(MAGIC);
    bytes.push(VERSION);
    for v in [
        feature.variation,
        feature.rms,
        feature.centroid,
        feature.rolloff,
        feature.zcr,
    ] {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    for v in feature.band_energy_db {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    {
        let mut f = File::create(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, &target)?;
    invalidate_feature_cache();
    let fail = failure_path(library_root, identity);
    if fail.exists() {
        let _ = fs::remove_file(fail);
    }
    Ok(())
}

/// 读特征文件：magic / 版本 / 长度任一不符都视为无效（调用方走兜底）。
pub fn read_feature(library_root: &Path, identity: &str) -> Result<EqFeatureFile> {
    let path = feature_path(library_root, identity);
    let mut bytes = Vec::new();
    File::open(path)?.read_to_end(&mut bytes)?;
    let expected = 4 + 1 + 5 * 4 + BAND_COUNT * 4;
    if bytes.len() != expected || &bytes[..4] != MAGIC || bytes[4] != VERSION {
        return Err(anyhow!("invalid eq feature file"));
    }
    let mut at = 5;
    let mut read_f32 = |out: &mut f32| -> Result<()> {
        let arr: [u8; 4] = bytes[at..at + 4].try_into()?;
        *out = f32::from_le_bytes(arr);
        at += 4;
        Ok(())
    };
    let mut feature = EqFeatureFile::default();
    read_f32(&mut feature.variation)?;
    read_f32(&mut feature.rms)?;
    read_f32(&mut feature.centroid)?;
    read_f32(&mut feature.rolloff)?;
    read_f32(&mut feature.zcr)?;
    for band in feature.band_energy_db.iter_mut() {
        read_f32(band)?;
    }
    Ok(feature)
}

/// 写失败标记（内容仅保留简短原因，最多 200 字节）。
pub fn write_failure(library_root: &Path, identity: &str, reason: &str) {
    let dir = eq_features_dir(library_root);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let truncated: String = reason.chars().take(200).collect();
    let _ = fs::write(failure_path(library_root, identity), truncated.as_bytes());
    invalidate_feature_cache();
}

/// 由特征生成 10 段 EQ 增益。
///
/// v0.24.6（修「所有曲值都一样」）：`band_energy_db` 在特征生成时已相对全局均值取倾斜，
/// 旧实现这里又减一次 10 段均值（二次去均值）把差异压扁，且固定 `TARGET_TILT` 与特征
/// 同为 0.6 权重、主导了结果，导致不同曲被拉向同一条曲线。新算法以真实频谱倾斜为主
/// （`FEATURE_WEIGHT`），固定听感偏好降为轻微修正（`TILT_WEIGHT`），并对 NaN/Inf 逐段兜底。
pub fn gains_from_feature(feature: &EqFeatureFile) -> Vec<f64> {
    // 静音 / 不足一窗的音频频段全被钳到 -60dB，套用会误抬高频；直接回平坦。
    if !feature.rms.is_finite() || feature.rms < 1e-5 {
        return vec![0.0; BAND_COUNT];
    }
    (0..BAND_COUNT)
        .map(|i| {
            let band = feature.band_energy_db[i];
            let tilt = TARGET_TILT[i];
            // 逐段拒绝坏值：NaN/Inf 不污染整条曲线。
            if !band.is_finite() || !tilt.is_finite() {
                return 0.0;
            }
            // 频谱能量高的频段给负增益压制、低的给正增益抬升（听感补偿）；
            // 叠加轻微固定偏好。band 已是相对全局均值的 dB，无需再去均值。
            let gain = FEATURE_WEIGHT * (-band) + TILT_WEIGHT * tilt;
            if !gain.is_finite() {
                return 0.0;
            }
            // v0.19.3：前端 10 段滑块 step=0.5dB，后端必须落在同一网格，
            // 否则读数会露出 0.3760494291782879 这类任意精度小数。
            let quantized = ((gain as f64) * 2.0).round() / 2.0;
            quantized.clamp(-GAIN_LIMIT, GAIN_LIMIT)
        })
        .collect()
}

fn band_index(freq: f64) -> usize {
    for i in 0..BAND_COUNT {
        if freq >= BAND_EDGES[i] && freq < BAND_EDGES[i + 1] {
            return i;
        }
    }
    BAND_COUNT - 1
}

#[derive(Default)]
struct WindowStats {
    band_power: [f64; BAND_COUNT],
    rms: f32,
    centroid: f32,
    rolloff: f32,
    zcr: f32,
}

fn analyze_window(samples: &[f32], rate: u32) -> WindowStats {
    let mut stats = WindowStats::default();
    if samples.is_empty() || rate == 0 {
        return stats;
    }
    let mut energy = 0.0f64;
    for &s in samples {
        energy += (s as f64) * (s as f64);
    }
    stats.rms = (energy / samples.len() as f64).sqrt() as f32;
    let mut crossings = 0usize;
    for pair in samples.windows(2) {
        if (pair[0] >= 0.0) != (pair[1] >= 0.0) {
            crossings += 1;
        }
    }
    stats.zcr = (crossings as f64 / samples.len() as f64 * rate as f64 / 2.0) as f32;

    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(FFT_SIZE);
    let mut spectrum = vec![0.0f64; FFT_SIZE / 2];
    let mut frames = 0usize;
    for chunk in samples.chunks(FFT_SIZE) {
        if chunk.len() < FFT_SIZE {
            break;
        }
        let mut buf: Vec<Complex<f32>> = chunk
            .iter()
            .enumerate()
            .map(|(i, &s)| {
                let hann = 0.5 - 0.5 * (2.0 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos();
                Complex { re: s * hann, im: 0.0 }
            })
            .collect();
        fft.process(&mut buf);
        for (k, value) in spectrum.iter_mut().enumerate() {
            *value += buf[k].norm_sqr() as f64;
        }
        frames += 1;
    }
    if frames == 0 {
        return stats;
    }
    let bin_hz = rate as f64 / FFT_SIZE as f64;
    let total: f64 = spectrum.iter().sum();
    let mut weighted = 0.0f64;
    let mut cumulative = 0.0f64;
    let mut rolloff_hz = rate as f64 / 2.0;
    for (k, &power) in spectrum.iter().enumerate() {
        let freq = k as f64 * bin_hz;
        weighted += freq * power;
        stats.band_power[band_index(freq)] += power;
        cumulative += power;
        if cumulative >= total * 0.95 {
            rolloff_hz = freq;
            break;
        }
    }
    stats.centroid = (weighted / total.max(f64::EPSILON)) as f32;
    stats.rolloff = rolloff_hz as f32;
    let norm = frames as f64;
    for p in stats.band_power.iter_mut() {
        *p /= norm;
    }
    stats
}

/// 解码代表性片段并生成特征文件数据。
///
/// 顺序解码到最后一个窗口结束即停；若容器/编解码器不支持所需格式，`symphonia` 会返回错误，
/// 调用方写失败标记并跳过，绝不影响播放。
///
/// `format_hint` 传入库登记的真实容器扩展名（如 mp3/flac）；优先用它而非路径后缀，
/// 避免「内容 MP3 改名 .flac」时错误 hint 误导探测。为 None 时回退到路径后缀。
pub fn analyze_representative_segments(
    path: &Path,
    duration_secs: Option<u64>,
    format_hint: Option<&str>,
) -> Result<EqFeatureFile> {
    let file = File::open(path)?;
    let mut hint = Hint::new();
    let ext = format_hint
        .filter(|s| !s.is_empty())
        .or_else(|| path.extension().and_then(|e| e.to_str()));
    if let Some(ext) = ext {
        hint.with_extension(ext);
    }
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let probed = symphonia::default::get_probe().format(
        &hint,
        mss,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    )?;
    let mut format = probed.format;
    let track = format.default_track().ok_or_else(|| anyhow!("no default audio track"))?;
    let track_id = track.id;
    let params = track.codec_params.clone();
    let mut decoder = symphonia::default::get_codecs()
        .make(&params, &DecoderOptions::default())
        .map_err(|e| anyhow!("decoder: {e}"))?;

    let duration = duration_secs.unwrap_or(0);
    let starts: Vec<f64> = if duration >= SHORT_SONG_SECS as u64 {
        vec![
            duration as f64 * 0.10,
            duration as f64 * 0.50,
            duration as f64 * 0.80,
        ]
    } else {
        vec![0.0]
    };
    let window_secs = if starts.len() == 1 { SHORT_WINDOW_SECS } else { WINDOW_SECS };
    let mut windows: Vec<Vec<f32>> = vec![Vec::new(); starts.len()];
    let mut frame_offset = 0u64;
    let mut rate_opt: Option<u32> = None;
    let end_limit = starts[starts.len() - 1] + window_secs + 2.0;

    loop {
        if let Some(r) = rate_opt {
            let needed = (window_secs * r as f64) as usize;
            if windows.iter().all(|w| w.len() >= needed) {
                break;
            }
        }
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(symphonia::core::errors::Error::ResetRequired) => continue,
            Err(symphonia::core::errors::Error::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break
            }
            Err(e) => return Err(anyhow!("packet: {e}")),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = decoder.decode(&packet).map_err(|e| anyhow!("decode: {e}"))?;
        let capacity = decoded.capacity();
        let spec: SignalSpec = decoded.spec().clone();
        let channels = spec.channels.count().max(1);
        let rate = spec.rate;
        if rate_opt.is_none() {
            rate_opt = Some(rate);
        }
        let mut sample_buf = SampleBuffer::<f32>::new(capacity as u64, spec);
        sample_buf.copy_interleaved_ref(decoded);
        let interleaved = sample_buf.samples();
        let frames = interleaved.len() / channels;
        let rate_f = rate as f64;

        for fi in 0..frames {
            let t = (frame_offset + fi as u64) as f64 / rate_f;
            if t > end_limit {
                break;
            }
            let mut mono = 0.0f32;
            for c in 0..channels {
                mono += interleaved[fi * channels + c];
            }
            mono /= channels as f32;
            for (wi, window) in windows.iter_mut().enumerate() {
                let needed = (window_secs * rate_f) as usize;
                if window.len() >= needed {
                    continue;
                }
                if t >= starts[wi] && t < starts[wi] + window_secs {
                    window.push(mono);
                }
            }
        }
        frame_offset += frames as u64;
    }

    if windows.iter().all(|w| w.is_empty()) {
        return Err(anyhow!("no audio samples decoded"));
    }
    let rate = rate_opt.or(params.sample_rate).unwrap_or(44_100);
    let stats: Vec<WindowStats> = windows
        .iter()
        .filter(|w| !w.is_empty())
        .map(|w| analyze_window(w, rate))
        .collect();

    let mut feature = EqFeatureFile::default();
    let n = stats.len() as f32;
    let mut variation = 0.0f32;
    for s in &stats {
        feature.rms += s.rms / n;
        feature.centroid += s.centroid / n;
        feature.rolloff += s.rolloff / n;
        feature.zcr += s.zcr / n;
    }
    // 相对化到全局均值，只保留频谱倾斜，避免整体响度影响曲线。
    let mut global_mean = 0.0f64;
    for s in &stats {
        for p in s.band_power {
            global_mean += p;
        }
    }
    global_mean /= (stats.len() * BAND_COUNT) as f64;
    let mut relatives: Vec<[f32; BAND_COUNT]> = Vec::with_capacity(stats.len());
    for s in &stats {
        let mut relative = [0.0f32; BAND_COUNT];
        for i in 0..BAND_COUNT {
            let db = 10.0 * ((s.band_power[i] / global_mean.max(f64::EPSILON)) as f32).log10();
            relative[i] = if db.is_finite() { db.max(-60.0) } else { -60.0 };
            feature.band_energy_db[i] += relative[i] / n;
        }
        relatives.push(relative);
    }
    for relative in &relatives {
        for i in 0..BAND_COUNT {
            variation = variation.max((relative[i] - feature.band_energy_db[i]).abs());
        }
    }
    feature.variation = variation;
    Ok(feature)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_hash_is_stable_and_sensitive() {
        assert_eq!(
            identity_hash("Alan Walker", "Faded", Some(210_400)),
            identity_hash("alan walker", "FADED", Some(210_999))
        );
        assert_ne!(
            identity_hash("Alan Walker", "Faded", Some(210_400)),
            identity_hash("Alan Walker", "Faded", Some(212_000))
        );
    }

    #[test]
    fn feature_file_roundtrip() {
        let mut feature = EqFeatureFile::default();
        for i in 0..BAND_COUNT {
            feature.band_energy_db[i] = i as f32 - 4.5;
        }
        feature.rms = 0.25;
        feature.variation = 1.5;
        let root = std::env::temp_dir().join("kqk_eq_feature_roundtrip");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let id = identity_hash("Artist", "Title", Some(123_000));
        write_feature(&root, id.clone().as_str(), &feature).unwrap();
        let loaded = read_feature(&root, &id).unwrap();
        assert_eq!(loaded.band_energy_db, feature.band_energy_db);
        assert!((loaded.rms - feature.rms).abs() < 1e-6);
        assert!((loaded.variation - feature.variation).abs() < 1e-6);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn gains_are_ten_bands_finite_and_clamped() {
        let mut feature = EqFeatureFile::default();
        feature.band_energy_db = [12.0, -12.0, 6.0, -6.0, 3.0, -3.0, 9.0, -9.0, 0.0, 99.0];
        let gains = gains_from_feature(&feature);
        assert_eq!(gains.len(), BAND_COUNT);
        assert!(gains.iter().all(|g| g.is_finite()));
        assert!(gains.iter().all(|g| g.abs() <= GAIN_LIMIT));
    }

    #[test]
    fn gains_are_quantized_to_half_db_and_clamped() {
        let mut invalid = EqFeatureFile::default();
        invalid.rms = 0.1;
        invalid.band_energy_db[0] = f32::NAN;
        invalid.band_energy_db[1] = f32::INFINITY;
        let bad_gains = gains_from_feature(&invalid);
        assert_eq!(bad_gains.len(), BAND_COUNT);
        assert_eq!(bad_gains[0], 0.0);
        assert_eq!(bad_gains[1], 0.0);

        let mut feature = EqFeatureFile::default();
        feature.rms = 0.1;
        feature.band_energy_db = [
            0.376, -2.17, 7.31, -9.44, 1.05, -0.66, -99.0, 0.0, 42.0, 3.14,
        ];
        let gains = gains_from_feature(&feature);
        assert_eq!(gains.len(), BAND_COUNT);
        assert!(gains.iter().all(|g| g.is_finite()));
        assert!(gains.iter().all(|g| g.abs() <= GAIN_LIMIT));
        assert!(gains.iter().all(|g| ((g * 2.0) - (g * 2.0).round()).abs() < 1e-9));
    }

    /// v0.24.6：守住「不同曲不同曲线」——旧实现二次去均值+固定倾斜主导会让所有曲趋同。
    #[test]
    fn distinct_spectra_yield_distinct_gains() {
        let mut low_heavy = EqFeatureFile::default(); // 低频能量高
        low_heavy.rms = 0.2;
        low_heavy.band_energy_db = [8.0, 6.0, 4.0, 2.0, 0.0, -1.0, -2.0, -3.0, -4.0, -5.0];
        let mut high_heavy = EqFeatureFile::default(); // 高频能量高
        high_heavy.rms = 0.2;
        high_heavy.band_energy_db = [-5.0, -4.0, -3.0, -2.0, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0];

        let a = gains_from_feature(&low_heavy);
        let b = gains_from_feature(&high_heavy);
        // 两条曲线必须真的不同（低频段与高频段符号相反）。
        assert_ne!(a, b, "不同频谱不得产出相同增益曲线");
        assert!(a[0] < 0.0 && a[9] > 0.0, "低频重的曲应压低音抬高频");
        assert!(b[0] > 0.0 && b[9] < 0.0, "高频重的曲应抬低音压高频");
        // 不能全部撞 ±3 限幅抹平成同一形状。
        assert!(a.iter().filter(|g| g.abs() < GAIN_LIMIT).count() >= 3);
    }

    fn test_job(id: &str) -> EqAnalysisJob {
        EqAnalysisJob {
            identity: id.to_string(),
            file_path: PathBuf::from("test.mp3"),
            duration_secs: Some(120),
            display: id.to_string(),
            format_hint: Some("mp3".to_string()),
        }
    }

    #[test]
    fn priority_moves_pending_to_front_and_skips_current() {
        let q = EqAnalysisQueue::default();
        q.enqueue(vec![test_job("a"), test_job("b")], false);
        q.enqueue(vec![test_job("b")], true);
        let (job, gen) = q.begin().unwrap();
        assert_eq!(job.identity, "b");
        q.finish(true, gen);

        let (job, gen) = q.begin().unwrap();
        assert_eq!(job.identity, "a");
        q.enqueue(vec![test_job("a")], true);
        assert_eq!(q.status().pending, 0);
        q.finish(true, gen);
    }

    #[test]
    fn normal_enqueue_keeps_existing_pending_job() {
        let q = EqAnalysisQueue::default();
        q.enqueue(vec![test_job("a"), test_job("b")], false);
        assert_eq!(q.status().pending, 2);
        // 模拟启动 / 扫描 / 导入三次普通补漏：重复身份不得丢任务、不得改变顺序。
        q.enqueue(vec![test_job("b")], false);
        q.enqueue(vec![test_job("a"), test_job("b")], false);
        assert_eq!(q.status().pending, 2);
        let (job, gen) = q.begin().unwrap();
        assert_eq!(job.identity, "a");
        q.finish(true, gen);
        let (job, gen) = q.begin().unwrap();
        assert_eq!(job.identity, "b");
        q.finish(true, gen);
        assert_eq!(q.status().pending, 0);
    }

    #[test]
    fn stale_generation_finish_is_ignored() {
        let q = EqAnalysisQueue::default();
        q.enqueue(vec![test_job("a")], false);
        let (_job, old_gen) = q.begin().unwrap();
        q.reset(vec![test_job("c")]);
        q.finish(true, old_gen);
        assert_eq!(q.status().done, 0);
        let (job, new_gen) = q.begin().unwrap();
        assert_eq!(job.identity, "c");
        q.finish(true, new_gen);
        assert_eq!(q.status().done, 1);
    }

    #[test]
    fn skipped_is_snapshot_not_cumulative() {
        let q = EqAnalysisQueue::default();
        q.set_skipped(5);
        q.set_skipped(2);
        assert_eq!(q.status().skipped, 2);
    }

    #[test]
    fn silent_feature_yields_flat_gains() {
        let mut feature = EqFeatureFile::default();
        feature.band_energy_db = [-60.0; BAND_COUNT];
        feature.rms = 0.0;
        assert_eq!(gains_from_feature(&feature), vec![0.0; BAND_COUNT]);
    }

    #[test]
    fn analyze_generates_feature_from_wav() {
        let dir = std::env::temp_dir().join("kqk_eq_feature_wav");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tone.wav");
        let rate = 44_100u32;
        let samples = 44_100usize;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        let data_len = 36 + samples * 2;
        bytes.extend_from_slice(&(data_len as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(samples as u32 * 2).to_le_bytes());
        for i in 0..samples {
            let value = (i as f32 / rate as f32 * 440.0 * 2.0 * PI).sin() * 0.5;
            bytes.extend_from_slice(&((value * 32767.0) as i16).to_le_bytes());
        }
        fs::write(&path, bytes).unwrap();
        let feature = analyze_representative_segments(&path, Some(1), None).unwrap();
        assert!(feature.rms > 0.0);
        assert!(feature.band_energy_db.iter().all(|v| v.is_finite()));
        assert!(feature.centroid > 0.0);
        let _ = fs::remove_dir_all(&dir);
    }
}
