//! Spielstand-Format auf der Festplatte (JSON), das **Updates überlebt**.
//!
//! Regeln, damit alte Spielstände mit neuen Versionen weiter funktionieren:
//! * Das Dateiformat hat eine Versionsnummer ([`SAVE_VERSION`]). Beim Laden wird der JSON-Baum
//!   Schritt für Schritt per [`migrate`] auf die aktuelle Version gehoben, *bevor* er in Rust-
//!   Typen gelesen wird. Wer das Format ändert, erhöht die Version und ergänzt einen Schritt.
//! * Hardware wird über ihre **stabile Katalog-ID** (Text) gespeichert, nie über den Index im
//!   Katalog – der ändert sich, sobald Modelle hinzukommen.
//! * Neue Felder bekommen `#[serde(default)]`; unbekannte Felder werden ignoriert.
//! * Stellplätze und Tische werden aus der aktuellen Raum-Vorlage gebaut; gespeicherte Racks
//!   finden ihren Platz über die Position. Ist ein Platz (oder ein Modell) verschwunden, wandert
//!   das Teil ins Inventar bzw. wird verworfen – der Spielstand lädt trotzdem.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::catalog::ItemKind;
use super::classifieds::{self, Classifieds, Listing};
use super::economy::Wallet;
use super::hosting::{Capacity, HostingBoard, Offer, Rental, Service};
use super::jobs::{self, Job, JobBoard};
use super::rng::Rng;
use super::session::{
    CableLink, Environment, FloorSpot, Installed, ItemInstance, OutageState, PlacedRack,
    SessionData,
};
use super::wear::Condition;

/// Aktuelle Version des Dateiformats.
pub const SAVE_VERSION: u32 = 1;

