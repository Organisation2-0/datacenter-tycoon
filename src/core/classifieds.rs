//! Kleinanzeigen: Privatverkäufer bieten gebrauchte Hardware an (nur Tycoon-Modus).
//!
//! Angebote tauchen mit der Spielzeit auf und verschwinden nach einigen Spieltagen wieder.
//! Der Preis hängt vom Zustand ab: Gebrauchsspuren drücken ihn, Defektes (Bastlerware) kostet
//! nur Bruchteile des Neupreises. Gelegentlich ist auch Hardware der nächsthöheren Stufe dabei –
//! ein Weg, früher an bessere Teile zu kommen.

use super::catalog::{
    BOARD_FIRST, Category, DIMM_FIRST, DRIVE_FIRST, GPU_FIRST, ItemKind, PSU_FIRST, Spec, CPU_FIRST,
};
use super::session::{ItemInstance, SessionData};
use super::wear::Condition;

/// Mindest- und Höchstzahl gleichzeitiger Angebote.
const MIN_LISTINGS: usize = 5;
const MAX_LISTINGS: usize = 10;

pub(super) const SELLERS: [&str; 12] = [
    "Dirk_Hardware89",
    "Sabine K.",
    "ServerSchnaeppchen24",
    "IT-Haus Meier (Insolvenz)",
    "Basti_Zocker",
    "Elektro-Opa Heinz",
    "RZ-Auflösung Hannover",
    "Nina aus Leipzig",
    "Mining-Mike",
    "Uni-Bestand Nord",
    "Kellerfund_Thomas",
    "PC-Werkstatt Yilmaz",
];

pub(super) const BLURBS_GOOD: [&str; 5] = [
    "Gerade ausgebaut, lief einwandfrei bis zuletzt.",
    "Wegen Upgrade abzugeben. Nur Selbstabholung.",
    "Kaum benutzt, Privatverkauf, keine Garantie.",
    "Aus Firmenauflösung, getestet und für gut befunden.",
    "Lag nur im Schrank. Preis ist VB.",
];
pub(super) const BLURBS_WORN: [&str; 5] = [
    "Lief jahrelang 24/7, daher Gebrauchsspuren.",
    "Ehemals Mining-Betrieb – läuft aber noch.",
    "Staubig, aber funktioniert. Keine Rücknahme.",
    "Aus dem Serverraum, ungetestet verbaut gewesen.",
    "Optisch mies, technisch (angeblich) top.",
];
pub(super) const BLURBS_BUNDLE: [&str; 4] = [
    "Kompletter Server aus Firmenauflösung, lief bis zuletzt im Rack. Nur geschlossen abzugeben.",
    "Fertig bestückt, einschalten und loslegen. Privatverkauf, keine Garantie.",
    "Server-Komplettpaket: Board, CPU, RAM und Platten sind drin. Selbstabholung.",
    "Rechenzentrum verkleinert sich – Server steht komplett bereit.",
];
pub(super) const BLURBS_BROKEN: [&str; 4] = [
    "DEFEKT! Nur an Bastler, wird nicht mehr warm.",
    "Bastlerware – hat vor dem Ausfall noch geraucht.",
    "Läuft nicht mehr. Ausschlachten oder reparieren.",
    "Kein Test möglich, daher ohne Gewähr. Defekt?",
];

#[derive(Debug, Clone)]
pub struct Listing {
    pub item: ItemInstance,
    pub price: f64,
    pub seller: &'static str,
    pub blurb: &'static str,
    /// Spielzeit (Stunden), zu der die Anzeige eingestellt wurde.
    pub posted_at_h: f64,
    /// Spielzeit (Stunden), zu der das Angebot abläuft.
    pub expires_at_h: f64,
    /// Komplettserver: die übrigen Teile (Steckplatz im Gehäuse, Teil). `item` ist das Gehäuse.
    /// Bei einzelnen Teilen leer.
    pub bundle: Vec<(usize, ItemInstance)>,
}

impl Listing {
    pub fn is_bundle(&self) -> bool {
        !self.bundle.is_empty()
    }

    /// Überschrift der Anzeige.
    pub fn title(&self) -> String {
        if self.is_bundle() {
            format!("Komplettserver: {}", self.item.kind.name())
        } else {
            self.item.kind.name()
        }
    }

