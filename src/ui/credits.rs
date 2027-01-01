//! Credits mit Namensnennung: Engine, Werkzeuge und **Markenhinweise** aller im Spiel
//! genannten Hardware-Hersteller. Die Liste wird direkt aus dem Katalog erzeugt, sodass
//! jeder verwendete Hersteller automatisch erscheint.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

use super::theme::{self, label};
use crate::AppState;
use crate::core::catalog::{CATALOG, Maker};

pub struct CreditsPlugin;

impl Plugin for CreditsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, scroll_credits.run_if(in_state(AppState::MainMenu)));
    }
}

/// Wurzel des Credits-Overlays (wird von "Zurück" entfernt).
#[derive(Component)]
pub struct CreditsOverlay;

#[derive(Component)]
struct CreditsScroll;

/// Markiert den "Zurück"-Button der Credits.
#[derive(Component)]
pub struct CreditsBackButton;

const DISCLAIMER: &str = "Alle genannten Produkt- und Firmennamen sind Marken oder eingetragene \
    Marken ihrer jeweiligen Inhaber. Die Nennung dient ausschließlich der Identifikation der im \
    Spiel dargestellten Hardware. Dieses Spiel steht in keiner Verbindung zu den genannten \
    Unternehmen und wird von ihnen weder unterstützt noch gesponsert. Es werden keine Logos \
    verwendet; alle 3D-Modelle sind vereinfachte, prozedural erzeugte Darstellungen. \
    Leistungs- und Verbrauchswerte sind gerundete Herstellerangaben, Preise sind fiktiv; die \n    Gehäuse-Layouts (Anzahl der Laufwerksschächte, Steckplätze) sind für das Spiel vereinfacht.";

