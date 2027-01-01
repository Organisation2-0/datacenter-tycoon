//! Sandbox-Werkzeuge (nur Free-Build): **F5** füllt die ganze Halle mit voll bestückten und
//! verkabelten Racks – ein Großtest für Performance und Stromnetz.
//!
//! Der Spielstand wird verändert und die Welt anschließend neu aufgebaut (Wechsel
//! Free-Build → Hauptmenü → Free-Build innerhalb von zwei Frames).

use bevy::prelude::*;

use crate::AppState;
use crate::core::catalog::{
    BOARD_FIRST, CPU_FIRST, DIMM_FIRST, DRIVE_FIRST, GPU_FIRST, ItemKind, PSU_FIRST,
    SERVER_CPU_SLOTS, SERVER_DIMM_SLOTS, SERVER_DRIVE_SLOTS,
};
use crate::core::session::{ActiveSession, CableLink, Installed, PlacedRack, SessionData};
use crate::core::wear::Condition;
use crate::ui::hud::Toasts;

pub struct SandboxPlugin;

impl Plugin for SandboxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ReenterFreeBuild>()
            .init_resource::<ReenterTycoon>()
            .add_systems(
                Update,
                fill_hall_on_key.run_if(in_state(AppState::FreeBuildMode)),
            )
            .add_systems(
                Update,
                finish_reenter.run_if(in_state(AppState::MainMenu)),
            );
    }
}

#[derive(Resource, Default)]
pub struct ReenterFreeBuild(pub bool);

/// Nach einem Umzug im Tycoon-Modus: kurz ins Menü und wieder zurück, damit die Welt (neuer Raum)
/// aus dem Spielstand neu aufgebaut wird.
#[derive(Resource, Default)]
pub struct ReenterTycoon(pub bool);

fn fill_hall_on_key(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    mut session: ActiveSession,
    mut next: ResMut<NextState<AppState>>,
    mut reenter: ResMut<ReenterFreeBuild>,
    mut toasts: ResMut<Toasts>,
) {
    if !binds.just_pressed(&keys, crate::controls::Bind::Fill) {
        return;
    }
    let Some(data) = session.get_mut() else { return };
    let (racks, devices) = fill_hall(data);
    toasts.push(format!("Halle gefüllt: {racks} neue Racks, {devices} Geräte."));
    reenter.0 = true;
    next.set(AppState::MainMenu);
}

fn finish_reenter(
    mut reenter: ResMut<ReenterFreeBuild>,
    mut reenter_tycoon: ResMut<ReenterTycoon>,
    mut next: ResMut<NextState<AppState>>,
) {
    if reenter.0 {
        reenter.0 = false;
        next.set(AppState::FreeBuildMode);
    }
    if reenter_tycoon.0 {
        reenter_tycoon.0 = false;
        next.set(AppState::TycoonMode);
    }
}

/// Baut ein komplettes GPU-Server-Gehäuse (Mainboard, 2 CPUs, 8 RAM, 4 NVMe, 2 Netzteile,
/// 3 GPUs) samt Verkabelung: Netzteil A versorgt Gehäuse + GPU 1, Netzteil B die GPUs 2 und 3.
pub fn build_gpu_server(data: &mut SessionData) -> Installed {
    let id = ItemKind::by_id;
    let new = Condition::NEW;
    let mut server = Installed::new(data.new_item(id("chassis_sm_836_gpu"), new));
    server.slots[BOARD_FIRST] = Some(data.new_item(id("mb_h12dsi"), new));
    for i in 0..SERVER_CPU_SLOTS {
        server.slots[CPU_FIRST + i] = Some(data.new_item(id("cpu_epyc_7763"), new));
    }
    for i in 0..SERVER_DIMM_SLOTS {
        server.slots[DIMM_FIRST + i] = Some(data.new_item(id("ram_ddr4_64"), new));
    }
    for i in 0..SERVER_DRIVE_SLOTS {
        server.slots[DRIVE_FIRST + i] = Some(data.new_item(id("nvme_pm9a3_4"), new));
    }
    for i in 0..2 {
        server.slots[PSU_FIRST + i] = Some(data.new_item(id("psu_hpe_1600"), new));
    }
    for (i, gpu) in ["gpu_3090", "gpu_a40", "gpu_l40s"].into_iter().enumerate() {
        server.slots[GPU_FIRST + i] = Some(data.new_item(id(gpu), new));
    }
    let uid = |slot: usize| server.slots[slot].map(|p| p.uid).expect("Slot bestückt");
    let (psu_a, psu_b) = (uid(PSU_FIRST), uid(PSU_FIRST + 1));
    let links = [
        (psu_a, server.item.uid),
        (psu_a, uid(GPU_FIRST)),
        (psu_b, uid(GPU_FIRST + 1)),
        (psu_b, uid(GPU_FIRST + 2)),
    ];
    for (psu, device) in links {
        data.cables.push(CableLink { psu, device });
    }
    server
}