    /// Kurzbeschreibung der Ausstattung (bei Komplettservern: Kerne, RAM, Laufwerke …).
    pub fn summary(&self) -> String {
        if !self.is_bundle() {
            return self.item.kind.spec_line();
        }
        let (mut cpus, mut cores, mut ram, mut drives, mut tb, mut gpus) = (0, 0, 0, 0, 0.0_f32, 0);
        let mut board = String::new();
        for (_, part) in &self.bundle {
            match part.kind.spec() {
                Spec::Cpu(c) => {
                    cpus += 1;
                    cores += c.cores;
                }
                Spec::Ram(r) => ram += r.size_gb,
                Spec::Storage(s) => {
                    drives += 1;
                    tb += s.capacity_tb;
                }
                Spec::Gpu(_) => gpus += 1,
                Spec::Server(_) => board = part.kind.name(),
                _ => {}
            }
        }
        let cpu_name = self
            .bundle
            .iter()
            .find(|(_, p)| matches!(p.kind.spec(), Spec::Cpu(_)))
            .map(|(_, p)| p.kind.name())
            .unwrap_or_default();
        let mut text = format!(
            "{board} | {cpus}× {cpu_name} ({cores} Kerne) | {ram} GB RAM | {drives} Laufwerk(e), {tb:.1} TB"
        );
        if gpus > 0 {
            text.push_str(&format!(" | {gpus}× GPU"));
        }
        text
    }
}

#[derive(Debug, Clone, Default)]
pub struct Classifieds {
    pub listings: Vec<Listing>,
    pub(super) next_post_h: f64,
}

/// Gebrauchter Zustand eines Teils im Komplettserver (alle Teile haben dieselbe Vorgeschichte).
fn used_condition(data: &mut SessionData, dust: f32, wear: f32) -> Condition {
    let _ = data;
    Condition::used(dust, wear)
}

/// Komplettserver: Gehäuse mit passendem Mainboard, CPU(s), RAM, Laufwerken, Netzteil und
/// gelegentlich einer GPU. Alles ist miteinander kompatibel und gleich abgenutzt; im Paket ist
/// der Server etwas günstiger als die Einzelteile.
fn make_bundle_listing(data: &mut SessionData) -> Option<Listing> {
    let max_tier = data.max_tier.saturating_add(1);
    let kinds: Vec<ItemKind> = ItemKind::all().filter(|k| k.tier() <= max_tier).collect();
    let of = |category: Category| -> Vec<ItemKind> { kinds.iter().copied().filter(|k| k.category() == category).collect() };
    let (chassis_kinds, board_kinds, psu_kinds, gpu_kinds) =
        (of(Category::Chassis), of(Category::Server), of(Category::Psu), of(Category::Gpu));
    let storage_kinds: Vec<ItemKind> = kinds.iter().copied().filter(|k| matches!(k.spec(), Spec::Storage(_))).collect();
    if chassis_kinds.is_empty() || board_kinds.is_empty() || psu_kinds.is_empty() || storage_kinds.is_empty() {
        return None;
    }
    let chassis = *data.rng.pick(&chassis_kinds);
    let board = *data.rng.pick(&board_kinds);
    let board_spec = board.server()?;
    let cpu_kinds: Vec<ItemKind> = kinds
        .iter()
        .copied()
        .filter(|k| matches!(k.spec(), Spec::Cpu(c) if c.socket == board_spec.socket))
        .collect();
    let ram_kinds: Vec<ItemKind> = kinds
        .iter()
        .copied()
        .filter(|k| matches!(k.spec(), Spec::Ram(r) if r.ram_type == board_spec.ram_type))
        .collect();
    if cpu_kinds.is_empty() || ram_kinds.is_empty() {
        return None;
    }
    let cpu = *data.rng.pick(&cpu_kinds);
    let ram = *data.rng.pick(&ram_kinds);
    let drive = *data.rng.pick(&storage_kinds);
    let psu = *data.rng.pick(&psu_kinds);

    let rng = &mut data.rng;
    let cpu_count = 1 + (rng.range(0.0, board_spec.cpu_slots as f32) as usize).min(board_spec.cpu_slots - 1);
    let ram_count = ((board_spec.dimm_slots as f32 * rng.range(0.25, 1.0)) as usize).clamp(1, board_spec.dimm_slots);
    let drive_count = 1 + (rng.range(0.0, board_spec.drive_slots.min(4) as f32) as usize).min(board_spec.drive_slots.min(4) - 1);
    let with_gpu = board_spec.gpu_slots > 0 && !gpu_kinds.is_empty() && rng.chance(0.3);
    let gpu = with_gpu.then(|| *rng.pick(&gpu_kinds));
    let dust = rng.range(0.0, 0.7);
    let wear = (dust * 0.5 + rng.range(0.0, 0.4)).min(0.85);
    let blurb = *rng.pick(&BLURBS_BUNDLE);
    let seller = *rng.pick(&SELLERS);
    let lifetime_h = rng.range(96.0, 260.0) as f64;
    let posted_ago_h = rng.range(0.0, 30.0) as f64;
    let factor = ((0.85 - 0.5 * dust.max(wear)) * rng.range(0.85, 1.05)).clamp(0.3, 0.85);

    let mut parts: Vec<(usize, ItemKind)> = vec![(BOARD_FIRST, board), (PSU_FIRST, psu)];
    parts.extend((0..cpu_count).map(|i| (CPU_FIRST + i, cpu)));
    parts.extend((0..ram_count).map(|i| (DIMM_FIRST + i, ram)));
    parts.extend((0..drive_count).map(|i| (DRIVE_FIRST + i, drive)));
    if let Some(gpu) = gpu {
        parts.push((GPU_FIRST, gpu));
    }
    let new_total: f64 = chassis.price() + parts.iter().map(|(_, k)| k.price()).sum::<f64>();
    let price = (new_total * factor as f64 * 0.92).round().max(10.0);
    let condition = used_condition(data, dust, wear);
    let bundle = parts.into_iter().map(|(slot, kind)| (slot, data.new_item(kind, condition))).collect();
    Some(Listing {
        item: data.new_item(chassis, condition),
        price,
        seller,
        blurb,
        posted_at_h: (data.clock_hours - posted_ago_h).max(0.0),
        expires_at_h: data.clock_hours + lifetime_h,
        bundle,
    })
}

