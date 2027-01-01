//! Grafikmenü (F10 oder Hauptmenü → Grafik): Kantenglättung, Schatten, SSAO, Reflexionen,
//! DLSS, Detailgrad u. a. Ein Klick schaltet die Option weiter. Änderungen wirken sofort und
//! werden in `graphics.cfg` gespeichert. Oben stehen FPS, Frame-Zeit und Entity-Anzahl.

use bevy::diagnostic::{DiagnosticsStore, EntityCountDiagnosticsPlugin, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use super::theme::{self, label};
use super::{BlocksWorld, ButtonColors};
use crate::graphics::{DlssAvailability, GraphicsSettings, RaytracingAvailability, Reflections};

pub struct GraphicsMenuPlugin;

impl Plugin for GraphicsMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GraphicsMenu>()
            .add_systems(Update, (toggle_with_key, sync_panel, update_stats).chain())
            .add_observer(on_option_activate);
    }
}

/// Ist das Grafikmenü offen?
#[derive(Resource, Default, Debug)]
pub struct GraphicsMenu {
    pub open: bool,
}

#[derive(Component)]
struct GraphicsPanel;

#[derive(Component)]
struct StatsText;

#[derive(Component, Clone, Copy, Debug)]
enum Row {
    AntiAliasing,
    Shadows,
    Ssao,
    Reflections,
    Raytracing,
    Dlss,
    Sharpen,
    Occlusion,
    Bloom,
    Ambience,
    Vsync,
    Detail,
    Close,
}

fn toggle_with_key(keys: Res<ButtonInput<KeyCode>>, binds: Res<crate::controls::Keybinds>, mut menu: ResMut<GraphicsMenu>) {
    if binds.just_pressed(&keys, crate::controls::Bind::Graphics) || (menu.open && keys.just_pressed(KeyCode::Escape)) {
        menu.open = !menu.open;
    }
}

/// Baut das Panel auf/ab und aktualisiert es bei Änderungen der Einstellungen.
fn sync_panel(
    mut commands: Commands,
    menu: Res<GraphicsMenu>,
    settings: Res<GraphicsSettings>,
    dlss: Res<DlssAvailability>,
    rt: Res<RaytracingAvailability>,
    panel: Option<Single<Entity, (With<GraphicsPanel>, Without<super::anim::Closing>)>>,
    profile: Res<crate::persistence::ActiveProfile>,
) {
    if !menu.open {
        if let Some(panel) = panel {
            super::anim::close(&mut commands, *panel, false, super::anim::enabled(&profile));
        }
        return;
    }
    if panel.is_some() && !settings.is_changed() && !dlss.is_changed() && !rt.is_changed() && !menu.is_changed() {
        return;
    }
    if let Some(panel) = panel {
        commands.entity(*panel).despawn();
    }

    let dlss_active = settings.dlss && *dlss == DlssAvailability::Supported;
    let rt_active = settings.rt_active(*rt);
    let effective = settings.effective_aa(dlss_active, rt_active);
    let aa_note = if dlss_active {
        Some("DLSS aktiv – ersetzt andere Glättung".to_string())
    } else if effective != settings.anti_aliasing {
        Some(format!(
            "MSAA geht nicht mit SSAO/Reflexionen → {}",
            effective.label()
        ))
    } else {
        None
    };

    commands
        .spawn((
            Name::new("Grafikmenü"),
            GraphicsPanel,
            super::anim::AnimOpen { key: "graphics", overlay: false },
            BlocksWorld,
            GlobalZIndex(20),
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: percent(50),
                margin: UiRect {
                    left: px(-290),
                    top: px(-290),
                    ..default()
                },
                width: px(580),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(20)),
                row_gap: px(6),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(10)),
                ..default()
            },
            super::skin::Panel::Dark,
        ))
        .with_children(|panel| {
            panel.spawn(label("GRAFIK", 30.0, theme::ACCENT));
            panel.spawn((label("", 13.0, theme::TEXT_DIM), StatsText));

            let mut row = |text: &str, value: String, row: Option<Row>, note: Option<String>| {
                panel
                    .spawn(Node {
                        flex_direction: FlexDirection::Column,
                        ..default()
                    })
                    .with_children(|wrap| {
                        wrap.spawn(Node {
                            flex_direction: FlexDirection::Row,
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            ..default()
                        })
                        .with_children(|line| {
                            line.spawn(label(text, 16.0, theme::TEXT));
                            match row {
                                Some(action) => {
                                    line.spawn((
                                        theme::button_base(ButtonColors {
                                            normal: theme::BUTTON,
                                            hovered: theme::BUTTON_HOVER,
                                        }),
                                        action,
                                        Node {
                                            min_width: px(250),
                                            padding: UiRect::axes(px(12), px(5)),
                                            justify_content: JustifyContent::Center,
                                            border_radius: BorderRadius::all(px(5)),
                                            ..default()
                                        },
                                        children![label(value, 15.0, theme::TEXT)],
                                    ));
                                }
                                None => {
                                    line.spawn(label(value, 14.0, theme::TEXT_DIM));
                                }
                            }
                        });
                        if let Some(note) = note {
                            wrap.spawn(label(note, 12.0, theme::WARN));
                        }
                    });
            };

            row(
                "Kantenglättung",
                settings.anti_aliasing.label().to_string(),
                Some(Row::AntiAliasing),
                aa_note,
            );
            row(
                "Schatten",
                settings.shadows.label().to_string(),
                Some(Row::Shadows),
                settings
                    .in_menu
                    .then(|| "Im Hauptmenü läuft die Vorschau mit reduzierten Schatten und ohne AO.".to_string()),
            );
            row(
                "Ambient Occlusion",
                settings.ssao.label().to_string(),
                Some(Row::Ssao),
                None,
            );
            row(
                "Reflexionen",
                settings.reflections.label().to_string(),
                Some(Row::Reflections),
                (settings.reflections != Reflections::Off)
                    .then(|| "Nutzt Deferred Rendering (höhere GPU-Last).".to_string()),
            );
            row(
                "Raytracing (Solari)",
                if *rt == RaytracingAvailability::Supported {
                    settings.raytracing.label().to_string()
                } else {
                    rt.label().to_string()
                },
                (*rt == RaytracingAvailability::Supported).then_some(Row::Raytracing),
                if rt_active {
                    Some("Echte weiche Schatten & indirektes Licht. Nutzt temporale Glättung (leichtes Nachziehen), GPU-hungrig.".to_string())
                } else {
                    Some("Experimentell: leuchtende Flächen werden zu Lichtquellen.".to_string())
                },
            );
            row(
                "DLSS",
                if *dlss == DlssAvailability::Supported {
                    on_off(settings.dlss)
                } else {
                    dlss.label().to_string()
                },
                (*dlss == DlssAvailability::Supported).then_some(Row::Dlss),
                None,
            );
            row(
                "XeSS Frame Generation",
                "nicht verfügbar".into(),
                None,
                Some("Braucht das proprietäre Intel-XeSS-SDK (DX12); Bevy nutzt Vulkan.".into()),
            );
            row(
                "Schärfen (CAS)",
                on_off(settings.sharpen),
                Some(Row::Sharpen),
                None,
            );
            row(
                "Verdeckungs-Culling",
                on_off(settings.occlusion),
                Some(Row::Occlusion),
                Some("Verdeckte Objekte werden nicht gezeichnet. Aus bei SSR/Raytracing.".into()),
            );
            row("Bloom (LED-Glühen)", on_off(settings.bloom), Some(Row::Bloom), None);
            row(
                "Atmosphäre",
                if rt_active {
                    "durch Raytracing ersetzt".to_string()
                } else {
                    on_off(settings.ambience)
                },
                Some(Row::Ambience),
                Some("Umgebungslicht mit weichen Spiegelungen auf Metall, leichter Tiefendunst in der Halle.".into()),
            );
            row("VSync", on_off(settings.vsync), Some(Row::Vsync), None);
            row(
                "Detailgrad",
                settings.detail.label().to_string(),
                Some(Row::Detail),
                Some("Blendet kleine Bauteile in der Ferne aus (große Hallen).".into()),
            );

            panel.spawn((
                theme::button_base(theme::default_button_colors()),
                Row::Close,
                Node {
                    align_self: AlignSelf::Center,
                    margin: UiRect::top(px(10)),
                    padding: UiRect::axes(px(28), px(8)),
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                },
                children![label("Schließen (F10)", 18.0, theme::TEXT)],
            ));
        });
}

