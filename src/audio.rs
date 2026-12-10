use crate::platform;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug)]
enum AudioCommand {
    StartCall {
        path: PathBuf,
        volume: f32,
        fade_in_ms: u32,
    },
    StopCall,
    PlayTest {
        path: PathBuf,
        volume: f32,
        duration_sec: f32,
    },
    SetVolume(f32),
    EnsureMuted,
    Preload(PathBuf),
    Shutdown,
}

#[derive(Clone)]
pub struct AudioManager {
    tx: Sender<AudioCommand>,
}

impl AudioManager {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("AudioThread".to_string())
            .spawn(move || audio_loop(rx))
            .expect("Failed to spawn AudioThread");
        Self { tx }
    }

    pub fn start_call_override(&self, path: PathBuf, volume: f32, fade_in_ms: u32) {
        let _ = self.tx.send(AudioCommand::StartCall {
            path,
            volume: volume.clamp(0.0, 1.0),
            fade_in_ms,
        });
    }

    pub fn stop_call_override(&self) {
        let _ = self.tx.send(AudioCommand::StopCall);
    }

    pub fn play_test(&self, path: PathBuf, volume: f32, duration_sec: f32) {
        let _ = self.tx.send(AudioCommand::PlayTest {
            path,
            volume: volume.clamp(0.0, 1.0),
            duration_sec,
        });
    }

    pub fn set_live_volume(&self, volume: f32) {
        let _ = self.tx.send(AudioCommand::SetVolume(volume.clamp(0.0, 1.0)));
    }

    pub fn ensure_bitrix_muted(&self) {
        let _ = self.tx.send(AudioCommand::EnsureMuted);
    }

    pub fn preload(&self, path: PathBuf) {
        let _ = self.tx.send(AudioCommand::Preload(path));
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(AudioCommand::Shutdown);
    }
}

impl Default for AudioManager {
    fn default() -> Self {
        Self::new()
    }
}

pub fn check_audio_output_ready() -> bool {
    OutputStream::try_default().is_ok()
}

struct SharedBytes(Arc<Vec<u8>>);

impl AsRef<[u8]> for SharedBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

type AudioCache = Option<(PathBuf, Option<SystemTime>, Arc<Vec<u8>>)>;

fn load_ringtone_bytes(path: &Path, cache: &mut AudioCache) -> Result<SharedBytes, String> {
    if !path.exists() {
        return Err(format!("Ringtone file not found: {}", path.display()));
    }
    let mtime = fs::metadata(path).and_then(|m| m.modified()).ok();
    if let Some((ref cached_path, cached_mtime, ref bytes)) = *cache {
        if cached_path == path && cached_mtime == mtime {
            return Ok(SharedBytes(Arc::clone(bytes)));
        }
    }
    let raw = fs::read(path).map_err(|e| format!("Open failed: {e}"))?;
    let arc = Arc::new(raw);
    *cache = Some((path.to_path_buf(), mtime, Arc::clone(&arc)));
    Ok(SharedBytes(arc))
}

fn open_sink_looped(
    handle: &OutputStreamHandle,
    path: &Path,
    initial_vol: f32,
    cache: &mut AudioCache,
) -> Result<Sink, String> {
    let bytes = load_ringtone_bytes(path, cache)?;
    let decoder = Decoder::new(Cursor::new(bytes)).map_err(|e| format!("Decode failed: {e}"))?;
    let sink = Sink::try_new(handle).map_err(|e| format!("Sink failed: {e}"))?;
    sink.set_volume(initial_vol.clamp(0.0, 1.0));
    sink.append(decoder.repeat_infinite());
    Ok(sink)
}

