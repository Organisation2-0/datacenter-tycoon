//! Tycoon-Kreislauf: Spieluhr, Stromkosten, Aufträge, Einnahmen und Freischaltungen.
//!
//! * **Tycoon:** Stromkosten werden laufend vom Konto abgebucht; abgeschlossene Aufträge
//!   bringen Geld, gescheiterte kosten eine Vertragsstrafe. Der Gesamtumsatz schaltet neue
//!   Hardware-Stufen im Shop frei.
//! * **Free-Build:** Es gibt keine Aufträge; Stromkosten erscheinen nur als Telemetrie.

use bevy::prelude::*;

use super::economy::{GAME_SECONDS_PER_REAL_SECOND, electricity_cost, format_money, tier_for_earnings};
use super::hosting::{Capacity, HostingEvent};
use super::jobs::JobEvent;
use super::progress::{Feature, level_for_earnings, level_title};
use super::power::{Notice, PowerGrid};
use super::session::ActiveSession;
use super::thermal::{ComputeDemand, IDLE_LOAD, Telemetry};

/// Spieluhr und Stromrechnung.
pub fn advance_clock_and_bill(
    time: Res<Time>,
    grid: Res<PowerGrid>,
    mut session: ActiveSession,
) {
    let is_tycoon = session.is_tycoon();
    let Some(data) = session.get_mut() else { return };
    let dt = time.delta_secs().min(0.1) as f64;
    data.clock_hours += dt * super::economy::GAME_SECONDS_PER_REAL_SECOND / 3_600.0;
    if is_tycoon {
        let cost = electricity_cost(grid.wall_w as f64, dt) * data.upgrades.power_factor();
        data.wallet.charge(cost);
        data.total_power_cost += cost;
    }
}

/// Auftragsbrett simulieren und daraus die Auslastung der Rechenwerke ableiten.
pub fn run_jobs(
    time: Res<Time>,
    grid: Res<PowerGrid>,
    telemetry: Res<Telemetry>,
    mut session: ActiveSession,
    mut demand: ResMut<ComputeDemand>,
    mut notices: MessageWriter<Notice>,
) {
    let is_tycoon = session.is_tycoon();
    let Some(data) = session.get_mut() else { return };
    if !is_tycoon {
        demand.utilization = IDLE_LOAD;
        return;
    }
    let dt = time.delta_secs().min(0.1);

    data.jobs
        .refresh_offers(&mut data.rng, telemetry.peak_tflops, dt);
    let events = data.jobs.advance(telemetry.tflops, grid.network_ok, dt);
    for event in events {
        apply_job_event(data, event, &mut notices);
    }

    // Vermietung: Kunden zahlen pro Spielstunde für reservierte Kerne, RAM und Speicher.
    let capacity = Capacity { cores: telemetry.cores, ram_gb: telemetry.ram_gb, storage_tb: telemetry.storage_tb };
    data.hosting.refresh_offers(&mut data.rng, capacity, dt);
    let dt_h = (f64::from(dt) * GAME_SECONDS_PER_REAL_SECOND / 3_600.0) as f32;
    let (income, hosting_events) = data.hosting.advance(capacity, grid.network_ok, dt_h);
    let income = income * data.upgrades.rent_factor();
    if income > 0.0 {
        data.wallet.earn(income);
        data.total_earned += income;
        unlock_tiers(data, &mut notices);
    }
    for event in hosting_events {
        apply_hosting_event(data, event, &mut notices);
    }

    // Auslastung: so viel, wie die laufenden Aufträge brauchen (max. 100 %); vermietete Kerne
    // belasten die Prozessoren zusätzlich.
    let job_demand = data.jobs.demand();
    let job_load = if job_demand > 0.0 && grid.network_ok && telemetry.peak_tflops > 0.0 {
        (job_demand / telemetry.peak_tflops).clamp(IDLE_LOAD, 1.0)
    } else {
        IDLE_LOAD
    };
    let rental_load = if telemetry.cores > 0 && grid.network_ok {
        (data.hosting.served().cores as f32 / telemetry.cores as f32 * 0.85).clamp(IDLE_LOAD, 1.0)
    } else {
        IDLE_LOAD
    };
    demand.utilization = job_load.max(rental_load);
}

/// Schaltet neue Hardware-Stufen und Spielerlevel frei, wenn der Gesamtumsatz reicht.
fn unlock_tiers(data: &mut super::session::SessionData, notices: &mut MessageWriter<Notice>) {
    let level = level_for_earnings(data.total_earned);
    if level > data.announced_level {
        data.announced_level = level;
        notices.write(Notice(format!("LEVEL {level}: {}!", level_title(level))));
        for feature in Feature::ALL.into_iter().filter(|f| f.required_level() == level) {
            notices.write(Notice(format!("Freigeschaltet: {}", feature.label())));
        }
    }
    let tier = tier_for_earnings(data.total_earned);
    if tier > data.max_tier {
        data.max_tier = tier;
        notices.write(Notice(format!("Neue Hardware-Stufe {tier} im Shop freigeschaltet!")));
    }
}

/// Meldungen und Gutschriften der Vermietung.
pub fn apply_hosting_event(
    data: &mut super::session::SessionData,
    event: HostingEvent,
    notices: &mut MessageWriter<Notice>,
) {
    match event {
        HostingEvent::Expired { customer, service, earned } => {
            notices.write(Notice(format!(
                "Vertrag ausgelaufen: {} für {customer} (insgesamt +{})",
                service.label(),
                format_money(earned)
            )));
        }
        HostingEvent::Lost { customer, service, penalty } => {
            let penalty = (penalty * data.upgrades.penalty_factor() * 100.0).round() / 100.0;
            data.wallet.charge(penalty);
            notices.write(Notice(format!(
                "{customer} hat gekündigt: {} war zu lange offline (Gutschrift -{})",
                service.label(),
                format_money(penalty)
            )));
        }
    }
}

/// Bucht Belohnung/Strafe und prüft Freischaltungen.
pub fn apply_job_event(
    data: &mut super::session::SessionData,
    event: JobEvent,
    notices: &mut MessageWriter<Notice>,
) {
    match event {
        JobEvent::Completed { title, reward } => {
            let reward = (reward * data.upgrades.reward_factor()).round();
            data.wallet.earn(reward);
            data.total_earned += reward;
            notices.write(Notice(format!(
                "Auftrag erledigt: {title} (+{})",
                format_money(reward)
            )));
            unlock_tiers(data, notices);
        }
        JobEvent::Failed { title, penalty } => {
            let penalty = (penalty * data.upgrades.penalty_factor()).round();
            data.wallet.charge(penalty);
            notices.write(Notice(format!(
                "Auftrag gescheitert: {title} (Vertragsstrafe -{})",
                format_money(penalty)
            )));
        }
    }
}
