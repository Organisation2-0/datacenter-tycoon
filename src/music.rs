//! Hintergrundmusik – **vollständig selbst erzeugt** (keine fremden Aufnahmen, daher frei von
//! Urheber- und Lizenzrechten Dritter).
//!
//! Beim Start rechnet ein Hintergrund-Thread ein ruhiges, nahtlos schleifendes Stück aus
//! Sinus-Klängen: weiche Akkordflächen, ein tiefer Bass und ein sanft gezupftes Arpeggio mit
//! Echo (a-Moll, 70 BPM). Das Ergebnis wird als WAV im Speicher abgespielt. Die Lautstärke steht
//! in den Einstellungen (Spiel → Musik-Lautstärke, 0 = aus).

use std::f32::consts::TAU;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};

use bevy::audio::{AudioPlayer, AudioSink, AudioSinkPlayback, AudioSource, PlaybackSettings, Volume};
use bevy::prelude::*;

use crate::persistence::ActiveProfile;

pub struct MusicPlugin;

impl Plugin for MusicPlugin {
    fn build(&self, app: &mut App) {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("musik".into())
            .spawn(move || {
                let _ = tx.send(wav_bytes(&compose(), SAMPLE_RATE));
            })
            .expect("Musik-Thread");
        app.insert_resource(MusicJob(Mutex::new(rx)))
            .add_systems(Update, (start_when_ready, apply_volume).chain());
    }
}

#[derive(Resource)]
struct MusicJob(Mutex<Receiver<Vec<u8>>>);

#[derive(Component)]
struct MusicPlayer;

const SAMPLE_RATE: u32 = 32_000;
const BPM: f32 = 70.0;

fn start_when_ready(
    mut commands: Commands,
    job: Res<MusicJob>,
    mut sources: ResMut<Assets<AudioSource>>,
    mut started: Local<bool>,
    profile: Res<ActiveProfile>,
) {
    if *started || std::env::var_os("DCT_TRAILER").is_some() {
        return; // Trailer-Aufnahme: der Song kommt später im Schnittprogramm
    }
    let Ok(bytes) = job.0.lock().unwrap().try_recv() else {
        return;
    };
    *started = true;
    let handle = sources.add(AudioSource { bytes: bytes.into() });
    commands.spawn((
        Name::new("Hintergrundmusik"),
        MusicPlayer,
        AudioPlayer(handle),
        PlaybackSettings::LOOP.with_volume(Volume::Linear(profile.0.settings.music_volume)),
    ));
}