// ---------------------------------------------------------------------------------------------
// Datenmodell (nur für die Datei)
// ---------------------------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct SaveFile {
    pub version: u32,
    /// Spielversion, die gespeichert hat (nur zur Info).
    #[serde(default)]
    pub game_version: String,
    /// Zeitpunkt des Speicherns (Sekunden seit 1970).
    #[serde(default)]
    pub saved_at: u64,
    pub data: SaveData,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct SaveData {
    pub environment: String,
    pub balance: f64,
    pub unlimited: bool,
    pub inventory: Vec<ItemDto>,
    pub racks: Vec<RackDto>,
    pub tables: Vec<TableDto>,
    pub max_tier: u8,
    pub stress_test: bool,
    pub camera_pos: [f32; 3],
    pub camera_rot: [f32; 4],
    pub cables: Vec<(u64, u64)>,
    pub jobs: JobsDto,
    pub clock_hours: f64,
    pub total_earned: f64,
    pub total_power_cost: f64,
    pub failures_enabled: bool,
    pub outage_next_in_s: f32,
    pub outage_remaining_s: f32,
    pub rng_state: u64,
    pub next_uid: u64,
    pub classifieds: ClassifiedsDto,
    /// Vermietung (fehlt in älteren Spielständen).
    pub hosting: HostingDto,
    /// Gekaufte Upgrades (Rang je Reihe; fehlt in älteren Spielständen).
    pub upgrades: Vec<u8>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct OfferDto {
    pub id: u32,
    pub service: String,
    pub customer: String,
    pub cores: u32,
    pub ram_gb: u32,
    pub storage_tb: f32,
    pub price_per_h: f64,
    pub term_h: f32,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct RentalDto {
    pub offer: OfferDto,
    pub elapsed_h: f32,
    pub down_h: f32,
    pub earned: f64,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct HostingDto {
    pub offers: Vec<OfferDto>,
    pub active: Vec<RentalDto>,
    pub completed: u32,
    pub cancelled: u32,
    pub next_refresh_s: f32,
    pub next_id: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct ItemDto {
    pub uid: u64,
    pub id: String,
    pub dust: f32,
    pub wear: f32,
    pub broken: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct InstalledDto {
    pub item: ItemDto,
    pub slots: Vec<Option<ItemDto>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct RackDto {
    /// Stellplatz-Position (zum Wiederfinden in der aktuellen Raum-Vorlage).
    pub pos: [f32; 3],
    pub rack: ItemDto,
    pub bays: Vec<Option<InstalledDto>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct TableDto {
    pub pos: [f32; 3],
    pub installed: Option<InstalledDto>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct JobDto {
    pub id: u32,
    pub title: String,
    pub client: String,
    pub tflops: f32,
    pub duration_s: f32,
    pub deadline_s: f32,
    pub reward: f64,
    pub progress_s: f32,
    pub elapsed_s: f32,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct JobsDto {
    pub offers: Vec<JobDto>,
    pub active: Vec<JobDto>,
    pub completed: u32,
    pub failed: u32,
    pub next_refresh_s: f32,
    pub next_id: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct ListingDto {
    pub item: ItemDto,
    pub price: f64,
    pub seller: String,
    pub blurb: String,
    pub posted_at_h: f64,
    pub expires_at_h: f64,
    /// Komplettserver: übrige Teile mit Steckplatz (fehlt in älteren Spielständen).
    pub bundle: Vec<(usize, ItemDto)>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct ClassifiedsDto {
    pub listings: Vec<ListingDto>,
    pub next_post_h: f64,
}

// ---------------------------------------------------------------------------------------------
// Spielstand → Datei
// ---------------------------------------------------------------------------------------------

fn item_dto(item: &ItemInstance) -> ItemDto {
    ItemDto {
        uid: item.uid,
        id: item.kind.id().to_string(),
        dust: item.condition.dust,
        wear: item.condition.wear,
        broken: item.condition.broken,
    }
}

fn installed_dto(installed: &Installed) -> InstalledDto {
    InstalledDto {
        item: item_dto(&installed.item),
        slots: installed.slots.iter().map(|s| s.as_ref().map(item_dto)).collect(),
    }
}

fn job_dto(job: &Job) -> JobDto {
    JobDto {
        id: job.id,
        title: job.title.to_string(),
        client: job.client.to_string(),
        tflops: job.tflops,
        duration_s: job.duration_s,
        deadline_s: job.deadline_s,
        reward: job.reward,
        progress_s: job.progress_s,
        elapsed_s: job.elapsed_s,
    }
}

/// Wandelt einen Spielstand in das Dateiformat um.
pub fn to_save_file(data: &SessionData, saved_at: u64) -> SaveFile {
    let racks = data
        .racks
        .iter()
        .zip(&data.spots)
        .filter_map(|(rack, spot)| {
            let rack = rack.as_ref()?;
            Some(RackDto {
                pos: spot.position.to_array(),
                rack: item_dto(&rack.rack),
                bays: rack.bays.iter().map(|b| b.as_ref().map(installed_dto)).collect(),
            })
        })
        .collect();
    let tables = data
        .tables
        .iter()
        .zip(&data.benches)
        .map(|(installed, bench)| TableDto {
            pos: bench.position.to_array(),
            installed: installed.as_ref().map(installed_dto),
        })
        .collect();
    let jobs = &data.jobs;
    SaveFile {
        version: SAVE_VERSION,
        game_version: env!("CARGO_PKG_VERSION").to_string(),
        saved_at,
        data: SaveData {
            environment: data.environment.id().to_string(),
            balance: data.wallet.balance(),
            unlimited: data.wallet.is_unlimited(),
            inventory: data.inventory.iter().map(item_dto).collect(),
            racks,
            tables,
            max_tier: data.max_tier,
            stress_test: data.stress_test,
            camera_pos: data.camera.translation.to_array(),
            camera_rot: data.camera.rotation.to_array(),
            cables: data.cables.iter().map(|c| (c.psu, c.device)).collect(),
            jobs: JobsDto {
                offers: jobs.offers.iter().map(job_dto).collect(),
                active: jobs.active.iter().map(job_dto).collect(),
                completed: jobs.completed,
                failed: jobs.failed,
                next_refresh_s: jobs.next_refresh_s,
                next_id: jobs.next_id,
            },
            clock_hours: data.clock_hours,
            total_earned: data.total_earned,
            total_power_cost: data.total_power_cost,
            failures_enabled: data.failures_enabled,
            outage_next_in_s: data.outage.next_in_s,
            outage_remaining_s: data.outage.remaining_s,
            rng_state: data.rng.state(),
            next_uid: data.next_uid(),
            hosting: HostingDto {
                offers: data.hosting.offers.iter().map(offer_dto).collect(),
                active: data
                    .hosting
                    .active
                    .iter()
                    .map(|r| RentalDto {
                        offer: offer_dto(&r.offer),
                        elapsed_h: r.elapsed_h,
                        down_h: r.down_h,
                        earned: r.earned,
                    })
                    .collect(),
                completed: data.hosting.completed,
                cancelled: data.hosting.cancelled,
                next_refresh_s: data.hosting.next_refresh_s,
                next_id: data.hosting.next_id,
            },
            classifieds: ClassifiedsDto {
                listings: data
                    .classifieds
                    .listings
                    .iter()
                    .map(|l| ListingDto {
                        item: item_dto(&l.item),
                        price: l.price,
                        seller: l.seller.to_string(),
                        blurb: l.blurb.to_string(),
                        posted_at_h: l.posted_at_h,
                        expires_at_h: l.expires_at_h,
                        bundle: l.bundle.iter().map(|(slot, part)| (*slot, item_dto(part))).collect(),
                    })
                    .collect(),
                next_post_h: data.classifieds.next_post_h,
            },
            upgrades: data.upgrades.to_vec(),
        },
    }
}

// ---------------------------------------------------------------------------------------------
// Datei → Spielstand
// ---------------------------------------------------------------------------------------------

/// Ergebnis des Ladens: der Spielstand plus Hinweise, was nicht übernommen werden konnte.
pub struct Loaded {
    pub data: SessionData,
    pub warnings: Vec<String>,
}

fn item_from(dto: &ItemDto, warnings: &mut Vec<String>) -> Option<ItemInstance> {
    let Some(kind) = ItemKind::try_by_id(&dto.id) else {
        warnings.push(format!("Unbekanntes Teil „{}“ wurde übersprungen.", dto.id));
        return None;
    };
    Some(ItemInstance {
        uid: dto.uid,
        kind,
        condition: Condition {
            dust: dto.dust.clamp(0.0, 1.0),
            wear: dto.wear.clamp(0.0, 1.0),
            broken: dto.broken,
        },
    })
}

/// Baut ein Gehäuse samt Inhalt; unbekannte Teile fallen heraus, der Rest bleibt erhalten.
fn installed_from(dto: &InstalledDto, warnings: &mut Vec<String>) -> Option<Installed> {
    let item = item_from(&dto.item, warnings)?;
    let slots = dto
        .slots
        .iter()
        .map(|s| s.as_ref().and_then(|s| item_from(s, warnings)))
        .collect();
    Some(Installed::with_slots(item, slots))
}

/// Alle Teile eines Gehäuses (inkl. Inhalt) – für den Rückweg ins Inventar.
fn flatten(installed: Installed) -> Vec<ItemInstance> {
    std::iter::once(installed.item)
        .chain(installed.slots.into_iter().flatten())
        .collect()
}

fn nearest(spots: &[FloorSpot], pos: Vec3) -> Option<usize> {
    spots
        .iter()
        .enumerate()
        .map(|(i, s)| (i, s.position.distance(pos)))
        .filter(|(_, d)| *d < 0.15)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

fn offer_dto(o: &Offer) -> OfferDto {
    OfferDto {
        id: o.id,
        service: o.service.id().to_string(),
        customer: o.customer.clone(),
        cores: o.need.cores,
        ram_gb: o.need.ram_gb,
        storage_tb: o.need.storage_tb,
        price_per_h: o.price_per_h,
        term_h: o.term_h,
    }
}

fn offer_from(dto: &OfferDto) -> Option<Offer> {
    Some(Offer {
        id: dto.id,
        service: Service::from_id(&dto.service)?,
        customer: dto.customer.clone(),
        need: Capacity { cores: dto.cores, ram_gb: dto.ram_gb, storage_tb: dto.storage_tb },
        price_per_h: dto.price_per_h,
        term_h: dto.term_h,
    })
}

fn job_from(dto: &JobDto) -> Option<Job> {
    // Texte stammen aus festen Listen; ein Auftrag mit nicht mehr existierendem Text entfällt.
    let title = jobs::TITLES.iter().find(|t| **t == dto.title)?;
    let client = jobs::CLIENTS.iter().find(|c| **c == dto.client)?;
    Some(Job {
        id: dto.id,
        title,
        client,
        tflops: dto.tflops,
        duration_s: dto.duration_s.max(1.0),
        deadline_s: dto.deadline_s,
        reward: dto.reward,
        progress_s: dto.progress_s,
        elapsed_s: dto.elapsed_s,
        assigned_tflops: 0.0,
    })
}

/// Setzt einen Spielstand aus der Datei zusammen.
pub fn from_save_file(file: SaveFile) -> Result<Loaded, String> {
    let d = file.data;
    let mut warnings = Vec::new();

    let env = Environment::from_id(&d.environment)
        .ok_or_else(|| format!("Unbekannter Raum „{}“.", d.environment))?;
    let mut data = if env == Environment::Hall && d.unlimited {
        SessionData::new_free_build()
    } else {
        // Tycoon: Vorlage des Kellers, dann in den gespeicherten Raum umgezogen.
        let mut data = SessionData::new_tycoon();
        data.move_to(env);
        data
    };
    // Vorlage leeren – alles Bewegliche kommt aus der Datei.
    data.racks = vec![None; data.spots.len()];
    data.tables = vec![None; data.benches.len()];
    data.inventory.clear();
    data.cables.clear();

    data.wallet = if d.unlimited {
        Wallet::unlimited()
    } else {
        Wallet::limited(d.balance)
    };
    for dto in &d.inventory {
        if let Some(item) = item_from(dto, &mut warnings) {
            data.inventory.push(item);
        }
    }

    for dto in &d.racks {
        let Some(rack_item) = item_from(&dto.rack, &mut warnings) else {
            continue;
        };
        let mut placed = PlacedRack::new(rack_item);
        let mut leftovers = Vec::new();
        for (bay, slot) in dto.bays.iter().enumerate() {
            let Some(installed) = slot.as_ref().and_then(|s| installed_from(s, &mut warnings)) else {
                continue;
            };
            if bay < placed.bays.len() {
                placed.bays[bay] = Some(installed);
            } else {
                leftovers.extend(flatten(installed));
            }
        }
        match nearest(&data.spots, Vec3::from(dto.pos)).filter(|&i| data.racks[i].is_none()) {
            Some(index) => data.racks[index] = Some(placed),
            None => {
                warnings.push("Ein Rack fand keinen Stellplatz mehr; Teile liegen im Inventar.".into());
                leftovers.push(placed.rack);
                for installed in placed.bays.into_iter().flatten() {
                    leftovers.extend(flatten(installed));
                }
            }
        }
        data.inventory.extend(leftovers);
    }
    for dto in &d.tables {
        let Some(installed) = dto.installed.as_ref().and_then(|i| installed_from(i, &mut warnings))
        else {
            continue;
        };
        match nearest(&data.benches, Vec3::from(dto.pos)).filter(|&i| data.tables[i].is_none()) {
            Some(index) => data.tables[index] = Some(installed),
            None => data.inventory.extend(flatten(installed)),
        }
    }

    data.max_tier = d.max_tier.max(1);
    data.stress_test = d.stress_test;
    data.camera = Transform {
        translation: Vec3::from(d.camera_pos),
        rotation: Quat::from_array(d.camera_rot).normalize(),
        ..default()
    };
    // Kabel nur behalten, wenn beide Enden noch existieren.
    let exists = |uid: u64| {
        let in_installed = |i: &Installed| {
            i.item.uid == uid || i.slots.iter().flatten().any(|p| p.uid == uid)
        };
        data.racks
            .iter()
            .flatten()
            .any(|r| r.bays.iter().flatten().any(in_installed))
            || data.tables.iter().flatten().any(in_installed)
    };
    data.cables = d
        .cables
        .iter()
        .filter(|(psu, device)| exists(*psu) && exists(*device))
        .map(|&(psu, device)| CableLink { psu, device })
        .collect();

    data.jobs = JobBoard {
        offers: d.jobs.offers.iter().filter_map(job_from).collect(),
        active: d.jobs.active.iter().filter_map(job_from).collect(),
        completed: d.jobs.completed,
        failed: d.jobs.failed,
        next_refresh_s: d.jobs.next_refresh_s,
        next_id: d.jobs.next_id.max(1),
    };
    data.hosting = HostingBoard {
        offers: d.hosting.offers.iter().filter_map(offer_from).collect(),
        active: d
            .hosting
            .active
            .iter()
            .filter_map(|r| {
                Some(Rental {
                    offer: offer_from(&r.offer)?,
                    elapsed_h: r.elapsed_h,
                    down_h: r.down_h,
                    earned: r.earned,
                    served: true,
                })
            })
            .collect(),
        completed: d.hosting.completed,
        cancelled: d.hosting.cancelled,
        next_refresh_s: d.hosting.next_refresh_s,
        next_id: d.hosting.next_id.max(1),
    };
    data.clock_hours = d.clock_hours;
    data.total_earned = d.total_earned;
    data.announced_level = super::progress::level_for_earnings(d.total_earned);
    data.upgrades = super::progress::Upgrades::from_slice(&d.upgrades);
    data.total_power_cost = d.total_power_cost;
    data.failures_enabled = d.failures_enabled;
    data.outage = OutageState {
        next_in_s: d.outage_next_in_s,
        remaining_s: d.outage_remaining_s,
    };
    data.rng = Rng::new(d.rng_state);

    let mut listings = Vec::new();
    for l in &d.classifieds.listings {
        let seller = classifieds::SELLERS.iter().find(|s| **s == l.seller);
        let blurb = classifieds::BLURBS_GOOD
            .iter()
            .chain(&classifieds::BLURBS_WORN)
            .chain(&classifieds::BLURBS_BROKEN)
            .chain(&classifieds::BLURBS_BUNDLE)
            .find(|b| **b == l.blurb);
        if let (Some(item), Some(seller), Some(blurb)) =
            (item_from(&l.item, &mut warnings), seller, blurb)
        {
            listings.push(Listing {
                item,
                price: l.price,
                seller,
                blurb,
                // Ältere Spielstände kennen das Feld nicht (0) → „vor ein paar Tagen“.
                posted_at_h: if l.posted_at_h > 0.0 { l.posted_at_h } else { (l.expires_at_h - 120.0).max(0.0) },
                expires_at_h: l.expires_at_h,
                bundle: l
                    .bundle
                    .iter()
                    .filter_map(|(slot, part)| item_from(part, &mut warnings).map(|p| (*slot, p)))
                    .collect(),
            });
        }
    }
    data.classifieds = Classifieds {
        listings,
        next_post_h: d.classifieds.next_post_h,
    };

    // Neue IDs dürfen nie mit vorhandenen kollidieren – auch wenn die Datei Teile verwarf.
    let max_uid = max_uid(&data);
    data.set_next_uid(d.next_uid.max(max_uid));
    Ok(Loaded { data, warnings })
}

fn max_uid(data: &SessionData) -> u64 {
    let mut max = 0;
    let mut take = |i: &ItemInstance| max = max.max(i.uid);
    data.inventory.iter().for_each(&mut take);
    for installed in data
        .racks
        .iter()
        .flatten()
        .flat_map(|r| r.bays.iter().flatten())
        .chain(data.tables.iter().flatten())
    {
        take(&installed.item);
        installed.slots.iter().flatten().for_each(&mut take);
    }
    for rack in data.racks.iter().flatten() {
        take(&rack.rack);
    }
    for listing in &data.classifieds.listings {
        take(&listing.item);
        listing.bundle.iter().for_each(|(_, part)| take(part));
    }
    max
}

// ---------------------------------------------------------------------------------------------
// Text ↔ Datei, Migration
// ---------------------------------------------------------------------------------------------

/// Hebt den JSON-Baum eines älteren Spielstands auf [`SAVE_VERSION`].
///
/// Für jede Formatänderung kommt hier ein Schritt `n → n + 1` dazu, zum Beispiel:
/// `if version == 1 { /* Felder umbenennen */ version = 2; }`
pub fn migrate(mut value: Value) -> Result<Value, String> {
    let mut version = value
        .get("version")
        .and_then(Value::as_u64)
        .ok_or("Spielstand ohne Versionsnummer")? as u32;
    if version > SAVE_VERSION {
        return Err(format!(
            "Der Spielstand stammt aus einer neueren Spielversion (Format {version}, bekannt: {SAVE_VERSION})."
        ));
    }
    while version < SAVE_VERSION {
        // Noch keine Migrationen: Version 1 ist das erste Format.
        version += 1;
    }
    value["version"] = Value::from(SAVE_VERSION);
    Ok(value)
}

pub fn to_json(data: &SessionData, saved_at: u64) -> String {
    serde_json::to_string(&to_save_file(data, saved_at)).expect("Spielstand serialisierbar")
}

pub fn from_json(text: &str) -> Result<(Loaded, u64), String> {
    let value: Value = serde_json::from_str(text).map_err(|e| format!("Kein gültiges JSON: {e}"))?;
    let value = migrate(value)?;
    let file: SaveFile = serde_json::from_value(value).map_err(|e| format!("Format: {e}"))?;
    let saved_at = file.saved_at;
    Ok((from_save_file(file)?, saved_at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::building::sandbox::fill_hall;

    fn roundtrip(data: &SessionData) -> SessionData {
        let json = to_json(data, 42);
        let (loaded, saved_at) = from_json(&json).expect("lädt");
        assert_eq!(saved_at, 42);
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        loaded.data
    }

    fn count_parts(data: &SessionData) -> usize {
        let installed = |i: &Installed| 1 + i.slots.iter().flatten().count();
        data.racks
            .iter()
            .flatten()
            .map(|r| 1 + r.bays.iter().flatten().map(installed).sum::<usize>())
            .sum::<usize>()
            + data.tables.iter().flatten().map(installed).sum::<usize>()
            + data.inventory.len()
    }

    #[test]
    fn tycoon_roundtrip_keeps_everything() {
        let mut data = SessionData::new_tycoon();
        classifieds::update(&mut data);
        data.wallet.charge(123.45);
        data.clock_hours = 77.5;
        data.max_tier = 2;
        let back = roundtrip(&data);
        assert_eq!(back.wallet.display(), data.wallet.display());
        assert_eq!(back.clock_hours, data.clock_hours);
        assert_eq!(back.max_tier, 2);
        assert_eq!(count_parts(&back), count_parts(&data));
        assert_eq!(back.cables.len(), data.cables.len());
        assert_eq!(back.classifieds.listings.len(), data.classifieds.listings.len());
        assert_eq!(back.rng.state(), data.rng.state());
    }

    #[test]
    fn moved_tycoon_roundtrip_keeps_room_and_racks() {
        for env in [Environment::ServerRoom, Environment::Warehouse, Environment::Hall] {
            let mut data = SessionData::new_tycoon();
            data.move_to(env);
            let back = roundtrip(&data);
            assert_eq!(back.environment, env);
            assert_eq!(back.spots.len(), data.spots.len());
            assert!(!back.wallet.is_unlimited());
            assert_eq!(count_parts(&back), count_parts(&data));
            assert!(back.racks[1].is_some());
        }
    }

    #[test]
    fn free_build_roundtrip_with_full_hall() {
        let mut data = SessionData::new_free_build();
        fill_hall(&mut data);
        let back = roundtrip(&data);
        assert!(back.wallet.is_unlimited());
        assert_eq!(count_parts(&back), count_parts(&data));
        assert_eq!(back.cables.len(), data.cables.len());
    }

    #[test]
    fn new_ids_never_collide_after_load() {
        let mut data = SessionData::new_tycoon();
        let back = &mut roundtrip(&data);
        let a = back.new_item(ItemKind::by_id("gpu_970"), Condition::NEW);
        let b = data.new_item(ItemKind::by_id("gpu_970"), Condition::NEW);
        assert_eq!(a.uid, b.uid, "Zähler läuft nach dem Laden gleich weiter");
        assert!(back.inventory.iter().all(|i| i.uid != a.uid));
    }

    #[test]
    fn unknown_items_are_skipped_not_fatal() {
        let data = SessionData::new_tycoon();
        let mut file = to_save_file(&data, 0);
        file.data.inventory.push(ItemDto {
            uid: 9_999,
            id: "gpu_gibt_es_nicht".into(),
            ..default()
        });
        let loaded = from_save_file(file).expect("lädt trotzdem");
        assert!(loaded.warnings.iter().any(|w| w.contains("gpu_gibt_es_nicht")));
    }

    #[test]
    fn missing_fields_use_defaults_and_newer_format_is_rejected() {
        // Minimaler Spielstand einer "alten" Version: fehlende Felder → Standardwerte.
        let minimal = r#"{"version":1,"data":{"environment":"basement","balance":10.0}}"#;
        let (loaded, _) = from_json(minimal).expect("lädt");
        assert_eq!(loaded.data.wallet.balance(), 10.0);
        assert!(loaded.data.inventory.is_empty());

        let future = format!(r#"{{"version":{},"data":{{}}}}"#, SAVE_VERSION + 1);
        assert!(from_json(&future).is_err());
        assert!(from_json("kaputt").is_err());
    }

    #[test]
    fn rack_without_matching_spot_goes_to_inventory() {
        let mut data = SessionData::new_tycoon();
        let mut file = to_save_file(&data, 0);
        for rack in &mut file.data.racks {
            rack.pos = [99.0, 0.0, 99.0];
        }
        let before = count_parts(&data);
        data.racks.iter_mut().for_each(|r| *r = None);
        let loaded = from_save_file(file).expect("lädt");
        assert!(loaded.data.racks.iter().all(Option::is_none));
        assert_eq!(count_parts(&loaded.data), before);
        assert!(!loaded.warnings.is_empty());
    }

    #[test]
    fn hosting_contracts_and_bundle_listings_survive_a_roundtrip() {
        use super::super::hosting::Capacity;
        let mut data = SessionData::new_tycoon();
        data.max_tier = 4;
        let cap = Capacity { cores: 64, ram_gb: 256, storage_tb: 50.0 };
        data.hosting.refresh_offers(&mut data.rng, cap, 0.0);
        let id = data.hosting.offers[0].id;
        data.hosting.accept(id, cap).unwrap();
        data.hosting.advance(cap, true, 5.0);
        for _ in 0..400 {
            data.clock_hours += 300.0;
            classifieds::update(&mut data);
            if data.classifieds.listings.iter().any(|l| l.is_bundle()) {
                break;
            }
        }
        assert!(data.classifieds.listings.iter().any(|l| l.is_bundle()), "Komplettserver entstanden");
        let back = roundtrip(&data);
        assert_eq!(back.hosting.active.len(), 1);
        assert_eq!(back.hosting.active[0].offer, data.hosting.active[0].offer);
        assert!((back.hosting.active[0].earned - data.hosting.active[0].earned).abs() < 1e-9);
        assert_eq!(back.hosting.offers, data.hosting.offers);
        let bundles = |d: &SessionData| -> Vec<(u64, usize)> {
            d.classifieds.listings.iter().filter(|l| l.is_bundle()).map(|l| (l.item.uid, l.bundle.len())).collect()
        };
        assert_eq!(bundles(&back), bundles(&data));
        // Ältere Spielstände ohne Vermietung laden weiterhin.
        let mut value: serde_json::Value = serde_json::from_str(&to_json(&data, 1)).unwrap();
        value["data"].as_object_mut().unwrap().remove("hosting");
        let (old, _) = from_json(&value.to_string()).unwrap();
        assert!(old.data.hosting.active.is_empty());
    }
}
