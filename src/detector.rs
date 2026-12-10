use crate::config::AppConfig;
use crate::logging::sanitize_log_line;
use crate::platform;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallDirection {
    Incoming,
    Outgoing,
}

#[derive(Debug, Clone)]
pub enum DetectorEvent {
    CallStarted {
        direction: CallDirection,
        source: String,
    },
    CallEnded {
        reason: String,
    },
    RingingTick,
}

#[derive(Debug, Clone)]
struct RingState {
    active: bool,
    direction: Option<CallDirection>,
    started_at: Option<Instant>,
    last_tick: Option<Instant>,
    cooldown_until: Option<Instant>,
}

impl Default for RingState {
    fn default() -> Self {
        Self {
            active: false,
            direction: None,
            started_at: None,
            last_tick: None,
            cooldown_until: None,
        }
    }
}

pub struct LogParseResult {
    pub start_incoming: bool,
    pub start_outgoing: bool,
    pub stop_reason: Option<&'static str>,
    pub webrtc_seen: bool,
}

/// Pure line parser for Bitrix24 Desktop's `bitrix24.log` (cross-platform Windows & macOS).
pub fn parse_bitrix_log_line(line: &str, current_dir: Option<&CallDirection>) -> LogParseResult {
    let mut res = LogParseResult {
        start_incoming: false,
        start_outgoing: false,
        stop_reason: None,
        webrtc_seen: false,
    };

    if line.contains("WebRtcAudioDeviceImpl::RenderData") {
        res.webrtc_seen = true;
        if current_dir.is_some() {
            res.stop_reason = Some("call_answered_webrtc");
        }
        return res;
    }

    if line.contains("BXDS_EC:topmost.show.html") {
        res.start_incoming = true;
        return res;
    }

    if line.contains("LocalFrame::Navigate") && line.contains("sync-wait=start") {
        res.start_outgoing = true;
        return res;
    }

    if line.contains("BXDW_EC:hide")
        || line.contains("BXDW_EC:close")
        || line.contains("HidePopup")
        || (line.contains("closing window [")
            && (line.contains("notification.show.html") || line.contains("topmost")))
    {
        if matches!(current_dir, Some(CallDirection::Incoming)) {
            res.stop_reason = Some("incoming_popup_closed");
        }
        return res;
    }

    if line.contains("TabStripModel::CloseTabs")
        || (line.contains("OnActiveTabChanged https://bitrix.ru/")
            && !line.contains("-> https://bitrix.ru/"))
    {
        if matches!(current_dir, Some(CallDirection::Outgoing)) {
            res.stop_reason = Some("outgoing_cancelled");
        }
        return res;
    }

    res
}

pub struct CallDetector {
    config: Arc<Mutex<AppConfig>>,
    stop_flag: Arc<AtomicBool>,
    ringing_flag: Arc<AtomicBool>,
    state: Arc<Mutex<RingState>>,
    handle: Option<JoinHandle<()>>,
}

impl CallDetector {
    pub fn start<F>(config: Arc<Mutex<AppConfig>>, on_event: F) -> Self
    where
        F: Fn(DetectorEvent) + Send + Sync + 'static,
    {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let ringing_flag = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(RingState::default()));

        let cfg_cl = Arc::clone(&config);
        let stop_cl = Arc::clone(&stop_flag);
        let ring_cl = Arc::clone(&ringing_flag);
        let state_cl = Arc::clone(&state);

        let handle = thread::Builder::new()
            .name("BitrixLogDetectorThread".to_string())
            .spawn(move || {
                detector_loop(cfg_cl, stop_cl, ring_cl, state_cl, on_event);
            })
            .expect("Failed to spawn BitrixLogDetectorThread");

        Self {
            config,
            stop_flag,
            ringing_flag,
            state,
            handle: Some(handle),
        }
    }

    pub fn is_ringing(&self) -> bool {
        self.ringing_flag.load(Ordering::Relaxed)
    }

    pub fn reset_call(&self, cooldown_sec: u64) {
        if let Ok(mut st) = self.state.lock() {
            st.active = false;
            st.direction = None;
            st.started_at = None;
            st.last_tick = None;
            st.cooldown_until = Some(Instant::now() + Duration::from_secs(cooldown_sec));
        }
        self.ringing_flag.store(false, Ordering::Relaxed);
    }

    pub fn update_config(&self, new_cfg: AppConfig) {
        if let Ok(mut cfg) = self.config.lock() {
            *cfg = new_cfg;
        }
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        self.ringing_flag.store(false, Ordering::Relaxed);
    }
}

