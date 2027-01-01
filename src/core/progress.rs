//! Fortschritt im Tycoon-Modus: Spielerlevel, freischaltbare Funktionen und Upgrades.
//!
//! * Das **Level** ergibt sich aus dem Gesamtumsatz (`SessionData::total_earned`) – es muss also
//!   nichts extra gespeichert werden, und alte Spielstände haben sofort das passende Level.
//! * Manche Funktionen (Kleinanzeigen, Vermietung …) sind erst ab einem Level nutzbar
//!   ([`Feature`]). Im Free-Build-Modus ist alles offen.
//! * **Upgrades** sind teure Dauer-Boni für die späte Spielphase (Strompreis, Auftragslohn,
//!   Mieteinnahmen, Versicherung, Ankaufspreise, Vertragsbüro). Jedes hat drei Ränge, die je ein
//!   Mindestlevel und viel Geld verlangen.

use super::economy::Wallet;

/// Gesamtumsatz (€), ab dem das jeweilige Level erreicht ist (Index 0 = Level 1).
pub const LEVEL_THRESHOLDS: [f64; 20] = [
    0.0,
    500.0,
    1_500.0,
    3_500.0,
    7_500.0,
    15_000.0,
    30_000.0,
    55_000.0,
    90_000.0,
    150_000.0,
    250_000.0,
    400_000.0,
    650_000.0,
    1_000_000.0,
    1_600_000.0,
    2_500_000.0,
    4_000_000.0,
    6_500_000.0,
    10_000_000.0,
    16_000_000.0,
];

pub const MAX_LEVEL: u32 = LEVEL_THRESHOLDS.len() as u32;

/// Level für einen Gesamtumsatz.
pub fn level_for_earnings(total_earned: f64) -> u32 {
    LEVEL_THRESHOLDS.iter().filter(|t| total_earned >= **t).count().max(1) as u32
}

/// Fortschritt im aktuellen Level: (Anteil 0..1, Umsatz der nächsten Schwelle).
/// `None` als Schwelle = Höchstlevel.
pub fn level_progress(total_earned: f64) -> (f32, Option<f64>) {
    let level = level_for_earnings(total_earned) as usize;
    let Some(&next) = LEVEL_THRESHOLDS.get(level) else {
        return (1.0, None);
    };
    let start = LEVEL_THRESHOLDS[level - 1];
    (((total_earned - start) / (next - start)).clamp(0.0, 1.0) as f32, Some(next))
}

/// Titel zum Level (für Anzeige und Level-Up-Meldung).
pub fn level_title(level: u32) -> &'static str {
    match level {
        0..=1 => "Kellerbastler",
        2..=3 => "Hobby-Admin",
        4..=5 => "Kleinunternehmer",
        6..=7 => "Hoster",
        8..=9 => "Rechenzentrumsleiter",
        10..=12 => "Cloud-Anbieter",
        13..=16 => "Hyperscaler",
        _ => "Rechenzentrums-Legende",
    }
}

/// Funktionen, die erst ab einem bestimmten Level zur Verfügung stehen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Feature {
    Benchmark,
    Market,
    Upgrades,
    Hosting,
    Vm,
}

impl Feature {
    pub const ALL: [Feature; 5] =
        [Feature::Benchmark, Feature::Market, Feature::Upgrades, Feature::Hosting, Feature::Vm];

    pub fn required_level(self) -> u32 {
        match self {
            Feature::Benchmark => 2,
            Feature::Market => 3,
            Feature::Upgrades => 4,
            Feature::Hosting => 5,
            Feature::Vm => 8,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Feature::Benchmark => "Benchmark",
            Feature::Market => "Kleinanzeigen",
            Feature::Upgrades => "Upgrades",
            Feature::Hosting => "Vermietung",
            Feature::Vm => "Virtuelle Maschine",
        }
    }

    /// Meldung, wenn die Funktion noch gesperrt ist.
    pub fn locked_message(self, level: u32) -> String {
        format!(
            "{} ab Level {} (du bist Level {level}) – verdiene mit Aufträgen Umsatz.",
            self.label(),
            self.required_level()
        )
    }
}

