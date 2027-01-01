//! Vermietung (nur Tycoon-Modus): Die Kerne, der Arbeitsspeicher und der Speicherplatz laufender
//! Server lassen sich an Kunden vermieten – Minecraft- und andere Spieleserver, Cloud-VMs,
//! SSH-/Shell-Konten, Webhosting und reiner Speicherplatz.
//!
//! * Ein Vertrag reserviert Kerne, RAM und Speicher und zahlt **pro Spielstunde**, solange er
//!   bedient wird. Die Kapazität kommt aus der Telemetrie (nur Server, die laufen).
//! * Ohne Netzwerk oder wenn die Kapazität nicht mehr reicht (Server aus, ausgefallen), steht der
//!   Vertrag still: Es gibt kein Geld, und nach [`MAX_DOWNTIME_H`] Stunden am Stück kündigt der
//!   Kunde und verlangt eine Gutschrift.
//! * Mehrere Verträge werden in Reihenfolge bedient (ältester zuerst).

use super::rng::Rng;

/// Anzahl gleichzeitiger Angebote.
const OFFER_COUNT: usize = 6;
/// Neue Angebote alle … Sekunden (Echtzeit).
const OFFER_REFRESH_S: f32 = 40.0;
/// Höchstzahl gleichzeitiger Verträge.
pub const MAX_RENTALS: usize = 12;
/// So lange (Spielstunden) darf ein Vertrag am Stück ausfallen, bevor der Kunde geht.
pub const MAX_DOWNTIME_H: f32 = 24.0;
/// Gutschrift bei Kündigung durch Ausfall bzw. Kündigungsgebühr (in Stundenpreisen).
const PENALTY_HOURS: f64 = 12.0;
const CANCEL_FEE_HOURS: f64 = 6.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Service {
    Minecraft,
    GameServer,
    Cloud,
    Ssh,
    Web,
    Storage,
}

struct Template {
    cores: (u32, u32),
    ram_gb: (u32, u32),
    storage_tb: (f32, f32),
    /// Preisfaktor: Echtzeit-Dienste (Spiele) zahlen mehr, reiner Speicher weniger.
    factor: f64,
    customers: &'static [&'static str],
}

impl Service {
    pub const ALL: [Service; 6] = [
        Service::Minecraft,
        Service::GameServer,
        Service::Cloud,
        Service::Ssh,
        Service::Web,
        Service::Storage,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Service::Minecraft => "minecraft",
            Service::GameServer => "gameserver",
            Service::Cloud => "cloud",
            Service::Ssh => "ssh",
            Service::Web => "web",
            Service::Storage => "storage",
        }
    }

    pub fn from_id(id: &str) -> Option<Service> {
        Service::ALL.into_iter().find(|s| s.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Service::Minecraft => "Minecraft-Server",
            Service::GameServer => "Game-Server",
            Service::Cloud => "Cloud-VM",
            Service::Ssh => "SSH-/Shell-Server",
            Service::Web => "Webhosting",
            Service::Storage => "Speicherplatz / Backup",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Service::Minecraft => "Survival-Welt für Freunde oder Clan, braucht Takt und RAM.",
            Service::GameServer => "Dedizierter Server für Valheim, CS2, ARK & Co.",
            Service::Cloud => "Virtuelle Maschine für Firmenanwendungen.",
            Service::Ssh => "Shell-Zugang zum Entwickeln, Tunneln und für Bots.",
            Service::Web => "Webseiten, Shops und Datenbanken.",
            Service::Storage => "Große Datenmengen und Offsite-Backups.",
        }
    }

    fn template(self) -> Template {
        match self {
            Service::Minecraft => Template {
                cores: (2, 8),
                ram_gb: (4, 16),
                storage_tb: (0.02, 0.1),
                factor: 1.4,
                customers: &["Creeper Crew", "Schul-Clan 9b", "BlockBuilder e.V.", "Lukas & Freunde", "PixelDorf Community"],
            },
            Service::GameServer => Template {
                cores: (4, 12),
                ram_gb: (8, 32),
                storage_tb: (0.1, 0.5),
                factor: 1.3,
                customers: &["Clan Nachtwache", "LAN-Party Nord", "Survival-Gilde", "Esport-Verein Ost", "Vikings United"],
            },
            Service::Cloud => Template {
                cores: (2, 32),
                ram_gb: (4, 128),
                storage_tb: (0.1, 2.0),
                factor: 1.0,
                customers: &["Pixelwerk GmbH", "Datenfabrik Süd", "Logistik Kranich AG", "Nordlicht AI", "QuantFox Capital"],
            },
            Service::Ssh => Template {
                cores: (1, 2),
                ram_gb: (1, 4),
                storage_tb: (0.02, 0.1),
                factor: 0.9,
                customers: &["Hacklab Leipzig", "Uni-Studierende", "Freelancer Jonas", "Bot-Bastler", "Tunnel-Kollektiv"],
            },
            Service::Web => Template {
                cores: (2, 8),
                ram_gb: (4, 16),
                storage_tb: (0.1, 1.0),
                factor: 0.95,
                customers: &["Bäckerei Hoffmann", "Shopfabrik", "Fahrrad-Blog", "Stadtwerke Musterstadt", "Yoga-Studio Lotus"],
            },
            Service::Storage => Template {
                cores: (1, 1),
                ram_gb: (2, 8),
                storage_tb: (2.0, 40.0),
                factor: 0.7,
                customers: &["Foto-Archiv Weber", "MedScan Labs", "Steuerberatung Klein", "Uni Musterstadt", "Filmclub Lichtspiel"],
            },
        }
    }
}