/// Erzeugt ein neues Angebot für den Spielstand (etwa jedes vierte ist ein Komplettserver).
fn make_any_listing(data: &mut SessionData) -> Listing {
    if data.rng.chance(0.25)
        && let Some(listing) = make_bundle_listing(data)
    {
        return listing;
    }
    make_listing(data)
}

/// Erzeugt ein neues Einzelteil-Angebot für den Spielstand.
fn make_listing(data: &mut SessionData) -> Listing {
    // Teile bis eine Stufe über dem Freischalt-Stand; Stufe 0 ist besonders häufig Ramsch.
    let max_tier = data.max_tier.saturating_add(1);
    let candidates: Vec<ItemKind> = ItemKind::all().filter(|k| k.tier() <= max_tier).collect();
    let kind = *data.rng.pick(&candidates);

    let rng = &mut data.rng;
    let (condition, blurb, factor) = if rng.chance(0.14) {
        let condition = Condition {
            dust: rng.range(0.3, 0.9),
            wear: rng.range(0.5, 1.0),
            broken: true,
        };
        (condition, *rng.pick(&BLURBS_BROKEN), rng.range(0.12, 0.30))
    } else {
        let dust = rng.range(0.0, 0.85);
        let wear = (dust * 0.5 + rng.range(0.0, 0.5)).min(0.9);
        let condition = Condition::used(dust, wear);
        let worst = dust.max(wear);
        let factor = ((0.85 - 0.55 * worst) * rng.range(0.85, 1.1)).clamp(0.2, 0.92);
        let blurb = if worst < 0.35 {
            *rng.pick(&BLURBS_GOOD)
        } else {
            *rng.pick(&BLURBS_WORN)
        };
        (condition, blurb, factor)
    };
    let seller = *rng.pick(&SELLERS);
    let lifetime_h = rng.range(72.0, 240.0) as f64;
    let posted_ago_h = rng.range(0.0, 30.0) as f64;
    let price = (kind.price() * factor as f64).round().max(3.0);

    Listing {
        item: data.new_item(kind, condition),
        price,
        seller,
        blurb,
        // Anzeigen sind nicht alle brandneu: bis zu einem Tag alt.
        posted_at_h: (data.clock_hours - posted_ago_h).max(0.0),
        expires_at_h: data.clock_hours + lifetime_h,
        bundle: Vec::new(),
    }
}