/// Bestückt jeden freien Rack-Stellplatz mit einem Rack und füllt alle leeren Einschübe: oben
/// ein Switch und ein Lüftereinschub, darunter fertig gebaute und verkabelte GPU-Server.
/// Gibt (neue Racks, neue Geräte) zurück.
pub fn fill_hall(data: &mut SessionData) -> (usize, usize) {
    fill_racks(data, usize::MAX)
}

/// Wie [`fill_hall`], aber nur die ersten `limit` Stellplätze (z. B. für halbvolle Räume).
pub fn fill_racks(data: &mut SessionData, limit: usize) -> (usize, usize) {
    let id = ItemKind::by_id;
    let mut racks_added = 0;
    let mut devices_added = 0;

    for spot in 0..data.spots.len().min(limit) {
        if data.racks[spot].is_none() {
            let rack = data.new_item(id("rack_apc_sx42"), Condition::NEW);
            data.racks[spot] = Some(PlacedRack::new(rack));
            racks_added += 1;
        }
        let bay_count = data.racks[spot].as_ref().map_or(0, |r| r.bays.len());
        if bay_count < 14 {
            continue;
        }
        for bay in 0..SERVERS_PER_RACK + 2 {
            if data.racks[spot].as_ref().is_some_and(|r| r.bays[bay].is_some()) {
                continue;
            }
            let installed = match bay {
                0 => Installed::new(data.new_item(id("net_crs326"), Condition::NEW)),
                1 => Installed::new(data.new_item(id("cool_apc_acf002"), Condition::NEW)),
                _ => build_gpu_server(data),
            };
            devices_added += 1;
            if let Some(rack) = data.racks[spot].as_mut() {
                rack.bays[bay] = Some(installed);
            }
        }
    }
    (racks_added, devices_added)
}

/// GPU-Server pro Rack beim Befüllen (die Racks haben 14 Einschübe).
const SERVERS_PER_RACK: usize = 4;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::check_slot_compat;

    #[test]
    fn filled_hall_is_consistent() {
        let mut data = SessionData::new_free_build();
        let (racks, devices) = fill_hall(&mut data);
        assert_eq!(racks, 23, "ein Rack stand schon");
        assert!(devices >= 24 * (SERVERS_PER_RACK + 2) - 1);
        assert!(data.racks.iter().all(|r| r.is_some()));
        // Jedes Kabel verweist auf verschiedene Teile, kein Verbraucher hat zwei Kabel.
        let mut seen = std::collections::HashSet::new();
        for cable in &data.cables {
            assert_ne!(cable.psu, cable.device);
            assert!(seen.insert(cable.device), "doppeltes Kabel");
        }
        // Alle Bauteile passen nach den Slot-Regeln.
        for rack in data.racks.iter().flatten() {
            for installed in rack.bays.iter().flatten() {
                let board = installed.slots.first().copied().flatten().map(|b| b.kind);
                for (i, part) in installed.slots.iter().enumerate() {
                    if let Some(part) = part {
                        check_slot_compat(board, i, part.kind).unwrap();
                    }
                }
            }
        }
    }

    #[test]
    fn gpu_server_power_budget_fits() {
        // Netzteil A: Gehäuse + 1 GPU, Netzteil B: 2 GPUs – bei Volllast unter 1600 W je Netzteil.
        let mut data = SessionData::new_free_build();
        let server = build_gpu_server(&mut data);
        let tdp = |slot: usize| server.slots[slot].and_then(|p| p.kind.gpu().map(|g| g.tdp_w)).unwrap();
        let b = tdp(GPU_FIRST + 1) + tdp(GPU_FIRST + 2);
        assert!(b < 1600.0);
    }
}
