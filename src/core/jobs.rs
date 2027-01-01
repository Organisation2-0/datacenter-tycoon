//! Auftrags-System (nur Tycoon-Modus): KI-Trainingsjobs, die **X TFLOPS für Y Sekunden**
//! benötigen und nach Abschluss Geld einbringen.
//!
//! * Das Auftragsbrett bietet laufend neue Jobs an, skaliert auf die vorhandene Rechenleistung.
//! * Angenommene Jobs teilen sich die verfügbare Leistung in Annahme-Reihenfolge. Bekommt ein
//!   Job weniger als die geforderten TFLOPS, läuft er proportional langsamer.
//! * Jobs brauchen Netzwerk (die Trainingsdaten kommen über das Internet).
//! * Wird die Frist überschritten, ist der Job gescheitert und es fällt eine Vertragsstrafe an.

use super::rng::Rng;

/// Maximal gleichzeitig angenommene Jobs.
pub const MAX_ACTIVE_JOBS: usize = 3;
/// Anzahl gleichzeitiger Angebote.
const OFFER_COUNT: usize = 4;
/// Neue Angebote alle … Sekunden (Echtzeit).
const OFFER_REFRESH_S: f32 = 45.0;
/// Vertragsstrafe bei Fristüberschreitung (Anteil der Vergütung).
pub const PENALTY_SHARE: f64 = 0.15;

#[derive(Debug, Clone)]
pub struct Job {
    pub id: u32,
    pub title: &'static str,
    pub client: &'static str,
    /// Geforderte Rechenleistung (TFLOPS).
    pub tflops: f32,
    /// Rechenzeit in Sekunden bei voller Leistung.
    pub duration_s: f32,
    /// Frist ab Annahme (Sekunden).
    pub deadline_s: f32,
    pub reward: f64,
    /// Fortschritt in "Sekunden bei voller Leistung".
    pub progress_s: f32,
    /// Seit Annahme vergangen.
    pub elapsed_s: f32,
    /// Aktuell zugeteilte Rechenleistung (nur Anzeige).
    pub assigned_tflops: f32,
}

impl Job {
    pub fn progress(&self) -> f32 {
        (self.progress_s / self.duration_s).clamp(0.0, 1.0)
    }

    pub fn time_left(&self) -> f32 {
        (self.deadline_s - self.elapsed_s).max(0.0)
    }
}