/// Die Upgrade-Reihen; jede hat [`RANKS`] Ränge.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Track {
    /// Ökostrom-Vertrag: günstigerer Strom.
    Power,
    /// Vertriebsteam: höhere Auftragsbelohnungen.
    Sales,
    /// Cloud-Marketing: höhere Mietpreise.
    Hosting,
    /// Vertragsversicherung: geringere Strafen.
    Insurance,
    /// Ankaufs-Partner: bessere Verkaufspreise für Gebrauchtteile.
    Resale,
    /// Vertragsbüro: mehr gleichzeitige Mietverträge.
    Office,
}

pub const RANKS: usize = 3;

/// Ein Rang einer Upgrade-Reihe.
#[derive(Clone, Copy, Debug)]
pub struct Rank {
    pub cost: f64,
    pub min_level: u32,
    /// Wirkung; Bedeutung je nach Reihe (Faktor, Anteil oder Anzahl).
    pub value: f64,
}

const fn rank(cost: f64, min_level: u32, value: f64) -> Rank {
    Rank { cost, min_level, value }
}

impl Track {
    pub const ALL: [Track; 6] =
        [Track::Power, Track::Sales, Track::Hosting, Track::Insurance, Track::Resale, Track::Office];

    fn index(self) -> usize {
        Track::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }

    pub fn label(self) -> &'static str {
        match self {
            Track::Power => "Ökostrom-Vertrag",
            Track::Sales => "Vertriebsteam",
            Track::Hosting => "Cloud-Marketing",
            Track::Insurance => "Vertragsversicherung",
            Track::Resale => "Ankaufs-Partner",
            Track::Office => "Vertragsbüro",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Track::Power => "Langfristige Abnahmeverträge senken deinen Strompreis.",
            Track::Sales => "Eigene Verkäufer holen bessere Konditionen bei Aufträgen heraus.",
            Track::Hosting => "Professionelles Marketing: Kunden zahlen mehr für deine Vermietung.",
            Track::Insurance => "Vertragsstrafen bei gescheiterten Aufträgen und Kündigungen sinken.",
            Track::Resale => "Feste Abnehmer zahlen mehr für dein gebrauchtes Zubehör.",
            Track::Office => "Mehr Sachbearbeiter – mehr Mietverträge gleichzeitig.",
        }
    }

    pub fn ranks(self) -> [Rank; RANKS] {
        match self {
            Track::Power => [rank(25_000.0, 6, 0.92), rank(100_000.0, 10, 0.84), rank(400_000.0, 14, 0.75)],
            Track::Sales => [rank(20_000.0, 5, 1.08), rank(80_000.0, 9, 1.16), rank(300_000.0, 13, 1.25)],
            Track::Hosting => [rank(30_000.0, 7, 1.10), rank(120_000.0, 11, 1.20), rank(450_000.0, 15, 1.35)],
            Track::Insurance => [rank(15_000.0, 5, 0.66), rank(60_000.0, 8, 0.33), rank(200_000.0, 12, 0.10)],
            Track::Resale => [rank(25_000.0, 6, 0.65), rank(90_000.0, 9, 0.70), rank(300_000.0, 12, 0.75)],
            Track::Office => [rank(40_000.0, 7, 3.0), rank(150_000.0, 11, 6.0), rank(500_000.0, 16, 12.0)],
        }
    }

    /// Wirkung eines Rangs als Text ("-8 % Strompreis").
    pub fn effect_text(self, rank: &Rank) -> String {
        let pct = |f: f64| ((f - 1.0) * 100.0).round() as i32;
        match self {
            Track::Power => format!("{} % Strompreis", pct(rank.value)),
            Track::Sales => format!("+{} % Auftragslohn", pct(rank.value)),
            Track::Hosting => format!("+{} % Mieteinnahmen", pct(rank.value)),
            Track::Insurance => format!("Strafen nur noch {} %", (rank.value * 100.0).round()),
            Track::Resale => format!("Ankauf zahlt {} % des Neupreises", (rank.value * 100.0).round()),
            Track::Office => format!("+{} Verträge gleichzeitig", rank.value as u32),
        }
    }
}

/// Gekaufte Upgrades (Rang je Reihe, 0 = keins).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Upgrades {
    ranks: [u8; 6],
}

impl Upgrades {
    pub fn rank(&self, track: Track) -> usize {
        usize::from(self.ranks[track.index()]).min(RANKS)
    }

    /// Wert des aktuellen Rangs, sonst `base`.
    fn value(&self, track: Track, base: f64) -> f64 {
        match self.rank(track) {
            0 => base,
            r => track.ranks()[r - 1].value,
        }
    }

