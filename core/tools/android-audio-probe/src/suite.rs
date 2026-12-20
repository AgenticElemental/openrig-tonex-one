//! The measurements, run on a background thread; the UI reads [`Status`].
//!
//! Every test drives openrig-audio's own streams the way the OpenRig apps do (the DI looper's
//! push / read, the router's top-up `render_block`, the monitor's `AudioRouteHandle`), so the
//! numbers are the apps' numbers, not a lower-level best case.
//!
//! - **Round trip** (per latency mode, streams reopened each run): a click every half second is
//!   played into the loop device and found again in its recording. Two figures: the wall-clock
//!   time from handing the click to `render_block` until `read_into` returns it (what a player
//!   hears through the app), and the same in stream frames (what loop alignment needs).
//! - **Output / input legs**: AAudio's own latency estimate of each stream (its timestamps), plus
//!   our render ring; the sum should match the round trip less the device's own processing.
//! - **Glitch run**: minutes of a looped 1 kHz tone, every captured sample checked (see
//!   [`GlitchDetector`]), plus the backend's xrun / short-callback counters.
//! - **Monitor route**: the loop device's input played on another output for a minute (the
//!   PC-outputs panel), with the router's telemetry.

use crate::config::{parse_hex, Config};
use crate::signal::{click, find_clicks, stats, tone, GlitchDetector, CLICK_LEN};
use openrig_audio::backend::{CaptureStream, RenderStream, StreamInfo, WaitOutcome};
use openrig_audio::{
    list_endpoints, AudioEndpoint, AudioRouteHandle, BufferPreference, ChannelMix, EndpointSelector, Flow, LatencyMode,
    RouteConfig, RoutePolicy,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// What the UI shows.
#[derive(Debug, Clone, Default)]
pub struct Status {
    pub running: bool,
    pub done: bool,
    pub phase: String,
    pub detail: String,
    /// 0..1 over the whole suite.
    pub progress: f32,
    /// Result lines in plain words, as they come.
    pub lines: Vec<String>,
    pub error: Option<String>,
    pub saved_to: Option<String>,
}

pub struct Suite {
    pub status: Arc<Mutex<Status>>,
    pub stop: Arc<AtomicBool>,
}

impl Default for Suite {
    fn default() -> Self {
        Self::new()
    }
}

impl Suite {
    pub fn new() -> Self {
        Self { status: Arc::new(Mutex::new(Status::default())), stop: Arc::new(AtomicBool::new(false)) }
    }

    pub fn snapshot(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Starts the whole suite on its own thread (no-op while one runs).
    pub fn start(&self, cfg: Config, dir: Option<PathBuf>) {
        {
            let Ok(mut s) = self.status.lock() else { return };
            if s.running {
                return;
            }
            *s = Status { running: true, phase: "Starting".into(), ..Default::default() };
        }
        self.stop.store(false, Ordering::Release);
        let (status, stop) = (self.status.clone(), self.stop.clone());
        let _ = thread::Builder::new().name("probe-suite".into()).spawn(move || {
            let mut run = Run { cfg, status: status.clone(), stop, report: Report::default(), t0: Instant::now(), weights: (0.0, 0.0) };
            let result = run.all();
            run.teardown();
            let saved = save(dir.as_deref(), &run.report);
            if let Ok(mut s) = status.lock() {
                s.running = false;
                s.done = true;
                s.progress = 1.0;
                if let Err(e) = result {
                    s.error = Some(e.to_string());
                }
                match saved {
                    Ok(p) => s.saved_to = Some(p),
                    Err(e) => s.lines.push(format!("Couldn't save the results: {e}")),
                }
                s.phase = if run.stop.load(Ordering::Acquire) { "Stopped".into() } else { "Done".into() };
                s.detail.clear();
            }
        });
    }
}

#[derive(Debug, Default, Serialize)]
struct Report {
    probe_version: String,
    started_unix: u64,
    device: Value,
    config: Value,
    outputs: Vec<AudioEndpoint>,
    inputs: Vec<AudioEndpoint>,
    loop_output: Option<String>,
    loop_input: Option<String>,
    midi: Vec<String>,
    latency_runs: Vec<Value>,
    latency_summary: Vec<Value>,
    glitch: Option<Value>,
    monitor: Option<Value>,
    lines: Vec<String>,
}

struct Run {
    cfg: Config,
    status: Arc<Mutex<Status>>,
    stop: Arc<AtomicBool>,
    report: Report,
    t0: Instant,
    /// Progress bookkeeping: (seconds done, seconds planned).
    weights: (f64, f64),
}

const RATE: u32 = 48_000;
/// Clicks are half a second apart: more than any round trip this probe expects (≤ 400 ms).
const CLICK_SPACING: usize = 24_000;
const LEAD_IN: usize = 24_000;

fn info_json(i: &StreamInfo) -> Value {
    json!({
        "rate": i.format.sample_rate, "channels": i.format.channels, "mode": format!("{:?}", i.actual_mode),
        "period_frames": i.period_frames, "buffer_frames": i.buffer_frames, "queue_frames": i.queue_frames,
        "note": i.fallback_reason,
    })
}

#[cfg(target_os = "android")]
fn cap_stats(c: &CaptureStream) -> Value {
    serde_json::to_value(c.stats()).unwrap_or(Value::Null)
}
#[cfg(target_os = "android")]
fn ren_stats(r: &RenderStream) -> Value {
    serde_json::to_value(r.stats()).unwrap_or(Value::Null)
}
#[cfg(not(target_os = "android"))]
fn cap_stats(_c: &CaptureStream) -> Value {
    Value::Null
}
#[cfg(not(target_os = "android"))]
fn ren_stats(_r: &RenderStream) -> Value {
    Value::Null
}

fn now_ns(t0: Instant) -> u64 {
    t0.elapsed().as_nanos() as u64
}

fn ms(v: f64) -> String {
    format!("{v:.1}")
}

fn range(v: &[f64]) -> String {
    match stats(v) {
        Some((med, lo, hi)) => format!("{} – {} ms (median {})", ms(lo), ms(hi), ms(med)),
        None => "—".into(),
    }
}

impl Run {
    fn set(&self, phase: &str, detail: &str) {
        log::info!("{phase}: {detail}");
        if let Ok(mut s) = self.status.lock() {
            s.phase = phase.into();
            s.detail = detail.into();
            let (done, total) = self.weights;
            s.progress = if total > 0.0 { (done / total).min(0.99) as f32 } else { 0.0 };
        }
    }

    fn line(&mut self, text: String) {
        log::info!("{text}");
        self.report.lines.push(text.clone());
        if let Ok(mut s) = self.status.lock() {
            s.lines.push(text);
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn advance(&mut self, secs: f64) {
        self.weights.0 += secs;
    }

    fn all(&mut self) -> anyhow::Result<()> {
        let started = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        self.report.probe_version = crate::version().into();
        self.report.started_unix = started;
        self.report.device = device_facts();
        self.report.config = serde_json::to_value(&self.cfg)?;

        let runs = self.cfg.modes.len() as f64 * self.cfg.latency_runs as f64;
        let run_secs = (LEAD_IN + CLICK_SPACING * self.cfg.clicks_per_run as usize + RATE as usize) as f64 / RATE as f64 + 0.5;
        self.weights = (0.0, runs * run_secs + self.cfg.glitch_minutes * 60.0 + self.cfg.monitor_seconds as f64 + 5.0);

        #[cfg(target_os = "android")]
        if !openrig_audio::android::record_permission_granted() {
            anyhow::bail!("Microphone permission missing: allow it (button above) and run again");
        }

        let (out_ep, in_ep) = self.wait_for_loop_device()?;
        self.report.loop_output = Some(out_ep.name.clone());
        self.report.loop_input = Some(in_ep.name.clone());
        self.line(format!("Loop: plays on {}, records {}", out_ep.name, in_ep.name));

        self.send_midi("setup", &self.cfg.setup.clone());

        for mode in self.cfg.modes.clone() {
            if self.stopped() {
                break;
            }
            self.latency_mode(mode, &out_ep, &in_ep);
        }
        if self.cfg.glitch_minutes > 0.0 && !self.stopped() {
            self.send_midi("glitch setup", &self.cfg.glitch_setup.clone());
            self.glitch_run(&out_ep, &in_ep);
        }
        if !self.cfg.monitor_output.is_empty() && self.cfg.monitor_seconds > 0 && !self.stopped() {
            self.monitor_route(&in_ep);
        }
        Ok(())
    }

    /// Lists devices, then waits (up to 30 min) for the loop device's output and input.
    fn wait_for_loop_device(&mut self) -> anyhow::Result<(AudioEndpoint, AudioEndpoint)> {
        let needle = vec![self.cfg.loop_device.clone()];
        let since = Instant::now();
        loop {
            let outs = list_endpoints(Flow::Playback).unwrap_or_default();
            let ins = list_endpoints(Flow::Recording).unwrap_or_default();
            let pick = |list: &[AudioEndpoint]| {
                if self.cfg.loop_device.is_empty() {
                    list.iter().find(|d| d.is_default).cloned()
                } else {
                    list.iter().find(|d| EndpointSelector::matches_name(&d.name, &needle)).cloned()
                }
            };
            if let (Some(o), Some(i)) = (pick(&outs), pick(&ins)) {
                self.report.outputs = outs;
                self.report.inputs = ins;
                // Let a just-plugged device's audio and MIDI settle before poking it.
                if since.elapsed() > Duration::from_millis(500) {
                    self.set("Found", &format!("{} — starting in 3 s", o.name));
                    thread::sleep(Duration::from_secs(3));
                }
                return Ok((o, i));
            }
            if self.stopped() {
                anyhow::bail!("stopped");
            }
            if since.elapsed() > Duration::from_secs(1800) {
                anyhow::bail!("{} never appeared", self.cfg.loop_device);
            }
            let what = if self.cfg.loop_device.is_empty() { "an audio device".to_string() } else { self.cfg.loop_device.clone() };
            self.set("Waiting", &format!("Plug in {what} (USB). The tests start on their own."));
            thread::sleep(Duration::from_millis(700));
        }
    }

    /// Sends hex messages to the configured MIDI port (retrying the port for 8 s after a plug-in).
    fn send_midi(&mut self, what: &str, msgs: &[String]) {
        if msgs.is_empty() || self.cfg.midi_port.is_empty() {
            return;
        }
        use openrig_midi::Backend;
        let mut backend = openrig_midi::OsBackend::new("OpenRig audio probe");
        let needle = vec![self.cfg.midi_port.clone()];
        let since = Instant::now();
        let port = loop {
            if let Some((key, _)) = backend.outputs().into_iter().find(|(_, n)| EndpointSelector::matches_name(n, &needle)) {
                break Some(key);
            }
            if since.elapsed() > Duration::from_secs(8) {
                break None;
            }
            thread::sleep(Duration::from_millis(300));
        };
        let Some(key) = port else {
            let note = format!("MIDI {what}: no port matching {:?}, messages not sent", self.cfg.midi_port);
            self.report.midi.push(note.clone());
            self.line(note);
            return;
        };
        match backend.open_output(&key) {
            Ok(mut out) => {
                let mut sent = 0;
                for m in msgs {
                    match parse_hex(m) {
                        Ok(bytes) => {
                            if out.send(&bytes) {
                                sent += 1;
                            }
                        }
                        Err(e) => self.report.midi.push(e),
                    }
                    thread::sleep(Duration::from_millis(30));
                }
                self.report.midi.push(format!("{what}: {sent}/{} sent", msgs.len()));
                thread::sleep(Duration::from_millis(self.cfg.settle_ms));
            }
            Err(e) => {
                let note = format!("MIDI {what}: couldn't open the port ({e})");
                self.report.midi.push(note.clone());
                self.line(note);
            }
        }
    }

    fn teardown(&mut self) {
        let msgs = self.cfg.teardown.clone();
        if !msgs.is_empty() {
            self.set("Teardown", "Putting the device back as it was");
            self.send_midi("teardown", &msgs);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Round trip

    fn latency_mode(&mut self, mode: LatencyMode, out_ep: &AudioEndpoint, in_ep: &AudioEndpoint) {
        let mut wall = Vec::new();
        let mut frames = Vec::new();
        let mut out_leg = Vec::new();
        let mut in_leg = Vec::new();
        let mut opens = Vec::new();
        let mut granted = String::new();
        let mut errors = Vec::new();
        for run in 1..=self.cfg.latency_runs {
            if self.stopped() {
                break;
            }
            self.set("Round trip", &format!("{} · run {run} of {}", mode.label(), self.cfg.latency_runs));
            let r = self.latency_run(mode, out_ep, in_ep);
            self.advance((LEAD_IN + CLICK_SPACING * self.cfg.clicks_per_run as usize + RATE as usize) as f64 / RATE as f64 + 0.5);
            let rt: Vec<f64> = r["round_trip_ms"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            if let Some((m, _, _)) = stats(&rt) {
                wall.push(m);
            }
            if let Some(f) = r["round_trip_frames_median"].as_f64() {
                frames.push(f / RATE as f64 * 1000.0);
            }
            for (key, v) in [("output_leg_ms", &mut out_leg), ("input_leg_ms", &mut in_leg), ("open_ms", &mut opens)] {
                if let Some(x) = r[key].as_f64() {
                    v.push(x);
                }
            }
            if granted.is_empty() {
                if let (Some(o), Some(i)) = (r["output"]["mode"].as_str(), r["input"]["mode"].as_str()) {
                    let b = r["output"]["period_frames"].as_u64().unwrap_or(0);
                    granted = format!("granted out {o} / in {i}, burst {b} frames");
                    for side in ["output", "input"] {
                        if let Some(n) = r[side]["note"].as_str() {
                            granted.push_str(&format!("; {side}: {n}"));
                        }
                    }
                }
            }
            if let Some(e) = r["error"].as_str() {
                errors.push(e.to_string());
            }
            self.report.latency_runs.push(r);
        }
        let summary = json!({
            "mode": format!("{mode:?}"), "granted": granted,
            "round_trip_ms": stats(&wall).map(|(m, lo, hi)| json!({"median": m, "min": lo, "max": hi})),
            "round_trip_frames_ms": stats(&frames).map(|(m, lo, hi)| json!({"median": m, "min": lo, "max": hi})),
            "output_leg_ms": stats(&out_leg).map(|(m, lo, hi)| json!({"median": m, "min": lo, "max": hi})),
            "input_leg_ms": stats(&in_leg).map(|(m, lo, hi)| json!({"median": m, "min": lo, "max": hi})),
            "open_ms": stats(&opens).map(|(m, lo, hi)| json!({"median": m, "min": lo, "max": hi})),
            "runs_ok": wall.len(), "errors": errors,
        });
        self.report.latency_summary.push(summary);
        let mut text = format!("{}: round trip {} over {} runs", mode.label(), range(&wall), wall.len());
        if !out_leg.is_empty() || !in_leg.is_empty() {
            text.push_str(&format!(" · output leg {} · input leg {}", range(&out_leg), range(&in_leg)));
        }
        if !granted.is_empty() {
            text.push_str(&format!(" · {granted}"));
        }
        if let Some(e) = errors.first() {
            text.push_str(&format!(" · error: {e}"));
        }
        self.line(text);
    }

    /// One run: open both streams, play the click train, record it, time each click.
    fn latency_run(&mut self, mode: LatencyMode, out_ep: &AudioEndpoint, in_ep: &AudioEndpoint) -> Value {
        let t_open = Instant::now();
        let mut ren = match RenderStream::open(&out_ep.id, mode, BufferPreference::AutoLowest, true) {
            Ok(r) => r,
            Err(e) => return json!({"mode": format!("{mode:?}"), "error": format!("output: {e:#}")}),
        };
        let mut cap = match CaptureStream::open(&in_ep.id, mode, BufferPreference::AutoLowest, true) {
            Ok(c) => c,
            Err(e) => return json!({"mode": format!("{mode:?}"), "error": format!("input: {e:#}")}),
        };
        let open_ms = t_open.elapsed().as_secs_f64() * 1000.0;
        let (out_info, in_info) = (ren.info().clone(), cap.info().clone());
        let clicks = self.cfg.clicks_per_run as usize;
        let total = LEAD_IN + CLICK_SPACING * clicks + RATE as usize;
        let t0 = self.t0;
        let stop = Arc::new(AtomicBool::new(false));

        if let Err(e) = cap.start().and_then(|_| ren.start()) {
            return json!({"mode": format!("{mode:?}"), "error": format!("start: {e:#}")});
        }

        // Capture: keep every frame, and when each block reached us.
        let cap_stop = stop.clone();
        let cap_thread = thread::spawn(move || {
            let _rt = cap.realtime_guard();
            let mut rec: Vec<f32> = Vec::with_capacity(total * 2);
            let mut blocks: Vec<(usize, u64)> = Vec::with_capacity(total / 32);
            let mut scratch = Vec::with_capacity(4096);
            let mut mid_stats = Value::Null;
            let mut lost = false;
            while !cap_stop.load(Ordering::Acquire) {
                match cap.wait(100) {
                    WaitOutcome::Ready => match cap.read_into(&mut scratch) {
                        Ok(n) if n > 0 => {
                            blocks.push((rec.len(), now_ns(t0)));
                            rec.extend(scratch.iter().map(|f| 0.5 * (f[0] + f[1])));
                            if mid_stats.is_null() && rec.len() > total / 2 {
                                mid_stats = cap_stats(&cap);
                            }
                        }
                        Ok(_) => {}
                        Err(_) => {
                            lost = true;
                            break;
                        }
                    },
                    WaitOutcome::Timeout => {}
                    WaitOutcome::Failed => {
                        lost = true;
                        break;
                    }
                }
            }
            (rec, blocks, mid_stats, cap_stats(&cap), lost)
        });

        // Render: the router's top-up loop, with the click train; note when each click is handed over.
        let ren_stop = stop.clone();
        let ren_thread = thread::spawn(move || {
            let _rt = ren.realtime_guard();
            let c = click();
            let mut pos = 0usize;
            let mut handed: Vec<u64> = vec![0; clicks];
            let mut scratch = Vec::with_capacity(4096);
            let mut mid_stats = Value::Null;
            let mut lost = false;
            while !ren_stop.load(Ordering::Acquire) && pos < total {
                match ren.wait(100) {
                    WaitOutcome::Ready => {
                        let t = now_ns(t0);
                        let res = ren.render_block(ChannelMix::Stereo, 1.0, &mut scratch, |out| {
                            for f in out.iter_mut() {
                                let k = pos.wrapping_sub(LEAD_IN);
                                let v = if pos >= LEAD_IN && k / CLICK_SPACING < clicks && k % CLICK_SPACING < CLICK_LEN {
                                    if k.is_multiple_of(CLICK_SPACING) {
                                        handed[k / CLICK_SPACING] = t;
                                    }
                                    c[k % CLICK_SPACING]
                                } else {
                                    0.0
                                };
                                *f = [v, v];
                                pos += 1;
                            }
                        });
                        if res.is_err() {
                            lost = true;
                            break;
                        }
                        if mid_stats.is_null() && pos > total / 2 {
                            mid_stats = ren_stats(&ren);
                        }
                    }
                    WaitOutcome::Timeout => {}
                    WaitOutcome::Failed => {
                        lost = true;
                        break;
                    }
                }
            }
            // Let the tail play out.
            let tail = Instant::now();
            while tail.elapsed() < Duration::from_millis(400) && !lost {
                if ren.wait(100) == WaitOutcome::Ready {
                    let _ = ren.render_block(ChannelMix::Stereo, 1.0, &mut scratch, |out| out.fill([0.0; 2]));
                }
            }
            (handed, mid_stats, ren_stats(&ren), lost)
        });

        let (handed, ren_mid, ren_end, ren_lost) = ren_thread.join().unwrap_or_else(|_| (Vec::new(), Value::Null, Value::Null, true));
        stop.store(true, Ordering::Release);
        let (rec, blocks, cap_mid, cap_end, cap_lost) =
            cap_thread.join().unwrap_or_else(|_| (Vec::new(), Vec::new(), Value::Null, Value::Null, true));

        let (peaks, level) = find_clicks(&rec, CLICK_SPACING / 2);
        let mut rt_ms = Vec::new();
        let mut rt_frames = Vec::new();
        let mut error: Option<String> = None;
        if ren_lost || cap_lost {
            error = Some("the device went away during the run".into());
        } else if peaks.len() != clicks {
            error = Some(format!(
                "found {} of {clicks} clicks (recording peak {:.1} dBFS): is the loop on?",
                peaks.len(),
                20.0 * level.max(1e-9).log10()
            ));
        } else {
            for (k, &p) in peaks.iter().enumerate() {
                // When the block holding the click's first frame reached us.
                let idx = blocks.partition_point(|&(start, _)| start <= p).saturating_sub(1);
                if let Some(&(_, t_read)) = blocks.get(idx) {
                    if handed[k] > 0 {
                        rt_ms.push((t_read as f64 - handed[k] as f64) / 1e6);
                    }
                }
                rt_frames.push(p as f64 - (LEAD_IN + k * CLICK_SPACING) as f64);
            }
        }
        let leg = |v: &Value| v["device_latency_ms"].as_f64();
        let ring_ms = ren_mid["ring_target_frames"].as_f64().map(|f| f / out_info.format.sample_rate.max(1) as f64 * 1000.0);
        let output_leg = leg(&ren_mid).map(|d| d + ring_ms.unwrap_or(0.0));
        json!({
            "mode": format!("{mode:?}"),
            "open_ms": open_ms,
            "output": info_json(&out_info), "input": info_json(&in_info),
            "round_trip_ms": rt_ms,
            "round_trip_frames": rt_frames,
            "round_trip_frames_median": stats(&rt_frames).map(|s| s.0),
            "output_leg_ms": output_leg,
            "input_leg_ms": leg(&cap_mid),
            "recording_peak": level,
            "output_stats_mid": ren_mid, "output_stats_end": ren_end,
            "input_stats_mid": cap_mid, "input_stats_end": cap_end,
            "error": error,
        })
    }

    // -----------------------------------------------------------------------------------------
    // Glitch run

    fn glitch_run(&mut self, out_ep: &AudioEndpoint, in_ep: &AudioEndpoint) {
        let mode = self.cfg.glitch_mode;
        let secs = (self.cfg.glitch_minutes * 60.0).round().max(1.0) as u64;
        self.set("Glitch run", &format!("{} · {} min of a looped 1 kHz tone", mode.label(), self.cfg.glitch_minutes));
        let opened = RenderStream::open(&out_ep.id, mode, BufferPreference::AutoLowest, true)
            .and_then(|r| CaptureStream::open(&in_ep.id, mode, BufferPreference::AutoLowest, true).map(|c| (r, c)));
        let (mut ren, mut cap) = match opened {
            Ok(s) => s,
            Err(e) => {
                self.report.glitch = Some(json!({"error": format!("{e:#}")}));
                self.line(format!("Glitch run: couldn't open the streams ({e:#})"));
                return;
            }
        };
        let (out_info, in_info) = (ren.info().clone(), cap.info().clone());
        if let Err(e) = cap.start().and_then(|_| ren.start()) {
            self.report.glitch = Some(json!({"error": format!("start: {e:#}")}));
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let amp = 0.25f32; // -12 dBFS
        let rate = in_info.format.sample_rate;

        let det = Arc::new(Mutex::new(GlitchDetector::new(rate)));
        let cap_det = det.clone();
        let cap_stop = stop.clone();
        let cap_thread = thread::spawn(move || {
            let _rt = cap.realtime_guard();
            let mut scratch = Vec::with_capacity(4096);
            let mut mono = Vec::with_capacity(4096);
            let mut lost = false;
            let mut frames = 0u64;
            while !cap_stop.load(Ordering::Acquire) {
                match cap.wait(100) {
                    WaitOutcome::Ready => match cap.read_into(&mut scratch) {
                        Ok(n) if n > 0 => {
                            mono.clear();
                            mono.extend(scratch.iter().map(|f| 0.5 * (f[0] + f[1])));
                            frames += n as u64;
                            if let Ok(mut d) = cap_det.lock() {
                                d.push_block(&mono);
                            }
                        }
                        Ok(_) => {}
                        Err(_) => {
                            lost = true;
                            break;
                        }
                    },
                    WaitOutcome::Timeout => {}
                    WaitOutcome::Failed => {
                        lost = true;
                        break;
                    }
                }
            }
            (cap_stats(&cap), frames, lost)
        });
        let ren_stop = stop.clone();
        let ren_thread = thread::spawn(move || {
            let _rt = ren.realtime_guard();
            let mut n = 0u64;
            let mut scratch = Vec::with_capacity(4096);
            let mut lost = false;
            let mut per_minute = Vec::new();
            let mut next = Instant::now() + Duration::from_secs(60);
            while !ren_stop.load(Ordering::Acquire) {
                match ren.wait(100) {
                    WaitOutcome::Ready => {
                        let res = ren.render_block(ChannelMix::Stereo, 1.0, &mut scratch, |out| {
                            for f in out.iter_mut() {
                                let v = tone(n, amp);
                                *f = [v, v];
                                n += 1;
                            }
                        });
                        if res.is_err() {
                            lost = true;
                            break;
                        }
                        if Instant::now() >= next {
                            next += Duration::from_secs(60);
                            per_minute.push(ren_stats(&ren));
                        }
                    }
                    WaitOutcome::Timeout => {}
                    WaitOutcome::Failed => {
                        lost = true;
                        break;
                    }
                }
            }
            (ren_stats(&ren), per_minute, n, lost)
        });

        let start = Instant::now();
        let mut last_events = 0;
        while start.elapsed() < Duration::from_secs(secs) && !self.stopped() && !ren_thread.is_finished() && !cap_thread.is_finished() {
            thread::sleep(Duration::from_millis(1000));
            let (events, checked) = det.lock().map(|d| (d.events.len(), d.checked_frames())).unwrap_or((0, 0));
            let el = start.elapsed().as_secs();
            self.advance(1.0);
            self.set(
                "Glitch run",
                &format!("{}:{:02} of {}:00 · {} glitches · {:.0} s checked", el / 60, el % 60, secs / 60, events, checked as f64 / rate as f64),
            );
            if events > last_events {
                last_events = events;
            }
        }
        stop.store(true, Ordering::Release);
        let (ren_end, per_minute, played, ren_lost) = ren_thread.join().unwrap_or((Value::Null, Vec::new(), 0, true));
        let (cap_end, captured, cap_lost) = cap_thread.join().unwrap_or((Value::Null, 0, true));
        let d = det.lock().map(|d| {
            (
                d.events.iter().map(|g| json!({"at_s": g.frame as f64 / rate as f64, "size": g.size})).collect::<Vec<_>>(),
                d.events.len(),
                d.checked_frames(),
                d.floor,
                d.silent_frames,
                d.amplitude(),
            )
        });
        let Ok((events, count, checked, floor, silent, level)) = d else { return };
        let checked_s = checked as f64 / rate as f64;
        let n = |v: &Value, k: &str| v[k].as_u64().unwrap_or(0);
        self.report.glitch = Some(json!({
            "mode": format!("{mode:?}"),
            "output": info_json(&out_info), "input": info_json(&in_info),
            "seconds_planned": secs, "seconds_checked": checked_s,
            "glitches": count, "events": events,
            "loop_level": level, "residual_floor": floor, "silent_frames": silent,
            "frames_played": played, "frames_captured": captured,
            "output_stats_end": ren_end, "input_stats_end": cap_end, "output_stats_per_minute": per_minute,
            "lost": ren_lost || cap_lost,
        }));
        let mut text = if checked == 0 {
            format!("Glitch run: the tone never came back steadily (level {:.1} dBFS): is the loop on?", 20.0 * level.max(1e-9).log10())
        } else {
            format!("Glitch run ({}): {count} glitches in {:.1} min checked", mode.label(), checked_s / 60.0)
        };
        text.push_str(&format!(
            " · output: {} AAudio underruns, {} short callbacks, ring {} frames, AAudio buffer {} frames · input: {} AAudio overruns, {} dropped blocks · worst callback gap out {} µs / in {} µs",
            n(&ren_end, "aaudio_xruns"),
            n(&ren_end, "ring_short_events"),
            n(&ren_end, "ring_target_frames"),
            n(&ren_end, "buffer_frames"),
            n(&cap_end, "aaudio_xruns"),
            n(&cap_end, "ring_short_events"),
            per_minute.iter().map(|v| n(v, "max_callback_gap_us")).max().unwrap_or(0).max(n(&ren_end, "max_callback_gap_us")),
            n(&cap_end, "max_callback_gap_us"),
        ));
        if ren_lost || cap_lost {
            text.push_str(" · the device went away");
        }
        self.line(text);
    }

    // -----------------------------------------------------------------------------------------
    // Monitor route

    fn monitor_route(&mut self, in_ep: &AudioEndpoint) {
        let outs = list_endpoints(Flow::Playback).unwrap_or_default();
        let needle = vec![self.cfg.monitor_output.clone()];
        let Some(dest) = outs
            .iter()
            .find(|d| d.id == self.cfg.monitor_output)
            .or_else(|| outs.iter().find(|d| EndpointSelector::matches_name(&d.name, &needle) || d.id.starts_with(&self.cfg.monitor_output)))
            .cloned()
        else {
            self.line(format!("Monitor route: no output matching {:?}", self.cfg.monitor_output));
            return;
        };
        self.set("Monitor route", &format!("{} → {} for {} s", in_ep.name, dest.name, self.cfg.monitor_seconds));
        let route = AudioRouteHandle::start(
            RouteConfig {
                enabled: true,
                source: Some(EndpointSelector::ById(in_ep.id.clone())),
                destination: Some(EndpointSelector::ById(dest.id.clone())),
                mode: LatencyMode::SharedLowLatency,
                buffer: BufferPreference::AutoLowest,
                allow_fallback: true,
                mix: ChannelMix::Stereo,
                gain_db: -60.0, // silent: a test, not a performance
            },
            RoutePolicy { label: "probe-monitor".into(), capture_mode_override: None },
        );
        let start = Instant::now();
        let mut lat = Vec::new();
        let mut last = None;
        while start.elapsed() < Duration::from_secs(self.cfg.monitor_seconds) && !self.stopped() {
            thread::sleep(Duration::from_secs(1));
            self.advance(1.0);
            let t = route.telemetry();
            if t.active {
                lat.push(t.estimated_latency_ms as f64);
            }
            self.set("Monitor route", &t.summary_line());
            last = Some(t);
        }
        drop(route);
        let Some(t) = last else { return };
        self.report.monitor = Some(json!({
            "source": in_ep.name, "destination": dest.name, "active": t.active,
            "estimated_latency_ms": stats(&lat).map(|(m, lo, hi)| json!({"median": m, "min": lo, "max": hi})),
            "capture_period_frames": t.capture_period_frames, "render_period_frames": t.render_period_frames,
            "capture_rate": t.capture_rate, "render_rate": t.render_rate,
            "drift_ppm": t.drift_ppm, "xruns": t.xruns, "note": t.status_note,
        }));
        self.line(format!(
            "Monitor route {} → {}: openrig-audio's estimate {} (its buffers only, not the speaker's own delay) · {} xruns in {} s · burst in {} / out {} frames{}",
            in_ep.name,
            dest.name,
            range(&lat),
            t.xruns,
            self.cfg.monitor_seconds,
            t.capture_period_frames,
            t.render_period_frames,
            t.status_note.map(|n| format!(" · {n}")).unwrap_or_default()
        ));
    }
}

/// Phone / tablet facts for the report (`getprop` is readable from an app).
fn device_facts() -> Value {
    let prop = |k: &str| {
        std::process::Command::new("getprop")
            .arg(k)
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    };
    json!({
        "manufacturer": prop("ro.product.manufacturer"), "model": prop("ro.product.model"),
        "device": prop("ro.product.device"), "android": prop("ro.build.version.release"),
        "sdk": prop("ro.build.version.sdk"), "soc": prop("ro.soc.model"),
        "aaudio_mmap_policy": prop("aaudio.mmap_policy"), "aaudio_mmap_exclusive_policy": prop("aaudio.mmap_exclusive_policy"),
        "low_latency_feature": prop("ro.config.low_latency"),
    })
}

/// Writes `results-<unix time>.json` and a plain-words `.txt` beside it.
fn save(dir: Option<&std::path::Path>, report: &Report) -> anyhow::Result<String> {
    let dir = dir.ok_or_else(|| anyhow::anyhow!("no files folder"))?;
    let base = format!("results-{}", report.started_unix);
    let json_path = dir.join(format!("{base}.json"));
    std::fs::write(&json_path, serde_json::to_vec_pretty(report)?)?;
    let mut txt = format!(
        "OpenRig audio probe {} · {} {} · Android {} (API {})\n\n",
        report.probe_version,
        report.device["manufacturer"].as_str().unwrap_or(""),
        report.device["model"].as_str().unwrap_or(""),
        report.device["android"].as_str().unwrap_or(""),
        report.device["sdk"].as_str().unwrap_or("")
    );
    for l in &report.lines {
        txt.push_str(l);
        txt.push('\n');
    }
    std::fs::write(dir.join(format!("{base}.txt")), txt)?;
    Ok(json_path.display().to_string())
}