/// Kapazität bzw. Bedarf an Rechnerressourcen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Capacity {
    pub cores: u32,
    pub ram_gb: u32,
    pub storage_tb: f32,
}

impl Capacity {
    pub fn fits_in(self, free: Capacity) -> bool {
        self.cores <= free.cores && self.ram_gb <= free.ram_gb && self.storage_tb <= free.storage_tb + 1e-4
    }

    fn sub(self, other: Capacity) -> Capacity {
        Capacity {
            cores: self.cores.saturating_sub(other.cores),
            ram_gb: self.ram_gb.saturating_sub(other.ram_gb),
            storage_tb: (self.storage_tb - other.storage_tb).max(0.0),
        }
    }

    fn add(self, other: Capacity) -> Capacity {
        Capacity {
            cores: self.cores + other.cores,
            ram_gb: self.ram_gb + other.ram_gb,
            storage_tb: self.storage_tb + other.storage_tb,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub id: u32,
    pub service: Service,
    pub customer: String,
    pub need: Capacity,
    /// Miete pro Spielstunde.
    pub price_per_h: f64,
    /// Vertragslaufzeit in Spielstunden.
    pub term_h: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rental {
    pub offer: Offer,
    pub elapsed_h: f32,
    /// Ausfall am Stück (Spielstunden).
    pub down_h: f32,
    pub earned: f64,
    /// Wird der Vertrag aktuell bedient? (nur Anzeige)
    pub served: bool,
}

impl Rental {
    pub fn remaining_h(&self) -> f32 {
        (self.offer.term_h - self.elapsed_h).max(0.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum HostingEvent {
    /// Laufzeit abgelaufen (Kunde zufrieden).
    Expired { customer: String, service: Service, earned: f64 },
    /// Kunde hat wegen Ausfällen gekündigt; `penalty` wird als Gutschrift abgebucht.
    Lost { customer: String, service: Service, penalty: f64 },
}

#[derive(Debug, Clone)]
pub struct HostingBoard {
    pub offers: Vec<Offer>,
    pub active: Vec<Rental>,
    pub completed: u32,
    pub cancelled: u32,
    pub(super) next_refresh_s: f32,
    pub(super) next_id: u32,
}

impl Default for HostingBoard {
    fn default() -> Self {
        Self { offers: Vec::new(), active: Vec::new(), completed: 0, cancelled: 0, next_refresh_s: 0.0, next_id: 1 }
    }
}

/// Miete pro Spielstunde für einen Bedarf.
pub fn price_per_hour(need: Capacity, service: Service) -> f64 {
    let base = f64::from(need.cores) * 0.012 + f64::from(need.ram_gb) * 0.005 + f64::from(need.storage_tb) * 0.25;
    ((base * service.template().factor) * 100.0).round().max(2.0) / 100.0
}

/// Rundet auf „glatte“ Größen (1, 2, 4, 8, 12, 16, 24, 32, 48, 64, 96, 128 …).
fn snap_gb(value: f32) -> u32 {
    const STEPS: [u32; 13] = [1, 2, 4, 8, 12, 16, 24, 32, 48, 64, 96, 128, 256];
    *STEPS.iter().min_by(|a, b| (**a as f32 - value).abs().total_cmp(&(**b as f32 - value).abs())).unwrap_or(&1)
}

fn snap_tb(value: f32) -> f32 {
    if value < 0.2 {
        (value * 100.0).round() / 100.0
    } else if value < 2.0 {
        (value * 10.0).round() / 10.0
    } else {
        value.round()
    }
    .max(0.01)
}

impl HostingBoard {
    /// Erzeugt ein Angebot, das zur vorhandenen Kapazität passt (meist machbar, manchmal fordernd).
    fn generate(&mut self, rng: &mut Rng, cap: Capacity) -> Offer {
        let service = *rng.pick(&Service::ALL);
        let t = service.template();
        let cores_hi = t.cores.1.min(((cap.cores as f32 * 0.9) as u32).max(t.cores.0));
        let ram_hi = t.ram_gb.1.min(((cap.ram_gb as f32 * 0.9) as u32).max(t.ram_gb.0));
        let tb_hi = t.storage_tb.1.min((cap.storage_tb * 0.9).max(t.storage_tb.0));
        let cores = rng.range(t.cores.0 as f32, cores_hi as f32 + 0.99).floor() as u32;
        let ram_gb = snap_gb(rng.range(t.ram_gb.0 as f32, ram_hi as f32)).clamp(t.ram_gb.0, t.ram_gb.1.max(t.ram_gb.0));
        let storage_tb = snap_tb(rng.range(t.storage_tb.0, tb_hi.max(t.storage_tb.0)));
        let need = Capacity { cores: cores.clamp(t.cores.0, t.cores.1), ram_gb, storage_tb };
        let offer = Offer {
            id: self.next_id,
            service,
            customer: (*rng.pick(t.customers)).to_string(),
            need,
            price_per_h: price_per_hour(need, service),
            term_h: (rng.range(24.0, 240.0) / 12.0).round() * 12.0,
        };
        self.next_id += 1;
        offer
    }

    /// Hält das Angebot frisch: füllt auf und tauscht regelmäßig das älteste Angebot aus.
    pub fn refresh_offers(&mut self, rng: &mut Rng, cap: Capacity, dt_s: f32) {
        self.next_refresh_s -= dt_s;
        if self.next_refresh_s <= 0.0 {
            self.next_refresh_s = OFFER_REFRESH_S;
            if self.offers.len() >= OFFER_COUNT {
                self.offers.remove(0);
            }
        }
        while self.offers.len() < OFFER_COUNT {
            let offer = self.generate(rng, cap);
            self.offers.push(offer);
        }
    }

    /// Von laufenden Verträgen reservierte Ressourcen.
    pub fn allocated(&self) -> Capacity {
        self.active.iter().fold(Capacity::default(), |acc, r| acc.add(r.offer.need))
    }

    /// Bedient derzeit reservierte (tatsächlich laufende) Ressourcen.
    pub fn served(&self) -> Capacity {
        self.active.iter().filter(|r| r.served).fold(Capacity::default(), |acc, r| acc.add(r.offer.need))
    }

    /// Einnahmen pro Spielstunde der aktuell bedienten Verträge.
    pub fn income_per_hour(&self) -> f64 {
        self.active.iter().filter(|r| r.served).map(|r| r.offer.price_per_h).sum()
    }

    /// Nimmt ein Angebot an, wenn noch genug freie Kapazität da ist.
    #[allow(dead_code)]
    pub fn accept(&mut self, id: u32, cap: Capacity) -> Result<&Rental, String> {
        self.accept_with(id, cap, MAX_RENTALS)
    }

    /// Wie [`Self::accept`], aber mit einer (durch Upgrades) erhöhten Vertragsgrenze.
    pub fn accept_with(&mut self, id: u32, cap: Capacity, max_rentals: usize) -> Result<&Rental, String> {
        if self.active.len() >= max_rentals {
            return Err(format!("Maximal {max_rentals} Verträge gleichzeitig."));
        }
        let index = self.offers.iter().position(|o| o.id == id).ok_or("Angebot nicht mehr verfügbar.")?;
        let free = cap.sub(self.allocated());
        let need = self.offers[index].need;
        if !need.fits_in(free) {
            return Err(format!(
                "Nicht genug freie Kapazität: frei {} Kerne, {} GB RAM, {:.2} TB.",
                free.cores, free.ram_gb, free.storage_tb
            ));
        }
        let offer = self.offers.remove(index);
        self.active.push(Rental { offer, elapsed_h: 0.0, down_h: 0.0, earned: 0.0, served: true });
        Ok(self.active.last().expect("gerade eingefügt"))
    }

    /// Kündigt einen laufenden Vertrag (Gebühr = wenige Stundenmieten). Gibt die Gebühr zurück.
    pub fn cancel(&mut self, id: u32) -> Option<f64> {
        let index = self.active.iter().position(|r| r.offer.id == id)?;
        let rental = self.active.remove(index);
        self.cancelled += 1;
        Some((rental.offer.price_per_h * CANCEL_FEE_HOURS * 100.0).round() / 100.0)
    }

    /// Simuliert `dt_h` Spielstunden. Gibt die Einnahmen und Ereignisse zurück.
    pub fn advance(&mut self, cap: Capacity, network_ok: bool, dt_h: f32) -> (f64, Vec<HostingEvent>) {
        let mut free = if network_ok { cap } else { Capacity::default() };
        let mut income = 0.0;
        for rental in &mut self.active {
            rental.elapsed_h += dt_h;
            if rental.offer.need.fits_in(free) {
                free = free.sub(rental.offer.need);
                rental.served = true;
                rental.down_h = 0.0;
                let pay = rental.offer.price_per_h * f64::from(dt_h);
                rental.earned += pay;
                income += pay;
            } else {
                rental.served = false;
                rental.down_h += dt_h;
            }
        }
        let mut events = Vec::new();
        self.active.retain(|r| {
            if r.down_h >= MAX_DOWNTIME_H {
                events.push(HostingEvent::Lost {
                    customer: r.offer.customer.clone(),
                    service: r.offer.service,
                    penalty: (r.offer.price_per_h * PENALTY_HOURS * 100.0).round() / 100.0,
                });
                false
            } else if r.elapsed_h >= r.offer.term_h {
                events.push(HostingEvent::Expired {
                    customer: r.offer.customer.clone(),
                    service: r.offer.service,
                    earned: r.earned,
                });
                false
            } else {
                true
            }
        });
        for event in &events {
            match event {
                HostingEvent::Expired { .. } => self.completed += 1,
                HostingEvent::Lost { .. } => self.cancelled += 1,
            }
        }
        (income, events)
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    const BIG: Capacity = Capacity { cores: 32, ram_gb: 128, storage_tb: 10.0 };

    fn offer(id: u32, cores: u32, ram_gb: u32, tb: f32) -> Offer {
        let need = Capacity { cores, ram_gb, storage_tb: tb };
        Offer { id, service: Service::Minecraft, customer: "Test".into(), need, price_per_h: price_per_hour(need, Service::Minecraft), term_h: 48.0 }
    }

    #[test]
    fn accepting_reserves_capacity_and_blocks_overbooking() {
        let mut board = HostingBoard::default();
        board.offers = vec![offer(1, 20, 64, 1.0), offer(2, 20, 16, 1.0)];
        assert!(board.accept(1, BIG).is_ok());
        assert_eq!(board.allocated().cores, 20);
        let err = board.accept(2, BIG).unwrap_err();
        assert!(err.contains("Nicht genug freie Kapazität"), "{err}");
        assert_eq!(board.active.len(), 1);
    }

    #[test]
    fn served_rentals_pay_per_hour_and_expire() {
        let mut board = HostingBoard::default();
        board.offers = vec![offer(1, 4, 8, 0.05)];
        let price = board.offers[0].price_per_h;
        board.accept(1, BIG).unwrap();
        let (income, events) = board.advance(BIG, true, 10.0);
        assert!((income - price * 10.0).abs() < 1e-9);
        assert!(events.is_empty());
        let (_, events) = board.advance(BIG, true, 40.0);
        assert!(matches!(events[..], [HostingEvent::Expired { .. }]), "{events:?}");
        assert!(board.active.is_empty());
        assert_eq!(board.completed, 1);
    }

    #[test]
    fn outages_stop_payment_and_eventually_lose_the_customer() {
        let mut board = HostingBoard::default();
        board.offers = vec![offer(1, 4, 8, 0.05)];
        board.accept(1, BIG).unwrap();
        // Ohne Netzwerk: kein Geld, Ausfall zählt.
        let (income, events) = board.advance(BIG, false, 10.0);
        assert_eq!(income, 0.0);
        assert!(events.is_empty());
        assert!(!board.active[0].served);
        // Erholung setzt den Ausfallzähler zurück.
        board.advance(BIG, true, 1.0);
        assert_eq!(board.active[0].down_h, 0.0);
        // Zu lange ohne Kapazität: Kunde geht und verlangt Gutschrift.
        let (_, events) = board.advance(Capacity::default(), true, MAX_DOWNTIME_H + 1.0);
        assert!(matches!(events[..], [HostingEvent::Lost { penalty, .. }] if penalty > 0.0), "{events:?}");
    }

    #[test]
    fn contracts_are_served_in_order_when_capacity_shrinks() {
        let mut board = HostingBoard::default();
        board.offers = vec![offer(1, 8, 16, 0.1), offer(2, 8, 16, 0.1)];
        board.accept(1, BIG).unwrap();
        board.accept(2, BIG).unwrap();
        let small = Capacity { cores: 8, ram_gb: 16, storage_tb: 1.0 };
        board.advance(small, true, 1.0);
        assert!(board.active[0].served && !board.active[1].served);
    }

    #[test]
    fn offers_fit_the_capacity_and_prices_scale() {
        let mut board = HostingBoard::default();
        let mut rng = Rng::new(3);
        let cap = Capacity { cores: 16, ram_gb: 64, storage_tb: 8.0 };
        board.refresh_offers(&mut rng, cap, 0.0);
        assert_eq!(board.offers.len(), OFFER_COUNT);
        for o in &board.offers {
            assert!(o.need.cores >= 1 && o.price_per_h > 0.0 && o.term_h >= 12.0);
            // Große Angebote überfordern eine kleine Kapazität nicht dauerhaft.
            assert!(o.need.cores <= cap.cores.max(o.service.template().cores.1.min(2)) || o.need.cores <= 8, "{o:?}");
        }
        let small = price_per_hour(Capacity { cores: 2, ram_gb: 4, storage_tb: 0.1 }, Service::Cloud);
        let large = price_per_hour(Capacity { cores: 16, ram_gb: 64, storage_tb: 2.0 }, Service::Cloud);
        assert!(large > small * 4.0);
        assert_eq!(Service::from_id(Service::Web.id()), Some(Service::Web));
    }

    #[test]
    fn cancelling_costs_a_fee() {
        let mut board = HostingBoard::default();
        board.offers = vec![offer(1, 2, 4, 0.05)];
        let price = board.offers[0].price_per_h;
        board.accept(1, BIG).unwrap();
        let fee = board.cancel(1).unwrap();
        assert!((fee - price * CANCEL_FEE_HOURS).abs() < 0.01);
        assert!(board.cancel(1).is_none());
    }
}