fn audio_loop(rx: Receiver<AudioCommand>) {
    let mut stream: Option<(OutputStream, OutputStreamHandle)> = OutputStream::try_default().ok();
    if stream.is_none() {
        log::warn!("Default audio output device unavailable at startup.");
    }

    let mut active_sink: Option<Sink> = None;
    let mut cache: AudioCache = None;
    let mut call_active = false;
    let mut test_deadline: Option<Instant> = None;
    let mut fade_state: Option<(Instant, u32, f32)> = None;

    loop {
        // Compute shortest tick timeout needed for fade-in or test stop
        let timeout = if fade_state.is_some() {
            Duration::from_millis(25)
        } else if test_deadline.is_some() {
            Duration::from_millis(100)
        } else {
            Duration::from_millis(500)
        };

        match rx.recv_timeout(timeout) {
            Ok(cmd) => match cmd {
                AudioCommand::StartCall {
                    path,
                    volume,
                    fade_in_ms,
                } => {
                    test_deadline = None;
                    if let Some(s) = active_sink.take() {
                        s.stop();
                    }
                    let muted_cnt = platform::set_bitrix_muted(true);
                    call_active = true;
                    log::info!(
                        "Bitrix24 muted sessions={muted_cnt}; playing {}",
                        path.display()
                    );

                    if stream.is_none() {
                        stream = OutputStream::try_default().ok();
                    }
                    if let Some((_, ref handle)) = stream {
                        let start_vol = if fade_in_ms > 0 { 0.0 } else { volume };
                        match open_sink_looped(handle, &path, start_vol, &mut cache) {
                            Ok(sink) => {
                                active_sink = Some(sink);
                                if fade_in_ms > 0 {
                                    fade_state = Some((Instant::now(), fade_in_ms, volume));
                                } else {
                                    fade_state = None;
                                }
                            }
                            Err(err) => {
                                log::error!("Failed to play ringtone: {err}");
                            }
                        }
                    }
                }
                AudioCommand::StopCall => {
                    fade_state = None;
                    test_deadline = None;
                    if let Some(s) = active_sink.take() {
                        s.stop();
                    }
                    if call_active {
                        let unmuted = platform::set_bitrix_muted(false);
                        call_active = false;
                        log::info!("Bitrix24 unmuted sessions={unmuted}");
                    } else {
                        let _ = platform::set_bitrix_muted(false);
                    }
                }
                AudioCommand::PlayTest {
                    path,
                    volume,
                    duration_sec,
                } => {
                    if call_active {
                        continue;
                    }
                    fade_state = None;
                    if let Some(s) = active_sink.take() {
                        s.stop();
                    }
                    if stream.is_none() {
                        stream = OutputStream::try_default().ok();
                    }
                    if let Some((_, ref handle)) = stream {
                        match open_sink_looped(handle, &path, volume, &mut cache) {
                            Ok(sink) => {
                                active_sink = Some(sink);
                                test_deadline = Some(
                                    Instant::now()
                                        + Duration::from_millis((duration_sec * 1000.0) as u64),
                                );
                            }
                            Err(err) => {
                                log::error!("Test playback failed: {err}");
                            }
                        }
                    }
                }
                AudioCommand::SetVolume(vol) => {
                    if let Some(ref sink) = active_sink {
                        sink.set_volume(vol);
                    }
                    if let Some((_, _, ref mut target)) = fade_state {
                        *target = vol;
                    }
                }
                AudioCommand::EnsureMuted => {
                    if call_active {
                        let _ = platform::set_bitrix_muted(true);
                    }
                }
                AudioCommand::Preload(path) => {
                    if let Err(err) = load_ringtone_bytes(&path, &mut cache) {
                        log::debug!("Preload skipped ({}): {err}", path.display());
                    }
                }
                AudioCommand::Shutdown => {
                    if let Some(s) = active_sink.take() {
                        s.stop();
                    }
                    let _ = platform::set_bitrix_muted(false);
                    break;
                }
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                if let Some(s) = active_sink.take() {
                    s.stop();
                }
                let _ = platform::set_bitrix_muted(false);
                break;
            }
        }

        // Update smooth fade-in ramp
        if let Some((started_at, duration_ms, target_vol)) = fade_state {
            let elapsed_ms = started_at.elapsed().as_millis() as f32;
            let t = (elapsed_ms / duration_ms.max(1) as f32).clamp(0.0, 1.0);
            if let Some(ref sink) = active_sink {
                sink.set_volume(target_vol * t);
            }
            if t >= 1.0 {
                fade_state = None;
            }
        }

        // Stop 3s test playback on deadline
        if let Some(deadline) = test_deadline {
            if Instant::now() >= deadline {
                test_deadline = None;
                if !call_active {
                    if let Some(s) = active_sink.take() {
                        s.stop();
                    }
                }
            }
        }
    }
}