    /// Nächster kaufbarer Rang (`None` = Reihe ausgebaut).
    pub fn next(&self, track: Track) -> Option<Rank> {
        track.ranks().get(self.rank(track)).copied()
    }

    /// Kauft den nächsten Rang: Mindestlevel und Geld müssen stimmen.
    pub fn buy(&mut self, track: Track, level: u32, wallet: &mut Wallet) -> Result<Rank, String> {
        let next = self.next(track).ok_or("Schon auf dem höchsten Rang.")?;
        if level < next.min_level {
            return Err(format!("{} braucht Level {} (du bist Level {level}).", track.label(), next.min_level));
        }
        if !wallet.try_spend(next.cost) {
            return Err("Nicht genug Geld auf dem Konto.".to_string());
        }
        self.ranks[track.index()] += 1;
        Ok(next)
    }

    pub fn power_factor(&self) -> f64 {
        self.value(Track::Power, 1.0)
    }

    pub fn reward_factor(&self) -> f64 {
        self.value(Track::Sales, 1.0)
    }

    pub fn rent_factor(&self) -> f64 {
        self.value(Track::Hosting, 1.0)
    }

    pub fn penalty_factor(&self) -> f64 {
        self.value(Track::Insurance, 1.0)
    }

    /// Anteil des Neupreises, den der Ankäufer zahlt.
    pub fn resale_share(&self) -> f64 {
        self.value(Track::Resale, super::economy::RESALE_SHARE)
    }

    /// Höchstzahl gleichzeitiger Mietverträge.
    pub fn max_rentals(&self) -> usize {
        super::hosting::MAX_RENTALS + self.value(Track::Office, 0.0) as usize
    }

    pub fn to_vec(&self) -> Vec<u8> {
        self.ranks.to_vec()
    }

    pub fn from_slice(saved: &[u8]) -> Self {
        let mut ranks = [0u8; 6];
        for (slot, value) in ranks.iter_mut().zip(saved) {
            *slot = (*value).min(RANKS as u8);
        }
        Self { ranks }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_follow_earnings() {
        assert_eq!(level_for_earnings(0.0), 1);
        assert_eq!(level_for_earnings(499.0), 1);
        assert_eq!(level_for_earnings(500.0), 2);
        assert_eq!(level_for_earnings(1e12), MAX_LEVEL);
        assert!(LEVEL_THRESHOLDS.windows(2).all(|w| w[0] < w[1]));
        let (share, next) = level_progress(1_000.0);
        assert!((share - 0.5).abs() < 1e-6 && next == Some(1_500.0));
        assert_eq!(level_progress(1e12).1, None);
    }

    #[test]
    fn upgrades_need_level_and_money() {
        let mut up = Upgrades::default();
        let mut wallet = Wallet::limited(1_000_000.0);
        assert!(up.buy(Track::Power, 1, &mut wallet).is_err());
        assert_eq!(wallet.balance(), 1_000_000.0);
        assert!(up.buy(Track::Power, 6, &mut wallet).is_ok());
        assert_eq!(wallet.balance(), 975_000.0);
        assert!((up.power_factor() - 0.92).abs() < 1e-9);
        assert!(up.buy(Track::Power, 6, &mut wallet).is_err());
        let mut poor = Wallet::limited(10.0);
        assert!(Upgrades::default().buy(Track::Sales, 20, &mut poor).is_err());
    }

    #[test]
    fn ranks_get_better_and_save_roundtrips() {
        for track in Track::ALL {
            let r = track.ranks();
            assert!(r.windows(2).all(|w| w[0].cost < w[1].cost && w[0].min_level < w[1].min_level));
            assert!(r[0].min_level >= Feature::Upgrades.required_level());
        }
        let mut up = Upgrades::default();
        let mut wallet = Wallet::limited(1e9);
        up.buy(Track::Office, 20, &mut wallet).unwrap();
        up.buy(Track::Resale, 20, &mut wallet).unwrap();
        assert_eq!(Upgrades::from_slice(&up.to_vec()), up);
        assert_eq!(up.max_rentals(), super::super::hosting::MAX_RENTALS + 3);
        assert!(up.resale_share() < 1.0);
        assert_eq!(Upgrades::from_slice(&[9, 9]).rank(Track::Power), RANKS);
    }
}
