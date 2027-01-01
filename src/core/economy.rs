//! Wirtschaft: Kontostand, Stromkosten, Spielzeit und Freischaltungen.
//!
//! Im Tycoon-Modus ist das Budget begrenzt; Stromkosten werden laufend abgebucht und
//! Auftragseinnahmen gutgeschrieben. Im Free-Build-Modus ist die Wallet `unlimited`: Die
//! Kosten werden nur als Telemetrie angezeigt und blockieren nie.

/// Spielzeit-Faktor: 1 Echtzeit-Sekunde = 1 Spielstunde.
/// Damit ist ein Spieltag 24 s lang und Stromkosten fallen spürbar ins Gewicht.
pub const GAME_SECONDS_PER_REAL_SECOND: f64 = 3_600.0;

/// Strompreis (Gewerbetarif) in € pro kWh.
pub const PRICE_PER_KWH: f64 = 0.35;

/// Kosten (€) für `wall_watts` Leistung über `real_seconds` Echtzeit.
pub fn electricity_cost(wall_watts: f64, real_seconds: f64) -> f64 {
    let hours = real_seconds * GAME_SECONDS_PER_REAL_SECOND / 3_600.0;
    wall_watts / 1_000.0 * hours * PRICE_PER_KWH
}

/// Stromkosten pro Spielstunde bei `wall_watts`.
pub fn electricity_cost_per_game_hour(wall_watts: f64) -> f64 {
    wall_watts / 1_000.0 * PRICE_PER_KWH
}

/// Gesamtumsatz, ab dem die jeweilige Hardware-Stufe im Shop freigeschaltet wird.
pub const TIER_THRESHOLDS: [(u8, f64); 4] = [(1, 0.0), (2, 1_000.0), (3, 10_000.0), (4, 75_000.0)];

/// Höchste freigeschaltete Stufe für einen Gesamtumsatz.
pub fn tier_for_earnings(total_earned: f64) -> u8 {
    TIER_THRESHOLDS
        .iter()
        .filter(|(_, threshold)| total_earned >= *threshold)
        .map(|(tier, _)| *tier)
        .max()
        .unwrap_or(1)
}

/// Umsatz, der für die nächste Stufe fehlt (`None` = alles freigeschaltet).
pub fn next_tier_threshold(total_earned: f64) -> Option<(u8, f64)> {
    TIER_THRESHOLDS
        .iter()
        .find(|(_, threshold)| total_earned < *threshold)
        .copied()
}

/// Anteil des Neupreises, den der Ankäufer für ein neuwertiges Teil zahlt.
pub const RESALE_SHARE: f64 = 0.60;

/// Verkaufserlös für ein Teil: höchstens [`RESALE_SHARE`] des Neupreises, abzüglich Verschleiß
/// und Staub; defekte Ware bringt nur Altmetall-Preise. Immer unter dem Einkaufspreis.
#[allow(dead_code)]
pub fn sell_price(new_price: f64, condition: &super::wear::Condition) -> f64 {
    sell_price_at(new_price, condition, RESALE_SHARE)
}

/// Wie [`sell_price`], aber mit verbessertem Ankaufsanteil (Upgrade „Ankaufs-Partner“).
pub fn sell_price_at(new_price: f64, condition: &super::wear::Condition, share: f64) -> f64 {
    let wear = f64::from(condition.wear.clamp(0.0, 1.0));
    let dust = f64::from(condition.dust.clamp(0.0, 1.0));
    let mut value = new_price * share * (1.0 - 0.45 * wear) * (1.0 - 0.15 * dust);
    if condition.broken {
        value *= 0.25;
    }
    (value.max(1.0).min(new_price * share)).round().max(1.0)
}

/// Kontostand eines Spielstands.
#[derive(Debug, Clone)]
pub struct Wallet {
    balance: f64,
    unlimited: bool,
}

impl Wallet {
    pub fn limited(start_balance: f64) -> Self {
        Self {
            balance: start_balance,
            unlimited: false,
        }
    }

    pub fn unlimited() -> Self {
        Self {
            balance: 0.0,
            unlimited: true,
        }
    }

    pub fn balance(&self) -> f64 {
        self.balance
    }