fn on_off(value: bool) -> String {
    if value { "An" } else { "Aus" }.to_string()
}

fn on_option_activate(
    activate: On<Activate>,
    rows: Query<&Row>,
    mut menu: ResMut<GraphicsMenu>,
    mut settings: ResMut<GraphicsSettings>,
) {
    let Ok(row) = rows.get(activate.entity) else {
        return;
    };
    let mut next = settings.clone();
    match row {
        Row::AntiAliasing => next.anti_aliasing = next.anti_aliasing.next(),
        Row::Shadows => next.shadows = next.shadows.next(),
        Row::Ssao => next.ssao = next.ssao.next(),
        Row::Reflections => next.reflections = next.reflections.next(),
        Row::Raytracing => next.raytracing = next.raytracing.next(),
        Row::Dlss => next.dlss = !next.dlss,
        Row::Sharpen => next.sharpen = !next.sharpen,
        Row::Occlusion => next.occlusion = !next.occlusion,
        Row::Bloom => next.bloom = !next.bloom,
        Row::Ambience => next.ambience = !next.ambience,
        Row::Vsync => next.vsync = !next.vsync,
        Row::Detail => next.detail = next.detail.next(),
        Row::Close => {
            menu.open = false;
            return;
        }
    }
    if next != *settings {
        next.save();
        *settings = next;
    }
}

fn update_stats(diagnostics: Res<DiagnosticsStore>, mut text: Option<Single<&mut Text, With<StatsText>>>) {
    let Some(text) = text.as_mut() else { return };
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let ms = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let entities = diagnostics
        .get(&EntityCountDiagnosticsPlugin::ENTITY_COUNT)
        .and_then(|d| d.value())
        .unwrap_or(0.0);
    let content = format!("{fps:.0} FPS | {ms:.1} ms/Frame | {entities:.0} Entities");
    if text.0 != content {
        text.0 = content;
    }
}

/// Kurzer Statustext für das HUD.
pub fn fps_text(diagnostics: &DiagnosticsStore) -> String {
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    format!("{fps:.0} FPS")
}