/// Produkte eines Herstellers aus dem Katalog, kommagetrennt.
fn products_of(maker: Maker) -> String {
    CATALOG
        .iter()
        .filter(|m| m.maker == maker)
        .map(|m| m.name)
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn spawn_credits(commands: &mut Commands) {
    commands
        .spawn((
            Name::new("Credits"),
            CreditsOverlay,
            DespawnOnExit(AppState::MainMenu),
            GlobalZIndex(10),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.85)),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: px(900),
                    max_width: percent(92),
                    height: percent(86),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(px(24)),
                    row_gap: px(12),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(10)),
                    ..default()
                },
                // Deckend, damit das Hauptmenü nicht durchscheint.
                super::skin::Panel::Dark,
            ))
            .with_children(|panel| {
                panel.spawn(label("CREDITS", 34.0, theme::ACCENT));
                panel
                    .spawn((
                        CreditsScroll,
                        RelativeCursorPosition::default(),
                        ScrollPosition::default(),
                        Node {
                            flex_direction: FlexDirection::Column,
                            flex_grow: 1.0,
                            row_gap: px(6),
                            overflow: Overflow::scroll_y(),
                            ..default()
                        },
                    ))
                    .with_children(|list| {
                        let heading = |list: &mut ChildSpawnerCommands, text: &str| {
                            list.spawn((
                                label(text, 19.0, theme::TEXT),
                                Node {
                                    margin: UiRect::top(px(12)),
                                    ..default()
                                },
                            ));
                        };

                        heading(list, "Organisation 2.0");
                        for line in [
                            "Datacenter Tycoon ist ein Spiel von Organisation 2.0 – Idee, Entwicklung, Gestaltung und Betrieb der Server.",
                            "© Organisation 2.0. Alle Rechte am Spiel, am Logo und an der Musik liegen bei Organisation 2.0.",
                        ] {
                            list.spawn(label(line, 14.0, theme::TEXT));
                        }

                        heading(list, "Musik");
                        for line in [
                            "Die Hintergrundmusik ist eine Eigenkomposition von Organisation 2.0 und wird beim Start im Spiel selbst erzeugt",
                            "(Sinus-Klänge, a-Moll, 70 BPM). Es werden keine fremden Aufnahmen, Samples oder Lizenzmusik verwendet –",
                            "die Musik ist daher frei von Rechten Dritter. Die Lautstärke lässt sich unter Einstellungen → Spiel ändern.",
                        ] {
                            list.spawn(label(line, 14.0, theme::TEXT_DIM));
                        }

                        heading(list, "Entwicklung & Technik");
                        for line in [
                            "Engine: Bevy 0.20 – © Bevy-Mitwirkende, lizenziert unter MIT / Apache-2.0 (bevy.org)",
                            "Programmiersprache: Rust – © The Rust Project Developers, MIT / Apache-2.0",
                            "Rendering: wgpu (MIT / Apache-2.0); Text-Layout: Parley (MIT / Apache-2.0)",
                            "Schriften: Systemschriften des Betriebssystems; Rückfall: Fira Mono (SIL Open Font License 1.1)",
                            "3D-Modelle, Texturen, Shader und Musik: vollständig prozedural im Spiel erzeugt",
                        ] {
                            list.spawn(label(line, 14.0, theme::TEXT_DIM));
                        }

                        heading(list, "Hardware-Marken (Namensnennung)");
                        for maker in Maker::ALL {
                            let Some(notice) = maker.trademark_notice() else {
                                continue;
                            };
                            let products = products_of(maker);
                            if products.is_empty() {
                                continue;
                            }
                            list.spawn(Node {
                                flex_direction: FlexDirection::Column,
                                margin: UiRect::top(px(6)),
                                flex_shrink: 0.0,
                                ..default()
                            })
                            .with_children(|entry| {
                                entry.spawn(label(maker.brand(), 16.0, theme::ACCENT));
                                entry.spawn(label(notice, 13.0, theme::TEXT));
                                entry.spawn(label(
                                    format!("Im Spiel: {products}"),
                                    12.0,
                                    theme::TEXT_DIM,
                                ));
                            });
                        }

                        heading(list, "Gestaltung der Kleinanzeigen");
                        list.spawn(label(
                            "Das Kleinanzeigen-Fenster im Spiel (Taste M) ist in Aufbau und Farbgebung von                              kleinanzeigen.de inspiriert. „Kleinanzeigen“ bzw. kleinanzeigen.de ist eine Marke                              der jeweiligen Inhaber. Das Spiel steht in keiner Verbindung zum Anbieter; es                              werden weder Logo noch Schrift der Seite verwendet. Alle Anzeigen, Verkäufer,                              Orte und Preise im Spiel sind frei erfunden.",
                            13.0,
                            theme::TEXT_DIM,
                        ));

                        heading(list, "Hinweis");
                        list.spawn(label(DISCLAIMER, 13.0, theme::TEXT_DIM));
                    });

                panel.spawn((
                    theme::button_base(theme::default_button_colors()),
                    CreditsBackButton,
                    Node {
                        align_self: AlignSelf::Center,
                        padding: UiRect::axes(px(28), px(10)),
                        border_radius: BorderRadius::all(px(6)),
                        ..default()
                    },
                    children![label("Zurück", 20.0, theme::TEXT)],
                ));
            });
        });
}

fn scroll_credits(
    scroll: Res<AccumulatedMouseScroll>,
    list: Option<Single<(&RelativeCursorPosition, &mut ScrollPosition), With<CreditsScroll>>>,
) {
    let Some(list) = list else { return };
    let (cursor, mut position) = list.into_inner();
    if scroll.delta.y == 0.0 || !cursor.cursor_over() {
        return;
    }
    let pixels = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y * 40.0,
        MouseScrollUnit::Pixel => scroll.delta.y,
    };
    position.0.y = (position.0.y - pixels).max(0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_used_maker_is_credited() {
        for model in CATALOG {
            if model.maker != Maker::Generic {
                assert!(Maker::ALL.contains(&model.maker));
                assert!(!products_of(model.maker).is_empty());
            }
        }
    }
}