    /// Setzt den Kontostand direkt (Koop: Abgleich mit der gemeinsamen Kasse).
    pub fn set_balance(&mut self, balance: f64) {
        if !self.unlimited {
            self.balance = balance;
        }
    }

    pub fn is_unlimited(&self) -> bool {
        self.unlimited
    }

    pub fn can_afford(&self, amount: f64) -> bool {
        self.unlimited || self.balance >= amount
    }

    /// Bucht `amount` ab, falls bezahlbar. Gibt `false` zurück, wenn das Geld nicht reicht.
    pub fn try_spend(&mut self, amount: f64) -> bool {
        if self.unlimited {
            return true;
        }
        if self.balance >= amount {
            self.balance -= amount;
            true
        } else {
            false
        }
    }

    /// Laufende Kosten (Strom): werden immer abgebucht, das Konto darf ins Minus gehen.
    pub fn charge(&mut self, amount: f64) {
        if !self.unlimited {
            self.balance -= amount;
        }
    }

    /// Einnahme gutschreiben.
    pub fn earn(&mut self, amount: f64) {
        if !self.unlimited {
            self.balance += amount;
        }
    }

    /// Anzeigetext für das HUD.
    pub fn display(&self) -> String {
        if self.unlimited {
            "unbegrenzt".to_string()
        } else {
            format_money(self.balance)
        }
    }
}

/// Formatiert einen Betrag als `1.234,56 €`.
pub fn format_money(amount: f64) -> String {
    let negative = amount < 0.0 && amount.abs() >= 0.005;
    let cents = (amount.abs() * 100.0).round() as u64;
    let euros = cents / 100;
    let rest = cents % 100;

    // Tausenderpunkte einfügen.
    let digits = euros.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(ch);
    }

    format!("{}{},{:02} €", if negative { "-" } else { "" }, grouped, rest)
}

/// Spielzeit als "Tag 3, 14:00".
pub fn format_clock(game_hours: f64) -> String {
    let total_minutes = (game_hours * 60.0) as u64;
    let day = total_minutes / (24 * 60) + 1;
    let hour = (total_minutes / 60) % 24;
    let minute = total_minutes % 60;
    format!("Tag {day}, {hour:02}:{minute:02}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn selling_always_pays_less_than_buying() {
        use crate::core::wear::Condition;
        for price in [8.0, 45.0, 380.0, 10_000.0] {
            let new = super::sell_price(price, &Condition::NEW);
            let worn = super::sell_price(price, &Condition::used(0.8, 0.9));
            assert!(new < price, "{new} < {price}");
            assert!(worn < new);
            assert!(worn >= 1.0);
        }
    }

    use super::*;

    #[test]
    fn money_formatting() {
        assert_eq!(format_money(0.0), "0,00 €");
        assert_eq!(format_money(750.0), "750,00 €");
        assert_eq!(format_money(1234.5), "1.234,50 €");
        assert_eq!(format_money(-1_000_000.0), "-1.000.000,00 €");
    }

    #[test]
    fn limited_wallet_blocks_overspending() {
        let mut w = Wallet::limited(100.0);
        assert!(w.try_spend(60.0));
        assert!(!w.try_spend(60.0));
        w.charge(50.0);
        assert!(w.display().starts_with('-'));
        assert!(Wallet::unlimited().try_spend(1e12));
    }

    #[test]
    fn electricity_is_priced_per_game_hour() {
        // 1 kW eine Echtzeit-Sekunde = 1 kWh Spielzeit = 0,35 €.
        assert!((electricity_cost(1_000.0, 1.0) - 0.35).abs() < 1e-9);
    }

    #[test]
    fn tiers_unlock_with_earnings() {
        assert_eq!(tier_for_earnings(0.0), 1);
        assert_eq!(tier_for_earnings(3_000.0), 2);
        assert_eq!(tier_for_earnings(1e9), 4);
        assert_eq!(next_tier_threshold(3_000.0), Some((3, 10_000.0)));
    }

    #[test]
    fn clock_formatting() {
        assert_eq!(format_clock(8.0), "Tag 1, 08:00");
        assert_eq!(format_clock(24.0 + 14.5), "Tag 2, 14:30");
    }
}