/// Die Lautstärke aus den Einstellungen auf die laufende Musik anwenden.
fn apply_volume(profile: Res<ActiveProfile>, mut sinks: Query<&mut AudioSink, With<MusicPlayer>>) {
    for mut sink in &mut sinks {
        let wanted = Volume::Linear(profile.0.settings.music_volume.clamp(0.0, 1.0));
        if sink.volume() != wanted {
            sink.set_volume(wanted);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Komposition
// ---------------------------------------------------------------------------------------------

/// Frequenz einer Note: MIDI-Nummer (69 = A4 = 440 Hz).
fn hz(midi: i32) -> f32 {
    440.0 * 2f32.powf((midi - 69) as f32 / 12.0)
}

/// Akkorde (je 2 Takte): Grundton und Dreiklang als MIDI-Noten.
const CHORDS: [(i32, [i32; 3]); 8] = [
    (45, [57, 60, 64]), // a-Moll
    (41, [57, 60, 65]), // F-Dur
    (48, [55, 60, 64]), // C-Dur
    (43, [55, 59, 62]), // G-Dur
    (45, [57, 60, 64]), // a-Moll
    (41, [57, 60, 65]), // F-Dur
    (43, [55, 59, 62]), // G-Dur
    (40, [55, 59, 64]), // e-Moll
];
const BARS_PER_CHORD: usize = 2;

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Kleiner deterministischer Zufall (für Lücken im Arpeggio und das Luftrauschen).
struct Lcg(u32);

impl Lcg {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// Rechnet die ganze Schleife (links, rechts), Werte in −1 … 1.
pub fn compose() -> [Vec<f32>; 2] {
    let sr = SAMPLE_RATE as f32;
    let beat = (sr * 60.0 / BPM).round();
    let chord_len = beat * 4.0 * BARS_PER_CHORD as f32;
    let total = (chord_len * CHORDS.len() as f32) as usize;
    let mut left = vec![0.0f32; total];
    let mut right = vec![0.0f32; total];
    let wrap = |i: i64| i.rem_euclid(total as i64) as usize;

    // --- Akkordflächen und Bass -----------------------------------------------------------
    let fade = sr * 1.6;
    for (c, (root, tones)) in CHORDS.iter().enumerate() {
        let start = c as f32 * chord_len;
        let from = (start - fade) as i64;
        let to = (start + chord_len + fade) as i64;
        for i in from..to {
            let t = i as f32;
            let env = smooth((t - (start - fade * 0.5)) / fade) * (1.0 - smooth((t - (start + chord_len - fade * 0.5)) / fade));
            if env <= 0.0 {
                continue;
            }
            let secs = t / sr;
            let tremolo = 0.85 + 0.15 * (TAU * 0.13 * secs).sin();
            let (mut l, mut r) = (0.0, 0.0);
            for &note in tones {
                let f = hz(note);
                for (detune, side) in [(0.997, 0.0), (1.0, 0.5), (1.003, 1.0)] {
                    let phase = TAU * f * detune * secs;
                    let voice = phase.sin() + 0.30 * (2.0 * phase).sin() + 0.10 * (3.0 * phase).sin();
                    l += voice * (1.0 - side * 0.7);
                    r += voice * (0.3 + side * 0.7);
                }
            }
            let bass = (TAU * hz(*root) * secs).sin() + 0.25 * (TAU * 2.0 * hz(*root) * secs).sin();
            let k = env * tremolo * 0.028;
            let idx = wrap(i);
            left[idx] += l * k + bass * env * 0.16;
            right[idx] += r * k + bass * env * 0.16;
        }
    }

    // --- Gezupftes Arpeggio (Achtel) ------------------------------------------------------
    let mut dry_l = vec![0.0f32; total];
    let mut dry_r = vec![0.0f32; total];
    let mut rng = Lcg(0x00C0_FFEE);
    let step = beat / 2.0;
    let steps = (total as f32 / step) as usize;
    let pattern = [0usize, 1, 2, 1, 2, 1, 0, 2];
    for n in 0..steps {
        if rng.next() < 0.30 {
            continue; // Lücken lassen Raum
        }
        let chord = (n as f32 * step / chord_len) as usize % CHORDS.len();
        let tones = CHORDS[chord].1;
        let note = tones[pattern[n % pattern.len()]] + 12;
        let f = hz(note);
        let start = (n as f32 * step) as usize;
        let len = (sr * 1.4) as usize;
        let pan = if n % 2 == 0 { 0.35 } else { 0.65 };
        for j in 0..len {
            let secs = j as f32 / sr;
            let env = (-secs * 3.6).exp() * smooth(secs / 0.006);
            let phase = TAU * f * secs;
            let tone = phase.sin() + 0.35 * (2.0 * phase).sin() * (-secs * 6.0).exp() + 0.12 * (3.0 * phase).sin();
            let v = tone * env * 0.075;
            let idx = (start + j) % total;
            dry_l[idx] += v * (1.0 - pan);
            dry_r[idx] += v * pan;
        }
    }
    // Echo (punktierte Achtel, wechselt die Seite); zyklisch, damit die Schleife nahtlos bleibt.
    let delay = (beat * 0.75) as usize;
    let mut wet_l = dry_l.clone();
    let mut wet_r = dry_r.clone();
    let mut gain = 1.0f32;
    for k in 1..=6 {
        gain *= 0.5;
        let shift = delay * k;
        for i in 0..total {
            let src = (i + total - shift % total) % total;
            if k % 2 == 1 {
                wet_l[i] += dry_r[src] * gain;
                wet_r[i] += dry_l[src] * gain;
            } else {
                wet_l[i] += dry_l[src] * gain;
                wet_r[i] += dry_r[src] * gain;
            }
        }
    }
    for i in 0..total {
        left[i] += wet_l[i];
        right[i] += wet_r[i];
    }

    // --- Luftiges Rauschen (sehr leise) ---------------------------------------------------
    let (mut lp_l, mut lp_r) = (0.0f32, 0.0f32);
    for i in 0..total {
        lp_l += (rng.next() * 2.0 - 1.0 - lp_l) * 0.02;
        lp_r += (rng.next() * 2.0 - 1.0 - lp_r) * 0.02;
        let swell = 0.5 + 0.5 * (TAU * 0.05 * i as f32 / sr).sin();
        left[i] += lp_l * 0.05 * swell;
        right[i] += lp_r * 0.05 * swell;
    }

    // --- Lautheit: sanft begrenzen und auf einen ruhigen Spitzenwert bringen ----------------
    let peak = left.iter().chain(&right).fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
    let scale = 0.55 / peak;
    for v in left.iter_mut().chain(right.iter_mut()) {
        *v = (*v * scale * 1.3).tanh() * 0.77;
    }
    [left, right]
}

/// Verpackt die Kanäle als 16-Bit-WAV (Stereo).
pub fn wav_bytes(channels: &[Vec<f32>; 2], sample_rate: u32) -> Vec<u8> {
    let frames = channels[0].len();
    let data_len = (frames * 4) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        for channel in channels {
            let sample = (channel[i].clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
            out.extend_from_slice(&sample.to_le_bytes());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_is_audible_quiet_and_loops_without_a_click() {
        let [left, right] = compose();
        assert_eq!(left.len(), right.len());
        let seconds = left.len() as f32 / SAMPLE_RATE as f32;
        assert!((45.0..70.0).contains(&seconds), "{seconds}");
        let peak = left.iter().chain(&right).fold(0.0f32, |m, v| m.max(v.abs()));
        assert!((0.2..0.95).contains(&peak), "Spitze {peak}");
        let rms = (left.iter().map(|v| v * v).sum::<f32>() / left.len() as f32).sqrt();
        assert!(rms > 0.02, "zu leise: {rms}");
        // Übergang Ende → Anfang: kein Sprung, der größer ist als typische Sample-zu-Sample-Änderungen.
        let typical = left.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        let seam = (left[0] - left[left.len() - 1]).abs();
        assert!(seam <= typical * 1.5 + 1e-4, "Naht {seam} vs {typical}");
    }

    #[test]
    fn wav_header_is_valid() {
        let wav = wav_bytes(&[vec![0.0, 0.5], vec![0.0, -0.5]], 32_000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 44 + 8);
        assert_eq!(i16::from_le_bytes([wav[48], wav[49]]), (0.5 * i16::MAX as f32) as i16);
    }
}

#[cfg(test)]
mod export {
    /// Schreibt die Musik zum Probehören: `DCT_MUSIC_OUT=pfad.wav cargo test --release export_preview -- --ignored`
    #[test]
    #[ignore]
    fn export_preview() {
        if let Some(path) = std::env::var_os("DCT_MUSIC_OUT") {
            std::fs::write(path, super::wav_bytes(&super::compose(), super::SAMPLE_RATE)).unwrap();
        }
    }
}