/// Lässt Angebote ablaufen und neue erscheinen. Gibt `true` zurück, wenn sich die Liste änderte.
pub fn update(data: &mut SessionData) -> bool {
    let now = data.clock_hours;
    let before = data.classifieds.listings.len();
    data.classifieds.listings.retain(|l| l.expires_at_h > now);
    let mut changed = data.classifieds.listings.len() != before;

    while data.classifieds.listings.len() < MIN_LISTINGS {
        let listing = make_any_listing(data);
        data.classifieds.listings.push(listing);
        changed = true;
    }
    if now >= data.classifieds.next_post_h {
        if data.classifieds.listings.len() < MAX_LISTINGS {
            let listing = make_any_listing(data);
            data.classifieds.listings.push(listing);
            changed = true;
        }
        data.classifieds.next_post_h = now + data.rng.range(8.0, 30.0) as f64;
    }
    changed
}

/// Kauft das Angebot mit der Teile-ID `uid`: Geld ab, Teil (bei Komplettservern alle Teile) ins
/// Inventar. Gibt das Hauptteil (Gehäuse) und die Zahl der zusätzlichen Teile zurück.
pub fn buy(data: &mut SessionData, uid: u64) -> Result<(ItemInstance, usize), String> {
    let Some(index) = data.classifieds.listings.iter().position(|l| l.item.uid == uid) else {
        return Err("Das Angebot ist leider schon weg.".into());
    };
    let price = data.classifieds.listings[index].price;
    if !data.wallet.try_spend(price) {
        return Err("Nicht genug Geld!".into());
    }
    let listing = data.classifieds.listings.remove(index);
    data.inventory.push(listing.item);
    let extra = listing.bundle.len();
    data.inventory.extend(listing.bundle.into_iter().map(|(_, part)| part));
    Ok((listing.item, extra))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listings_fill_and_are_cheaper_than_new() {
        let mut data = SessionData::new_tycoon();
        assert!(update(&mut data));
        assert!(data.classifieds.listings.len() >= MIN_LISTINGS);
        for l in data.classifieds.listings.iter().filter(|l| !l.is_bundle()) {
            assert!(l.price < l.item.kind.price().max(4.0), "{}", l.item.kind.name());
        }
    }

    #[test]
    fn listings_expire_and_refill() {
        let mut data = SessionData::new_tycoon();
        update(&mut data);
        data.clock_hours += 1_000.0;
        assert!(update(&mut data));
        assert!(data.classifieds.listings.iter().all(|l| l.expires_at_h > data.clock_hours));
        assert!(data.classifieds.listings.len() >= MIN_LISTINGS);
    }

    #[test]
    fn buying_moves_item_to_inventory() {
        let mut data = SessionData::new_tycoon();
        update(&mut data);
        let (uid, price) = {
            let l = &data.classifieds.listings[0];
            (l.item.uid, l.price)
        };
        let money_before = data.wallet.display();
        let result = buy(&mut data, uid);
        if price <= 750.0 {
            assert!(result.is_ok());
            assert!(data.inventory.iter().any(|i| i.uid == uid));
            assert_ne!(money_before, data.wallet.display());
        } else {
            assert!(result.is_err());
        }
        assert!(buy(&mut data, uid).is_err(), "Angebot ist nur einmal kaufbar");
    }

    #[test]
    fn bundles_are_compatible_cheaper_than_parts_and_arrive_complete() {
        use super::super::catalog::check_slot_compat;
        let mut data = SessionData::new_tycoon();
        data.max_tier = 4;
        data.wallet.earn(1_000_000.0);
        let mut found = 0;
        for _ in 0..300 {
            let Some(listing) = make_bundle_listing(&mut data) else { continue };
            found += 1;
            let board = listing.bundle.iter().find(|(slot, _)| *slot == BOARD_FIRST).map(|(_, p)| p.kind);
            assert!(board.is_some());
            for (slot, part) in &listing.bundle {
                check_slot_compat(board, *slot, part.kind)
                    .unwrap_or_else(|e| panic!("{} in Slot {slot}: {e}", part.kind.name()));
            }
            let parts_new: f64 = listing.item.kind.price() + listing.bundle.iter().map(|(_, p)| p.kind.price()).sum::<f64>();
            assert!(listing.price < parts_new, "Paket {} < Einzelteile {parts_new}", listing.price);
            assert!(listing.summary().contains("Kerne"));
            data.classifieds.listings.push(listing);
        }
        assert!(found > 100, "Komplettserver entstehen");
        let (uid, count) = {
            let l = data.classifieds.listings.iter().find(|l| l.is_bundle()).unwrap();
            (l.item.uid, l.bundle.len())
        };
        let before = data.inventory.len();
        let (_, extra) = buy(&mut data, uid).unwrap();
        assert_eq!(extra, count);
        assert_eq!(data.inventory.len(), before + 1 + count);
    }
}
