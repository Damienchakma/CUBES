//! Audio playback for CUBES: decoded clips, a small stereo mixer, spatial
//! gain/pan against the camera listener, and output through cpal.
//!
//! The mixer is pure CPU code and fully unit-tested without a device. The
//! engine additionally tries to open the default output device; when none is
//! available (headless CI, a muted VM) it degrades to a silent mixer that
//! still advances voices, so gameplay code never has to know.
//!
//! Clips are decoded from WAV (PCM 8/16/32-bit and IEEE float, mono or
//! stereo) and resampled once per clip to the engine's mix rate. Long-RAM
//! streaming is out of scope for this first backend: a clip is held whole.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use vela_core::EntityId;

/// The mix rate used when no output device is available.
pub const FALLBACK_SAMPLE_RATE: u32 = 48_000;

/// A decoded clip, stereo interleaved at its native sample rate.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedClip {
    pub sample_rate: u32,
    pub channels: u16,
    /// Interleaved stereo samples (mono sources are duplicated to both ears).
    pub frames: Vec<f32>,
}

impl DecodedClip {
    pub fn frame_count(&self) -> usize {
        self.frames.len() / 2
    }

    pub fn duration_seconds(&self) -> f32 {
        if self.sample_rate == 0 {
            0.0
        } else {
            self.frame_count() as f32 / self.sample_rate as f32
        }
    }
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    bytes
        .get(offset..offset + 2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    bytes
        .get(offset..offset + 4)
        .map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
}

/// Decodes a WAV file held in memory.
///
/// Supports PCM integer (8/16/32-bit) and IEEE-float (32-bit) `fmt ` chunks
/// with 1 or 2 channels. Anything else is an error naming the problem, so a
/// bad asset fails loudly in the log instead of playing as noise.
pub fn decode_wav(bytes: &[u8]) -> Result<DecodedClip, String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a WAV file".to_owned());
    }
    let mut format: Option<(u16, u16, u32, u16)> = None; // tag, channels, rate, bits
    let mut data: Option<&[u8]> = None;
    let mut offset = 12_usize;
    while offset + 8 <= bytes.len() {
        let kind = &bytes[offset..offset + 4];
        let size = read_u32(bytes, offset + 4).ok_or("truncated chunk header")? as usize;
        let body_start = offset + 8;
        let body_end = body_start.saturating_add(size).min(bytes.len());
        match kind {
            b"fmt " => {
                if body_end < body_start + 16 {
                    return Err("short fmt chunk".to_owned());
                }
                let mut tag = read_u16(bytes, body_start).ok_or("short fmt chunk")?;
                let channels = read_u16(bytes, body_start + 2).ok_or("short fmt chunk")?;
                let rate = read_u32(bytes, body_start + 4).ok_or("short fmt chunk")?;
                let bits = read_u16(bytes, body_start + 14).ok_or("short fmt chunk")?;
                if tag == 0xFFFE && body_end >= body_start + 26 {
                    // WAVE_FORMAT_EXTENSIBLE: the SubFormat GUID starts at
                    // byte 24 of the fmt body; its first word is the real tag.
                    if let Some(real_tag) = read_u16(bytes, body_start + 24) {
                        tag = real_tag;
                    }
                }
                format = Some((tag, channels, rate, bits));
            }
            b"data" => {
                if body_end < body_start + size {
                    return Err("truncated data chunk".to_owned());
                }
                data = Some(&bytes[body_start..body_end]);
            }
            _ => {}
        }
        offset = body_start + size + (size % 2);
    }
    let (tag, channels, sample_rate, bits) = format.ok_or("WAV has no fmt chunk")?;
    let data = data.ok_or("WAV has no data chunk")?;
    if sample_rate == 0 {
        return Err("WAV sample rate is zero".to_owned());
    }
    if channels == 0 || channels > 2 {
        return Err(format!("unsupported WAV channel count {channels}"));
    }
    let bytes_per_sample = (bits / 8) as usize;
    if bytes_per_sample == 0 {
        return Err("WAV bit depth is zero".to_owned());
    }
    match (tag, bits) {
        (1, 8) | (1, 16) | (1, 32) | (3, 32) => {}
        _ => {
            return Err(format!(
                "unsupported WAV encoding (format tag {tag}, {bits} bits)"
            ));
        }
    }
    let frame_bytes = bytes_per_sample * channels as usize;
    let usable = data.len() - (data.len() % frame_bytes.max(1));
    let mut frames = Vec::with_capacity(usable / frame_bytes * 2);
    for chunk in data[..usable].chunks_exact(frame_bytes) {
        let mut channels_out = [0.0_f32; 2];
        for channel in 0..channels as usize {
            let raw = &chunk[channel * bytes_per_sample..(channel + 1) * bytes_per_sample];
            let value = match (tag, bits) {
                (1, 8) => f32::from(raw[0]) / 128.0 - 1.0,
                (1, 16) => f32::from(i16::from_le_bytes([raw[0], raw[1]])) / i16::MAX as f32,
                (1, 32) => {
                    i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as f32 / i32::MAX as f32
                }
                (3, 32) => f32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]).clamp(-1.0, 1.0),
                _ => {
                    return Err(format!(
                        "unsupported WAV encoding (format tag {tag}, {bits} bits)"
                    ));
                }
            };
            channels_out[channel] = value;
        }
        if channels == 1 {
            channels_out[1] = channels_out[0];
        }
        frames.extend_from_slice(&channels_out);
    }
    Ok(DecodedClip {
        sample_rate,
        channels,
        frames,
    })
}