impl Drop for CallDetector {
    fn drop(&mut self) {
        self.stop();
    }
}

fn detector_loop<F>(
    config: Arc<Mutex<AppConfig>>,
    stop_flag: Arc<AtomicBool>,
    ringing_flag: Arc<AtomicBool>,
    state: Arc<Mutex<RingState>>,
    on_event: F,
) where
    F: Fn(DetectorEvent) + Send + Sync + 'static,
{
    let mut tracked_path: Option<PathBuf> = None;
    let mut offset: u64 = 0;
    let mut partial_buf = String::new();
    let mut last_path_scan = Instant::now() - Duration::from_secs(10);

    log::info!("BitrixLogDetector loop started.");

    while !stop_flag.load(Ordering::Relaxed) {
        let cfg = config.lock().map(|g| g.clone()).unwrap_or_default();

        if tracked_path.is_none() || last_path_scan.elapsed() > Duration::from_secs(5) {
            last_path_scan = Instant::now();
            if let Some(found) = platform::find_bitrix_log_path(&cfg.bitrix_log_path) {
                if tracked_path.as_ref() != Some(&found) {
                    offset = fs::metadata(&found).map(|m| m.len()).unwrap_or(0);
                    partial_buf.clear();
                    log::info!(
                        "Tailing Bitrix24 log: {} (offset={offset})",
                        found.display()
                    );
                    tracked_path = Some(found);
                }
            }
        }

        if let Some(ref log_path) = tracked_path {
            if let Ok(meta) = fs::metadata(log_path) {
                let len = meta.len();
                if len < offset {
                    // File rotated or truncated
                    offset = 0;
                    partial_buf.clear();
                }
                if len > offset {
                    if let Ok(mut file) = File::open(log_path) {
                        if file.seek(SeekFrom::Start(offset)).is_ok() {
                            let mut bytes = Vec::new();
                            if file.read_to_end(&mut bytes).is_ok() {
                                offset += bytes.len() as u64;
                                partial_buf.push_str(&String::from_utf8_lossy(&bytes));

                                while let Some(nl) = partial_buf.find('\n') {
                                    let line: String = partial_buf.drain(..=nl).collect();
                                    let trimmed = line.trim_end_matches(['\r', '\n']);
                                    if !trimmed.is_empty() {
                                        process_log_line(
                                            trimmed,
                                            &cfg,
                                            &state,
                                            &ringing_flag,
                                            &on_event,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Handle active ringing timeout and periodic mute reinforcement
        let mut timeout_reached = false;
        let mut emit_tick = false;
        if let Ok(mut st) = state.lock() {
            if st.active {
                if let Some(started) = st.started_at {
                    if started.elapsed() >= Duration::from_secs(cfg.max_ring_duration_sec) {
                        st.active = false;
                        st.direction = None;
                        st.started_at = None;
                        st.last_tick = None;
                        ringing_flag.store(false, Ordering::Relaxed);
                        timeout_reached = true;
                    } else if st
                        .last_tick
                        .map(|t| t.elapsed() >= Duration::from_millis(500))
                        .unwrap_or(true)
                    {
                        st.last_tick = Some(Instant::now());
                        emit_tick = true;
                    }
                }
            }
        }

        if timeout_reached {
            on_event(DetectorEvent::CallEnded {
                reason: "max_duration_timeout".to_string(),
            });
        } else if emit_tick {
            on_event(DetectorEvent::RingingTick);
        }

        thread::sleep(Duration::from_millis(30));
    }
}

fn process_log_line<F>(
    line: &str,
    cfg: &AppConfig,
    state: &Arc<Mutex<RingState>>,
    ringing_flag: &Arc<AtomicBool>,
    on_event: &F,
) where
    F: Fn(DetectorEvent),
{
    let mut start_event: Option<(CallDirection, &'static str)> = None;
    let mut stop_reason: Option<String> = None;

    if let Ok(mut st) = state.lock() {
        let parsed = parse_bitrix_log_line(line, st.direction.as_ref());
        let now = Instant::now();

        if let Some(reason) = parsed.stop_reason {
            if st.active {
                st.active = false;
                st.direction = None;
                st.started_at = None;
                st.last_tick = None;
                ringing_flag.store(false, Ordering::Relaxed);
                stop_reason = Some(reason.to_string());
                log::debug!("Call end trigger: {} | {}", reason, sanitize_log_line(line));
            }
        } else if cfg.enabled && !st.active {
            let in_cooldown = st.cooldown_until.map(|c| now < c).unwrap_or(false);

            if !in_cooldown {
                if parsed.start_incoming && cfg.enable_incoming {
                    st.active = true;
                    st.direction = Some(CallDirection::Incoming);
                    st.started_at = Some(now);
                    st.last_tick = Some(now);
                    ringing_flag.store(true, Ordering::Relaxed);
                    start_event = Some((CallDirection::Incoming, "bitrix_log_incoming"));
                    log::debug!("Incoming trigger: {}", sanitize_log_line(line));
                } else if parsed.start_outgoing && cfg.enable_outgoing {
                    st.active = true;
                    st.direction = Some(CallDirection::Outgoing);
                    st.started_at = Some(now);
                    st.last_tick = Some(now);
                    ringing_flag.store(true, Ordering::Relaxed);
                    start_event = Some((CallDirection::Outgoing, "bitrix_log_outgoing"));
                    log::debug!("Outgoing trigger: {}", sanitize_log_line(line));
                }
            }
        }
    }

    if let Some((direction, source)) = start_event {
        on_event(DetectorEvent::CallStarted {
            direction,
            source: source.to_string(),
        });
    } else if let Some(reason) = stop_reason {
        on_event(DetectorEvent::CallEnded { reason });
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_bitrix_log_line, CallDetector, CallDirection, DetectorEvent};
    use crate::config::AppConfig;
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::Duration;

    #[test]
    fn incoming_start_and_close() {
        let s = parse_bitrix_log_line("[INFO] BXDS_EC:topmost.show.html opened", None);
        assert!(s.start_incoming);
        assert!(!s.start_outgoing);

        let e = parse_bitrix_log_line("[INFO] BXDW_EC:hide", Some(&CallDirection::Incoming));
        assert_eq!(e.stop_reason, Some("incoming_popup_closed"));
    }

    #[test]
    fn outgoing_start_answer_and_cancel() {
        let s = parse_bitrix_log_line(
            "LocalFrame::Navigate https://bitrix.ru/#sync-wait=start",
            None,
        );
        assert!(s.start_outgoing);

        let ans = parse_bitrix_log_line(
            "WebRtcAudioDeviceImpl::RenderData frame=1",
            Some(&CallDirection::Outgoing),
        );
        assert!(ans.webrtc_seen);
        assert_eq!(ans.stop_reason, Some("call_answered_webrtc"));

        let cancel = parse_bitrix_log_line(
            "OnActiveTabChanged https://bitrix.ru/ -> https://mycorp.bitrix24.ru/",
            Some(&CallDirection::Outgoing),
        );
        assert_eq!(cancel.stop_reason, Some("outgoing_cancelled"));
    }

    fn append_line(path: &std::path::Path, line: &str) {
        let mut f = OpenOptions::new().create(true).append(true).open(path).unwrap();
        writeln!(f, "{line}").unwrap();
        f.flush().unwrap();
    }

    #[test]
    fn end_to_end_settings_reactions_on_live_log_file() {
        let tmp_log = std::env::temp_dir().join(format!(
            "b24_test_log_{}_{}.log",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::write(&tmp_log, "initial line\n");

        let mut cfg = AppConfig::default();
        cfg.bitrix_log_path = tmp_log.to_string_lossy().to_string();
        cfg.enabled = true;
        cfg.enable_incoming = true;
        cfg.enable_outgoing = true;
        cfg.cooldown_after_reset_sec = 5;

        let shared_cfg = Arc::new(Mutex::new(cfg.clone()));
        let (tx, rx) = mpsc::channel::<DetectorEvent>();
        let mut detector = CallDetector::start(Arc::clone(&shared_cfg), move |ev| {
            let _ = tx.send(ev);
        });

        // Give detector thread time to open and seek to EOF
        std::thread::sleep(Duration::from_millis(120));

        // 1. Incoming call start -> stop
        append_line(&tmp_log, "[INFO] BXDS_EC:topmost.show.html");
        let ev = rx.recv_timeout(Duration::from_millis(600)).expect("incoming start");
        assert!(matches!(
            ev,
            DetectorEvent::CallStarted {
                direction: CallDirection::Incoming,
                ..
            }
        ));
        append_line(&tmp_log, "[INFO] BXDW_EC:hide");
        let ev = rx.recv_timeout(Duration::from_millis(600)).expect("incoming end");
        assert!(matches!(ev, DetectorEvent::CallEnded { ref reason } if reason == "incoming_popup_closed"));

        // 2. Outgoing call start -> answered via WebRTC
        append_line(&tmp_log, "LocalFrame::Navigate https://bitrix.ru/#sync-wait=start");
        let ev = rx.recv_timeout(Duration::from_millis(600)).expect("outgoing start");
        assert!(matches!(
            ev,
            DetectorEvent::CallStarted {
                direction: CallDirection::Outgoing,
                ..
            }
        ));
        append_line(&tmp_log, "WebRtcAudioDeviceImpl::RenderData ssrc=4");
        let ev = rx.recv_timeout(Duration::from_millis(600)).expect("outgoing answered");
        assert!(matches!(ev, DetectorEvent::CallEnded { ref reason } if reason == "call_answered_webrtc"));

        // 3. Disable incoming only (enable_incoming = false) -> incoming ignored, outgoing works
        cfg.enable_incoming = false;
        detector.update_config(cfg.clone());
        std::thread::sleep(Duration::from_millis(80));
        append_line(&tmp_log, "[INFO] BXDS_EC:topmost.show.html");
        assert!(rx.recv_timeout(Duration::from_millis(180)).is_err(), "incoming should be disabled");

        append_line(&tmp_log, "LocalFrame::Navigate https://bitrix.ru/#sync-wait=start");
        let ev = rx.recv_timeout(Duration::from_millis(600)).expect("outgoing still enabled");
        assert!(matches!(
            ev,
            DetectorEvent::CallStarted {
                direction: CallDirection::Outgoing,
                ..
            }
        ));
        append_line(&tmp_log, "TabStripModel::CloseTabs");
        let ev = rx.recv_timeout(Duration::from_millis(600)).expect("outgoing cancelled");
        assert!(matches!(ev, DetectorEvent::CallEnded { ref reason } if reason == "outgoing_cancelled"));

        // 4. Disable outgoing only (enable_incoming = true, enable_outgoing = false)
        cfg.enable_incoming = true;
        cfg.enable_outgoing = false;
        detector.update_config(cfg.clone());
        std::thread::sleep(Duration::from_millis(80));
        append_line(&tmp_log, "LocalFrame::Navigate https://bitrix.ru/#sync-wait=start");
        assert!(rx.recv_timeout(Duration::from_millis(180)).is_err(), "outgoing should be disabled");

        // 5. Global Pause (enabled = false) suppresses all calls
        cfg.enable_outgoing = true;
        cfg.enabled = false;
        detector.update_config(cfg.clone());
        std::thread::sleep(Duration::from_millis(80));
        append_line(&tmp_log, "[INFO] BXDS_EC:topmost.show.html");
        assert!(rx.recv_timeout(Duration::from_millis(180)).is_err(), "paused mode should ignore calls");

        // 6. Re-enable + manual reset cooldown + log truncation recovery
        cfg.enabled = true;
        detector.update_config(cfg);
        detector.reset_call(1);
        std::thread::sleep(Duration::from_millis(80));
        append_line(&tmp_log, "[INFO] BXDS_EC:topmost.show.html");
        assert!(rx.recv_timeout(Duration::from_millis(150)).is_err(), "cooldown should suppress trigger");

        std::thread::sleep(Duration::from_millis(950));
        // Simulate log rotation/truncation
        fs::write(&tmp_log, "[INFO] BXDS_EC:topmost.show.html\n").unwrap();
        let ev = rx.recv_timeout(Duration::from_millis(600)).expect("rotated log should trigger");
        assert!(matches!(
            ev,
            DetectorEvent::CallStarted {
                direction: CallDirection::Incoming,
                ..
            }
        ));

        detector.stop();
        let _ = fs::remove_file(&tmp_log);
    }
}