/// Was im letzten Simulationsschritt passiert ist (für Meldungen).
#[derive(Debug, Clone, PartialEq)]
pub enum JobEvent {
    Completed { title: &'static str, reward: f64 },
    Failed { title: &'static str, penalty: f64 },
}

#[derive(Debug, Clone)]
pub struct JobBoard {
    pub offers: Vec<Job>,
    pub active: Vec<Job>,
    pub completed: u32,
    pub failed: u32,
    pub(super) next_refresh_s: f32,
    pub(super) next_id: u32,
}

impl Default for JobBoard {
    fn default() -> Self {
        Self {
            offers: Vec::new(),
            active: Vec::new(),
            completed: 0,
            failed: 0,
            next_refresh_s: 0.0,
            next_id: 1,
        }
    }
}

pub(super) const TITLES: &[&str] = &[
    "Bildklassifikator (ResNet-50) feintunen",
    "Sprachmodell per LoRA anpassen",
    "Spracherkennung für Callcenter trainieren",
    "Empfehlungssystem für Online-Shop",
    "Wettermodell-Ensemble rechnen",
    "Bildgenerator-Stil trainieren",
    "Übersetzungsmodell destillieren",
    "Betrugserkennung für Zahlungen",
    "Medizinische Bildsegmentierung",
    "Chatbot-Embeddings neu berechnen",
    "Objekterkennung für Lagerroboter",
    "Videountertitel automatisch erzeugen",
];

/// Fiktive Auftraggeber.
pub(super) const CLIENTS: &[&str] = &[
    "Pixelwerk GmbH",
    "Nordlicht AI",
    "Datenfabrik Süd",
    "Uni Musterstadt",
    "QuantFox Capital",
    "MedScan Labs",
    "Logistik Kranich AG",
    "Startup Wolkenkratzer",
];

/// Vergütung pro TFLOPS-Sekunde. Große Jobs zahlen pro TFLOPS weniger (Marktpreis sinkt mit
/// effizienterer Hardware) – so bleiben Stromkosten in jeder Größenordnung relevant.
fn rate_per_tflop_second(tflops: f32) -> f64 {
    0.40 * (2.0 / tflops.max(2.0) as f64).sqrt()
}

impl JobBoard {
    /// Erzeugt ein Angebot passend zur vorhandenen Spitzen-Rechenleistung `capacity`.
    fn generate(&mut self, rng: &mut Rng, capacity: f32) -> Job {
        let base = capacity.max(1.0);
        // Meist machbar, manchmal fordernd (> Kapazität = läuft langsamer oder braucht Ausbau).
        let tflops = round_sig(base * rng.range(0.25, 1.25)).max(0.5);
        let duration_s = rng.range(40.0, 150.0).round();
        let tightness = rng.range(1.6, 2.6);
        let deadline_s = (duration_s * tightness).round();
        // Engere Fristen zahlen etwas mehr.
        let bonus = 1.0 + (2.6 - tightness as f64) * 0.15;
        let reward = (tflops as f64 * duration_s as f64 * rate_per_tflop_second(tflops) * bonus)
            .max(8.0)
            .round();
        let job = Job {
            id: self.next_id,
            title: rng.pick(TITLES),
            client: rng.pick(CLIENTS),
            tflops,
            duration_s,
            deadline_s,
            reward,
            progress_s: 0.0,
            elapsed_s: 0.0,
            assigned_tflops: 0.0,
        };
        self.next_id += 1;
        job
    }

    /// Hält das Angebot frisch: füllt auf und tauscht regelmäßig das älteste Angebot aus.
    pub fn refresh_offers(&mut self, rng: &mut Rng, capacity: f32, dt: f32) {
        self.next_refresh_s -= dt;
        if self.next_refresh_s <= 0.0 {
            self.next_refresh_s = OFFER_REFRESH_S;
            if self.offers.len() >= OFFER_COUNT {
                self.offers.remove(0);
            }
        }
        while self.offers.len() < OFFER_COUNT {
            let job = self.generate(rng, capacity);
            self.offers.push(job);
        }
    }

    /// Nimmt ein Angebot an. Gibt eine Fehlermeldung zurück, falls nicht möglich.
    pub fn accept(&mut self, id: u32) -> Result<&Job, &'static str> {
        if self.active.len() >= MAX_ACTIVE_JOBS {
            return Err("Maximal 3 Aufträge gleichzeitig.");
        }
        let index = self
            .offers
            .iter()
            .position(|j| j.id == id)
            .ok_or("Angebot nicht mehr verfügbar.")?;
        let job = self.offers.remove(index);
        self.active.push(job);
        Ok(self.active.last().expect("gerade eingefügt"))
    }

    /// Bricht einen laufenden Job ab (mit Vertragsstrafe).
    pub fn cancel(&mut self, id: u32) -> Option<JobEvent> {
        let index = self.active.iter().position(|j| j.id == id)?;
        let job = self.active.remove(index);
        self.failed += 1;
        Some(JobEvent::Failed {
            title: job.title,
            penalty: (job.reward * PENALTY_SHARE).round(),
        })
    }

    /// Gesamte geforderte Leistung aller laufenden Jobs.
    pub fn demand(&self) -> f32 {
        self.active.iter().map(|j| j.tflops).sum()
    }

    /// Simuliert `dt` Sekunden mit `available` TFLOPS. Ohne Netzwerk ruht der Fortschritt,
    /// die Frist läuft aber weiter.
    pub fn advance(&mut self, available: f32, network_ok: bool, dt: f32) -> Vec<JobEvent> {
        let mut remaining = if network_ok { available } else { 0.0 };
        for job in &mut self.active {
            let assigned = remaining.min(job.tflops);
            remaining -= assigned;
            job.assigned_tflops = assigned;
            job.progress_s += dt * assigned / job.tflops;
            job.elapsed_s += dt;
        }

        let mut events = Vec::new();
        self.active.retain(|job| {
            if job.progress_s >= job.duration_s {
                events.push(JobEvent::Completed {
                    title: job.title,
                    reward: job.reward,
                });
                false
            } else if job.elapsed_s >= job.deadline_s {
                events.push(JobEvent::Failed {
                    title: job.title,
                    penalty: (job.reward * PENALTY_SHARE).round(),
                });
                false
            } else {
                true
            }
        });
        for event in &events {
            match event {
                JobEvent::Completed { .. } => self.completed += 1,
                JobEvent::Failed { .. } => self.failed += 1,
            }
        }
        events
    }
}

/// Rundet auf zwei signifikante Stellen (glatte Anforderungen wie 1,3 / 47 / 1.200 TFLOPS).
fn round_sig(v: f32) -> f32 {
    if v <= 0.0 {
        return 0.0;
    }
    let magnitude = 10f32.powf(v.log10().floor() - 1.0);
    (v / magnitude).round() * magnitude
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board_with_job(tflops: f32, duration_s: f32, deadline_s: f32) -> JobBoard {
        let mut board = JobBoard::default();
        board.active.push(Job {
            id: 1,
            title: "Test",
            client: "Test",
            tflops,
            duration_s,
            deadline_s,
            reward: 100.0,
            progress_s: 0.0,
            elapsed_s: 0.0,
            assigned_tflops: 0.0,
        });
        board
    }

    #[test]
    fn job_completes_with_enough_compute() {
        let mut board = board_with_job(2.0, 10.0, 30.0);
        let mut events = Vec::new();
        for _ in 0..11 {
            events.extend(board.advance(5.0, true, 1.0));
        }
        assert!(matches!(events[..], [JobEvent::Completed { .. }]));
    }

    #[test]
    fn half_compute_runs_at_half_speed() {
        let mut board = board_with_job(2.0, 10.0, 100.0);
        board.advance(1.0, true, 4.0);
        assert!((board.active[0].progress() - 0.2).abs() < 1e-5);
    }

    #[test]
    fn job_fails_without_network() {
        let mut board = board_with_job(1.0, 5.0, 8.0);
        let mut events = Vec::new();
        for _ in 0..9 {
            events.extend(board.advance(10.0, false, 1.0));
        }
        assert!(matches!(events[..], [JobEvent::Failed { .. }]));
    }

    #[test]
    fn offers_scale_with_capacity() {
        let mut board = JobBoard::default();
        let mut rng = Rng::new(7);
        board.refresh_offers(&mut rng, 100.0, 0.0);
        assert_eq!(board.offers.len(), OFFER_COUNT);
        assert!(board.offers.iter().all(|j| j.tflops >= 20.0 && j.tflops <= 130.0));
    }

    #[test]
    fn rounding_to_two_significant_digits() {
        assert_eq!(round_sig(1234.0), 1200.0);
        assert!((round_sig(0.987) - 0.99).abs() < 1e-6);
    }
}