/// Resamples stereo frames linearly from `from_rate` to `to_rate`.
pub fn resample_stereo(frames: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if from_rate == 0 || to_rate == 0 || frames.len() < 2 {
        return frames.to_vec();
    }
    if from_rate == to_rate {
        return frames.to_vec();
    }
    let source_frames = (frames.len() / 2) as f64;
    let target_frames =
        ((source_frames * f64::from(to_rate) / f64::from(from_rate)).round() as usize).max(1);
    let mut out = Vec::with_capacity(target_frames * 2);
    for index in 0..target_frames {
        let position = index as f64 * f64::from(from_rate) / f64::from(to_rate);
        let base = (position.floor() as usize).min(frames.len() / 2 - 1);
        let fraction = (position - base as f64) as f32;
        let next = (base + 1).min(frames.len() / 2 - 1);
        for channel in 0..2 {
            let a = frames[base * 2 + channel];
            let b = frames[next * 2 + channel];
            out.push(a + (b - a) * fraction);
        }
    }
    out
}

/// Where the listener (the camera) is and which way it faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Listener {
    pub position: [f32; 3],
    pub forward: [f32; 3],
}

impl Default for Listener {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            forward: [0.0, 0.0, -1.0],
        }
    }
}

/// One sounding entity for a frame: which clip, how loud, where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct VoiceDesc {
    pub entity: EntityId,
    /// Clip registration key (the asset path the runtime resolved).
    pub clip: String,
    pub volume: f32,
    /// The mix bus the voice plays on ("master" when the scene does not
    /// say). A bus gain of 0 silences it.
    pub bus: String,
    pub spatial: bool,
    pub looping: bool,
    /// World position for spatial voices; ignored otherwise.
    pub position: [f32; 3],
}

