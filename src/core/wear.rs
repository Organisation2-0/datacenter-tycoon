//! Zustand / Verschleiß von Hardware.
//!
//! * `dust`: Staubbelag (0 = sauber, 1 = komplett zugesetzt). Verschlechtert die Kühlung, wird
//!   vom Staub-Shader sichtbar gemacht und lässt sich mit Druckluft (Taste R) entfernen.
//! * `wear`: Abnutzung (Kratzer, gealterte Wärmeleitpaste, müde Lüfterlager). Wächst unter
//!   Last und Hitze und erhöht die Ausfallwahrscheinlichkeit.
//! * `broken`: Das Teil ist ausgefallen und muss repariert werden.

/// Physischer Zustand eines Hardware-Teils.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Condition {
    pub dust: f32,
    pub wear: f32,
    pub broken: bool,
}

impl Condition {
    /// Fabrikneue Hardware (Free-Build-Katalog, Tycoon-Shop).
    pub const NEW: Condition = Condition {
        dust: 0.0,
        wear: 0.0,
        broken: false,
    };

    pub fn used(dust: f32, wear: f32) -> Self {
        Self {
            dust: dust.clamp(0.0, 1.0),
            wear: wear.clamp(0.0, 1.0),
            broken: false,
        }
    }

    /// Lesbare Zustandsbeschreibung für das UI.
    pub fn label(&self) -> &'static str {
        if self.broken {
            return "DEFEKT";
        }
        let worst = self.dust.max(self.wear);
        match worst {
            w if w < 0.05 => "Neuware",
            w if w < 0.35 => "Leichte Gebrauchsspuren",
            w if w < 0.70 => "Gebraucht & verstaubt",
            _ => "Stark verschlissen",
        }
    }

    /// Multiplikator auf den Wärmewiderstand des Kühlers (1.0 = ideal).
    /// Staub isoliert die Kühlrippen, alte Wärmeleitpaste verschlechtert den Übergang.
    pub fn thermal_penalty(&self) -> f32 {
        1.0 + self.dust * 0.55 + self.wear * 0.25
    }

    /// Maximale Lüfterdrehzahl sinkt mit verschlissenen Lagern leicht.
    pub fn fan_rpm_factor(&self) -> f32 {
        1.0 - self.wear * 0.2
    }

    /// Ausfallrate (pro Echtzeit-Sekunde) bei gegebener Temperatur.
    /// Verschleiß erhöht sie exponentiell, Temperaturen über 70 °C ebenfalls.
    pub fn failure_rate(&self, temp_c: f32) -> f32 {
        let heat = ((temp_c - 70.0).max(0.0) / 8.0).exp();
        3.0e-5 * (4.0 * self.wear).exp() * heat
    }

    /// Quantisierter Optik-Zustand (für das Neuzeichnen bei sichtbarer Änderung).
    pub fn visual_bucket(&self) -> (u8, u8) {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 7.0).round() as u8;
        (q(self.dust), q(self.wear))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worn_hot_hardware_fails_more_often() {
        let fresh = Condition::NEW;
        let worn = Condition::used(0.0, 0.8);
        assert!(worn.failure_rate(60.0) > fresh.failure_rate(60.0) * 10.0);
        assert!(fresh.failure_rate(90.0) > fresh.failure_rate(60.0) * 5.0);
    }
}