/// Stereo gains for a voice: `(left, right)` multipliers in `[0, 1]` scaled
/// by distance attenuation when spatial.
pub fn spatial_gains(
    volume: f32,
    spatial: bool,
    position: [f32; 3],
    listener: &Listener,
) -> (f32, f32) {
    let volume = if volume.is_finite() {
        volume.clamp(0.0, 4.0)
    } else {
        0.0
    };
    if !spatial {
        let gain = volume.min(1.0);
        return (gain, gain);
    }
    let offset = [
        position[0] - listener.position[0],
        position[1] - listener.position[1],
        position[2] - listener.position[2],
    ];
    let distance = (offset[0] * offset[0] + offset[1] * offset[1] + offset[2] * offset[2]).sqrt();
    let attenuation = 1.0 / (1.0 + distance * 0.08);
    let forward = normalize3(listener.forward, [0.0, 0.0, -1.0]);
    // Right = forward × up (with -Z forward this is +X, as a camera expects).
    let right = normalize3(cross3(forward, [0.0, 1.0, 0.0]), [1.0, 0.0, 0.0]);
    let pan = if distance > 1e-5 {
        let direction = [
            offset[0] / distance,
            offset[1] / distance,
            offset[2] / distance,
        ];
        (direction[0] * right[0] + direction[1] * right[1] + direction[2] * right[2])
            .clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
    let base = volume * attenuation;
    (base * angle.cos(), base * angle.sin())
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize3(value: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let length = (value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt();
    if length > 1e-6 && value.iter().all(|component| component.is_finite()) {
        [value[0] / length, value[1] / length, value[2] / length]
    } else {
        fallback
    }
}

#[derive(Clone)]
struct Voice {
    clip_key: String,
    clip: Arc<DecodedClip>,
    position: usize,
    gain_l: f32,
    gain_r: f32,
    looping: bool,
    /// One-shot voices started outside the per-frame sync (script sounds):
    /// they survive sync calls until they have played out.
    transient: bool,
}

/// The CPU mixer: registered clips, live voices, one stereo render call.
#[derive(Default)]
pub struct Mixer {
    sample_rate: u32,
    clips: BTreeMap<String, Arc<DecodedClip>>,
    voices: BTreeMap<u64, Voice>,
    master_gain: f32,
    /// Gain of each named bus; an unknown bus plays at full volume.
    buses: BTreeMap<String, f32>,
    /// Id source for transient voices, kept in the top half of the key
    /// space so it can never collide with a real entity id.
    next_transient_id: u64,
}

impl Mixer {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: if sample_rate == 0 {
                FALLBACK_SAMPLE_RATE
            } else {
                sample_rate
            },
            clips: BTreeMap::new(),
            voices: BTreeMap::new(),
            master_gain: 1.0,
            buses: BTreeMap::new(),
            next_transient_id: 1 << 63,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn set_master_gain(&mut self, gain: f32) {
        self.master_gain = if gain.is_finite() {
            gain.clamp(0.0, 2.0)
        } else {
            0.0
        };
    }

    /// Sets the gain of one named mix bus (0 silences it, missing = 1.0).
    pub fn set_bus_gain(&mut self, bus: &str, gain: f32) {
        let gain = if gain.is_finite() {
            gain.clamp(0.0, 2.0)
        } else {
            0.0
        };
        self.buses.insert(bus.to_owned(), gain);
    }

    /// The gain of one named bus; an unknown bus is at full volume.
    pub fn bus_gain(&self, bus: &str) -> f32 {
        self.buses.get(bus).copied().unwrap_or(1.0)
    }

    /// Registers (or replaces) a clip under a key the voice descriptions use.
    pub fn register_clip(&mut self, key: &str, decoded: DecodedClip) {
        let frames = resample_stereo(&decoded.frames, decoded.sample_rate, self.sample_rate);
        self.clips.insert(
            key.to_owned(),
            Arc::new(DecodedClip {
                sample_rate: self.sample_rate,
                channels: 2,
                frames,
            }),
        );
    }

    pub fn has_clip(&self, key: &str) -> bool {
        self.clips.contains_key(key)
    }

    pub fn voice_count(&self) -> usize {
        self.voices.len()
    }

    /// Starts/updates the voices for this frame and drops the rest.
    /// A voice whose clip changed swaps clips and restarts; a voice whose
    /// clip vanished stops instead of playing the stale sound forever.
    pub fn sync(&mut self, descriptions: &[VoiceDesc], listener: &Listener) {
        let mut wanted = std::collections::BTreeSet::new();
        let mut stale: Vec<u64> = Vec::new();
        for description in descriptions {
            let Some(clip) = self.clips.get(&description.clip).cloned() else {
                if self.voices.contains_key(&description.entity.raw()) {
                    stale.push(description.entity.raw());
                }
                continue;
            };
            wanted.insert(description.entity.raw());
            let (mut gain_l, mut gain_r) = spatial_gains(
                description.volume,
                description.spatial,
                description.position,
                listener,
            );
            // The bus gain rides on top of the voice's own gains.
            let bus = self.bus_gain(&description.bus);
            gain_l *= bus;
            gain_r *= bus;
            match self.voices.get_mut(&description.entity.raw()) {
                Some(voice) => {
                    if voice.clip_key != description.clip {
                        voice.clip_key = description.clip.clone();
                        voice.clip = clip;
                        voice.position = 0;
                    }
                    voice.gain_l = gain_l;
                    voice.gain_r = gain_r;
                    voice.looping = description.looping;
                }
                None => {
                    self.voices.insert(
                        description.entity.raw(),
                        Voice {
                            clip_key: description.clip.clone(),
                            clip,
                            position: 0,
                            gain_l,
                            gain_r,
                            looping: description.looping,
                            transient: false,
                        },
                    );
                }
            }
        }
        for entity in stale {
            self.voices.remove(&entity);
        }
        self.voices
            .retain(|entity, voice| voice.transient || wanted.contains(entity));
    }

    /// Starts a one-shot voice that is not tied to a synced entity, so a
    /// later `sync` cannot drop it mid-sound. Returns false when the clip
    /// was never registered.
    pub fn play_once(&mut self, clip_key: &str, gain_l: f32, gain_r: f32) -> bool {
        let Some(clip) = self.clips.get(clip_key).cloned() else {
            return false;
        };
        let id = if self.next_transient_id >= (1 << 63) {
            self.next_transient_id
        } else {
            1 << 63
        };
        self.next_transient_id = id.wrapping_add(1);
        self.voices.insert(
            id,
            Voice {
                clip_key: clip_key.to_owned(),
                clip,
                position: 0,
                gain_l,
                gain_r,
                looping: false,
                transient: true,
            },
        );
        true
    }

    /// Mixes `output.len() / 2` stereo frames, advancing every voice.
    pub fn render(&mut self, output: &mut [f32]) {
        for sample in output.iter_mut() {
            *sample = 0.0;
        }
        let frame_count = output.len() / 2;
        let mut finished = Vec::new();
        for (entity, voice) in &mut self.voices {
            let total = voice.clip.frame_count();
            if total == 0 {
                finished.push(*entity);
                continue;
            }
            for frame in 0..frame_count {
                if voice.position >= total {
                    if voice.looping {
                        voice.position = 0;
                    } else {
                        finished.push(*entity);
                        break;
                    }
                }
                let base = voice.position * 2;
                output[frame * 2] += voice.clip.frames[base] * voice.gain_l * self.master_gain;
                output[frame * 2 + 1] +=
                    voice.clip.frames[base + 1] * voice.gain_r * self.master_gain;
                voice.position += 1;
            }
        }
        for entity in finished {
            self.voices.remove(&entity);
        }
        for sample in output.iter_mut() {
            *sample = sample.clamp(-1.0, 1.0);
        }
    }
}

/// The live engine: a mixer behind a lock, plus the output stream if the
/// platform gave us a device. Dropping the engine closes the stream.
pub struct AudioEngine {
    mixer: Arc<Mutex<Mixer>>,
    /// Kept alive for playback; `None` on the silent fallback path.
    _stream: Option<cpal::Stream>,
    pub sample_rate: u32,
    pub has_device: bool,
}

impl AudioEngine {
    /// Opens the default output device if there is one. Never fails: a
    /// missing device yields the silent mixer and a warning in the log.
    pub fn new() -> Self {
        // Headless CI runners have no OS audio endpoint, and querying the
        // platform backend (notably Windows WASAPI) can crash the process.
        // Tests set CUBES_TEST_SILENT_AUDIO to exercise mixer/voice bookkeeping
        // without touching the device API; shipped builds are unaffected.
        if std::env::var_os("CUBES_TEST_SILENT_AUDIO").is_some() {
            return Self {
                mixer: Arc::new(Mutex::new(Mixer::new(FALLBACK_SAMPLE_RATE))),
                _stream: None,
                sample_rate: FALLBACK_SAMPLE_RATE,
                has_device: false,
            };
        }
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let mut mixer_rate = FALLBACK_SAMPLE_RATE;
        let mut has_device = false;
        if let Some(device) = host.default_output_device()
            && let Ok(config) = device.default_output_config()
        {
            mixer_rate = config.sample_rate().0;
            let mixer = Arc::new(Mutex::new(Mixer::new(mixer_rate)));
            let callback_mixer = Arc::clone(&mixer);
            let channels = config.channels() as usize;
            let build = |mixer: Arc<Mutex<Mixer>>| -> Option<cpal::Stream> {
                match config.sample_format() {
                    cpal::SampleFormat::F32 => device
                        .build_output_stream(
                            &config.clone().into(),
                            move |data: &mut [f32], _| {
                                render_into_device(&mixer, data, channels);
                            },
                            |error| log::warn!("audio output error: {error}"),
                            None,
                        )
                        .ok(),
                    cpal::SampleFormat::I16 => device
                        .build_output_stream(
                            &config.clone().into(),
                            move |data: &mut [i16], _| {
                                render_into_device_i16(&mixer, data, channels);
                            },
                            |error| log::warn!("audio output error: {error}"),
                            None,
                        )
                        .ok(),
                    cpal::SampleFormat::U16 => device
                        .build_output_stream(
                            &config.clone().into(),
                            move |data: &mut [u16], _| {
                                render_into_device_u16(&mixer, data, channels);
                            },
                            |error| log::warn!("audio output error: {error}"),
                            None,
                        )
                        .ok(),
                    _ => None,
                }
            };
            if let Some(built) = build(callback_mixer)
                && built.play().is_ok()
            {
                has_device = true;
                return Self {
                    mixer,
                    _stream: Some(built),
                    sample_rate: mixer_rate,
                    has_device,
                };
            }
            log::warn!("audio output device could not be started; continuing silent");
            return Self {
                mixer: Arc::new(Mutex::new(Mixer::new(mixer_rate))),
                _stream: None,
                sample_rate: mixer_rate,
                has_device: false,
            };
        }
        log::warn!("no audio output device; continuing silent");
        Self {
            mixer: Arc::new(Mutex::new(Mixer::new(mixer_rate))),
            _stream: None,
            sample_rate: mixer_rate,
            has_device,
        }
    }

    pub fn register_clip(&self, key: &str, decoded: DecodedClip) {
        if let Ok(mut mixer) = self.mixer.lock() {
            mixer.register_clip(key, decoded);
        }
    }

    pub fn has_clip(&self, key: &str) -> bool {
        self.mixer.lock().is_ok_and(|mixer| mixer.has_clip(key))
    }

    pub fn set_master_gain(&self, gain: f32) {
        if let Ok(mut mixer) = self.mixer.lock() {
            mixer.set_master_gain(gain);
        }
    }

    /// Sets the gain of one named mix bus (shared by every voice on it).
    pub fn set_bus_gain(&self, bus: &str, gain: f32) {
        if let Ok(mut mixer) = self.mixer.lock() {
            mixer.set_bus_gain(bus, gain);
        }
    }

    /// Advances the voice set for this frame. Cheap when nothing sounds.
    pub fn sync(&self, descriptions: &[VoiceDesc], listener: &Listener) {
        if let Ok(mut mixer) = self.mixer.lock() {
            mixer.sync(descriptions, listener);
        }
    }

    /// Plays a one-shot clip once (script sounds, UI cues). Returns false
    /// when the clip was never registered.
    pub fn play_sound(
        &self,
        clip_key: &str,
        volume: f32,
        spatial: bool,
        position: [f32; 3],
        listener: &Listener,
    ) -> bool {
        let Ok(mut mixer) = self.mixer.lock() else {
            return false;
        };
        let (gain_l, gain_r) = spatial_gains(volume, spatial, position, listener);
        mixer.play_once(clip_key, gain_l, gain_r)
    }

    /// Advances silent voices when no output device is driving the mixer.
    /// With a device this is a no-op (the stream callback renders).
    /// Call once per frame alongside `sync`.
    pub fn tick(&self) {
        if self.has_device {
            return;
        }
        if let Ok(mut mixer) = self.mixer.lock() {
            let mut scratch = vec![0.0_f32; 1024 * 2];
            mixer.render(&mut scratch);
        }
    }

    pub fn voice_count(&self) -> usize {
        self.mixer
            .lock()
            .map(|mixer| mixer.voice_count())
            .unwrap_or(0)
    }
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn render_into_device(mixer: &Arc<Mutex<Mixer>>, output: &mut [f32], channels: usize) {
    let frames = output.len().checked_div(channels.max(1)).unwrap_or(0);
    let mut scratch = vec![0.0_f32; frames * 2];
    if let Ok(mut guard) = mixer.lock() {
        guard.render(&mut scratch);
    }
    for frame in 0..frames {
        let left = scratch[frame * 2];
        let right = scratch[frame * 2 + 1];
        match channels {
            1 => output[frame] = (left + right) * 0.5,
            _ => {
                output[frame * channels] = left;
                output[frame * channels + 1] = right;
                for channel in 2..channels {
                    output[frame * channels + channel] = (left + right) * 0.5;
                }
            }
        }
    }
}

fn render_into_device_i16(mixer: &Arc<Mutex<Mixer>>, output: &mut [i16], channels: usize) {
    let frames = output.len().checked_div(channels.max(1)).unwrap_or(0);
    let mut scratch = vec![0.0_f32; frames * 2];
    if let Ok(mut guard) = mixer.lock() {
        guard.render(&mut scratch);
    }
    for frame in 0..frames {
        let left = scratch[frame * 2];
        let right = scratch[frame * 2 + 1];
        let convert = |value: f32| (value.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        match channels {
            1 => output[frame] = convert((left + right) * 0.5),
            _ => {
                output[frame * channels] = convert(left);
                output[frame * channels + 1] = convert(right);
                for channel in 2..channels {
                    output[frame * channels + channel] = convert((left + right) * 0.5);
                }
            }
        }
    }
}

fn render_into_device_u16(mixer: &Arc<Mutex<Mixer>>, output: &mut [u16], channels: usize) {
    let frames = output.len().checked_div(channels.max(1)).unwrap_or(0);
    let mut scratch = vec![0.0_f32; frames * 2];
    if let Ok(mut guard) = mixer.lock() {
        guard.render(&mut scratch);
    }
    for frame in 0..frames {
        let left = scratch[frame * 2];
        let right = scratch[frame * 2 + 1];
        let convert = |value: f32| ((value.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16;
        match channels {
            1 => output[frame] = convert((left + right) * 0.5),
            _ => {
                output[frame * channels] = convert(left);
                output[frame * channels + 1] = convert(right);
                for channel in 2..channels {
                    output[frame * channels + channel] = convert((left + right) * 0.5);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(frames: Vec<f32>, rate: u32) -> DecodedClip {
        DecodedClip {
            sample_rate: rate,
            channels: 2,
            frames,
        }
    }

    fn desc(entity: u64, clip: &str, volume: f32, looping: bool) -> VoiceDesc {
        VoiceDesc {
            entity: EntityId(entity),
            clip: clip.to_owned(),
            volume,
            bus: "master".to_owned(),
            spatial: false,
            looping,
            position: [0.0, 0.0, 0.0],
        }
    }

    fn wav_bytes(channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let block_align = channels * (bits / 8);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * u32::from(block_align)).to_le_bytes());
        bytes.extend_from_slice(&block_align.to_le_bytes());
        bytes.extend_from_slice(&bits.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(data);
        bytes
    }

    #[test]
    fn wav_decoder_reads_pcm16_stereo_and_mono() {
        let mut data = Vec::new();
        for sample in [0_i16, 16384, -16384, i16::MAX] {
            data.extend_from_slice(&sample.to_le_bytes());
        }
        let decoded = decode_wav(&wav_bytes(2, 44_100, 16, &data)).unwrap();
        assert_eq!(decoded.sample_rate, 44_100);
        assert_eq!(decoded.frame_count(), 2);
        assert!((decoded.frames[2] - (-16384.0 / i16::MAX as f32)).abs() < 1e-6);

        let mono = decode_wav(&wav_bytes(1, 8000, 16, &8192_i16.to_le_bytes())).unwrap();
        assert_eq!(mono.frames.len(), 2, "mono must duplicate into stereo");
        assert_eq!(mono.frames[0], mono.frames[1]);

        assert!(decode_wav(b"not a wav at all........").is_err());
        assert!(decode_wav(&wav_bytes(2, 44100, 24, &[0; 6])).is_err());
    }

    #[test]
    fn resampling_interpolates_and_preserves_endpoints() {
        let source = vec![0.0, 0.0, 1.0, 1.0, 0.0, 0.0]; // 3 frames
        let same = resample_stereo(&source, 8000, 8000);
        assert_eq!(same, source);
        let doubled = resample_stereo(&source, 8000, 16000);
        assert_eq!(doubled.len(), 12);
        assert!(
            (doubled[2] - 0.5).abs() < 1e-6,
            "midpoint was {}",
            doubled[2]
        );
        assert_eq!(doubled[4], 1.0);
    }

    #[test]
    fn mixer_plays_once_then_drops_the_voice() {
        let mut mixer = Mixer::new(48_000);
        mixer.register_clip("beep", clip(vec![0.5, 0.25, 0.5, 0.25, 0.5, 0.25], 48_000));
        let listener = Listener::default();
        mixer.sync(&[desc(7, "beep", 1.0, false)], &listener);
        assert_eq!(mixer.voice_count(), 1);
        let mut out = vec![0.0; 24];
        mixer.render(&mut out);
        assert_eq!(mixer.voice_count(), 0, "one-shot must finish");
        assert!((out[0] - 0.5).abs() < 1e-6);
        assert!((out[1] - 0.25).abs() < 1e-6);
    }

    #[test]
    fn mixer_loops_and_clamps() {
        let mut mixer = Mixer::new(48_000);
        mixer.register_clip("loud", clip(vec![2.0, 2.0], 48_000));
        mixer.set_master_gain(2.0);
        mixer.sync(&[desc(1, "loud", 1.0, true)], &Listener::default());
        let mut out = vec![0.0; 8];
        mixer.render(&mut out);
        assert_eq!(mixer.voice_count(), 1, "looping voice must survive");
        assert!(
            out.iter().all(|value| *value == 1.0),
            "output must clamp: {out:?}"
        );
    }

    #[test]
    fn a_bus_gain_scales_its_voices_and_a_muted_bus_is_silent() {
        let mut mixer = Mixer::new(48_000);
        mixer.register_clip("tone", clip(vec![0.5, 0.5, 0.5, 0.5], 48_000));
        let listener = Listener::default();
        mixer.set_bus_gain("music", 0.5);
        let mut voice = desc(1, "tone", 1.0, true);
        voice.bus = "music".to_owned();
        mixer.sync(&[voice.clone()], &listener);
        let mut out = vec![0.0; 4];
        mixer.render(&mut out);
        assert!((out[0] - 0.25).abs() < 1e-6, "{out:?}");
        // Silencing the bus silences the voice.
        mixer.set_bus_gain("music", 0.0);
        mixer.sync(&[voice], &listener);
        let mut out = vec![0.0; 4];
        mixer.render(&mut out);
        assert!(out.iter().all(|value| *value == 0.0), "{out:?}");
        // An unknown bus plays at full volume.
        assert_eq!(mixer.bus_gain("effects"), 1.0);
    }

    #[test]
    fn spatial_gains_attenuate_and_pan() {
        let listener = Listener::default(); // at origin facing -Z
        let (centre_l, centre_r) = spatial_gains(1.0, true, [0.0, 0.0, -10.0], &listener);
        assert!((centre_l - centre_r).abs() < 1e-6, "ahead must be centred");
        let attenuated = 1.0 / 1.8;
        assert!((centre_l - attenuated * std::f32::consts::FRAC_PI_4.cos()).abs() < 1e-5);

        let (right_l, right_r) = spatial_gains(1.0, true, [10.0, 0.0, 0.0], &listener);
        assert!(
            right_r > right_l,
            "a source on the right must favour the right ear"
        );
        let (left_l, left_r) = spatial_gains(1.0, true, [-10.0, 0.0, 0.0], &listener);
        assert!(
            left_l > left_r,
            "a source on the left must favour the left ear"
        );

        let (flat_l, flat_r) = spatial_gains(0.5, false, [100.0, 0.0, 0.0], &listener);
        assert_eq!((flat_l, flat_r), (0.5, 0.5), "non-spatial ignores distance");
    }

    #[test]
    fn transient_voices_survive_sync_until_they_play_out() {
        let mut mixer = Mixer::new(48_000);
        mixer.register_clip("ding", clip(vec![0.5, 0.5, 0.5, 0.5], 48_000));
        assert!(mixer.play_once("ding", 1.0, 1.0));
        assert!(!mixer.play_once("missing", 1.0, 1.0));
        // A frame sync with no synced voices must not kill the one-shot.
        mixer.sync(&[], &Listener::default());
        assert_eq!(mixer.voice_count(), 1);
        let mut out = vec![0.0; 8];
        mixer.render(&mut out);
        assert_eq!(mixer.voice_count(), 0, "the one-shot played out");
        assert!((out[0] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn tick_advances_voices_on_the_silent_path() {
        // Zero-amplitude clip: inaudible whether the device stream or the
        // silent tick renders it.
        let engine = AudioEngine::new();
        engine.register_clip("silence", clip(vec![0.0; 480], 48_000));
        assert!(engine.play_sound("silence", 1.0, false, [0.0; 3], &Listener::default()));
        for _ in 0..100 {
            engine.tick();
            if engine.voice_count() == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(engine.voice_count(), 0, "the one-shot must play out");
        assert!(!engine.play_sound("missing", 1.0, false, [0.0; 3], &Listener::default()));
    }

    #[test]
    fn sync_drops_voices_that_left_the_descriptions() {
        let mut mixer = Mixer::new(48_000);
        mixer.register_clip("beep", clip(vec![0.1; 200], 48_000));
        mixer.sync(&[desc(3, "beep", 1.0, true)], &Listener::default());
        assert_eq!(mixer.voice_count(), 1);
        mixer.sync(&[], &Listener::default());
        assert_eq!(mixer.voice_count(), 0);
        // Unknown clips never start a voice.
        mixer.sync(&[desc(4, "missing", 1.0, false)], &Listener::default());
        assert_eq!(mixer.voice_count(), 0);
    }
}
