//! COMMAND FRONTLINE: phần hiển thị và điều khiển (Bevy), dùng chung cho máy tính và Android.
//! Luật chơi nằm ở `sim.rs`.

mod sim;

use std::collections::{HashMap, HashSet};
use std::f32::consts::FRAC_PI_2;

use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use bevy::window::{AppLifecycle, PrimaryWindow, WindowMode};
use sim::{Difficulty, Game, Kind, Pos, Team};

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Menu,
    Playing,
    Paused,
    Over,
}

#[derive(Resource)]
struct Session {
    game: Game,
    phase: Phase,
    selected: HashSet<u32>,
    drag_start: Option<Vec2>,
    /// Ngón tay đang chạm (chỉ dùng cho cảm ứng).
    finger: Option<u64>,
    /// Vệt đạn còn lại: (từ, đến, phe, thời gian sống).
    tracers: Vec<(Vec3, Vec3, Team, f32)>,
}

#[derive(Resource, Default)]
struct UnitViews(HashMap<u32, Entity>);

#[derive(Resource)]
struct Visuals {
    soldier: Handle<Mesh>,
    tank: Handle<Mesh>,
    turret: Handle<Mesh>,
    team: [Handle<StandardMaterial>; 2],
}

#[derive(Component)]
struct HudText;

#[derive(Component)]
struct CenterText;

#[derive(Component)]
struct SelectionBox;

/// Lệnh dùng chung cho phím bấm và nút trên màn hình.
#[derive(Component, Clone, Copy)]
enum Action {
    Start(Difficulty),
    Buy(Kind),
    SelectAll,
    Deselect,
    Pause,
    Resume,
    Menu,
}

impl Action {
    fn visible_in(self, phase: Phase) -> bool {
        match self {
            Action::Start(_) => phase == Phase::Menu,
            Action::Buy(_) | Action::SelectAll | Action::Deselect | Action::Pause => {
                phase == Phase::Playing
            }
            Action::Resume => phase == Phase::Paused,
            Action::Menu => matches!(phase, Phase::Paused | Phase::Over),
        }
    }
}

fn apply(action: Action, s: &mut Session) {
    if !action.visible_in(s.phase) {
        return;
    }
    match action {
        Action::Start(difficulty) => {
            s.game = Game::new(difficulty);
            s.selected.clear();
            s.tracers.clear();
            s.drag_start = None;
            s.phase = Phase::Playing;
        }
        Action::Buy(kind) => {
            s.game.buy(Team::Player, kind);
        }
        Action::SelectAll => {
            let all: HashSet<u32> = s
                .game
                .units
                .iter()
                .filter(|u| u.team == Team::Player)
                .map(|u| u.id)
                .collect();
            s.selected = all;
        }
        Action::Deselect => s.selected.clear(),
        Action::Pause => {
            s.phase = Phase::Paused;
            s.drag_start = None;
        }
        Action::Resume => s.phase = Phase::Playing,
        Action::Menu => s.phase = Phase::Menu,
    }
}

#[bevy_main]
pub fn main() {
    let mode = if cfg!(target_os = "android") {
        WindowMode::BorderlessFullscreen(MonitorSelection::Primary)
    } else {
        WindowMode::Windowed
    };
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "COMMAND FRONTLINE".into(),
                resolution: (1280, 720).into(),
                mode,
                ..default()
            }),
            ..default()
        }))
        .insert_resource(Session {
            game: Game::new(Difficulty::Normal),
            phase: Phase::Menu,
            selected: HashSet::new(),
            drag_start: None,
            finger: None,
            tracers: Vec::new(),
        })
        .init_resource::<UnitViews>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                pause_when_hidden,
                keyboard_input,
                button_input,
                update_camera,
                mouse_input,
                touch_input,
                simulate,
                sync_units,
                draw_overlays,
                update_ui,
            )
                .chain(),
        )
        .run();
}

fn world(p: Pos, y: f32) -> Vec3 {
    Vec3::new(p[0], y, p[1])
}

fn team_color(team: Team) -> Color {
    match team {
        Team::Player => Color::srgb(0.1, 0.4, 1.0),
        Team::Enemy => Color::srgb(0.9, 0.15, 0.12),
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 30.0, 32.0).looking_at(Vec3::ZERO, Vec3::Y),
        // MSAA gây lỗi trên một số máy Android.
        #[cfg(target_os = "android")]
        Msaa::Off,
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 12000.0,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -0.8, -0.5, 0.0)),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(58.0, 58.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.2, 0.3, 0.22))),
    ));

    let team = [Team::Player, Team::Enemy].map(|t| materials.add(team_color(t)));
    let base_mesh = meshes.add(Cuboid::new(5.0, 2.0, 5.0));
    for t in [Team::Player, Team::Enemy] {
        commands.spawn((
            Mesh3d(base_mesh.clone()),
            MeshMaterial3d(team[t.index()].clone()),
            Transform::from_translation(world(t.base_pos(), 1.0)),
        ));
    }
    commands.insert_resource(Visuals {
        soldier: meshes.add(Capsule3d::new(0.35, 0.7)),
        tank: meshes.add(Cuboid::new(1.2, 0.7, 1.5)),
        turret: meshes.add(Cuboid::new(0.6, 0.45, 0.9)),
        team,
    });

    let font = TextFont {
        font_size: 16.0,
        ..default()
    };
    commands.spawn((
        Text::new(""),
        font,
        HudText,
        Node {
            position_type: PositionType::Absolute,
            // Chừa chỗ cho camera đục lỗ trên điện thoại.
            left: Val::Px(if cfg!(target_os = "android") {
                44.0
            } else {
                12.0
            }),
            top: Val::Px(10.0),
            ..default()
        },
    ));
    commands.spawn((
        Text::new(""),
        TextFont {
            font_size: 22.0,
            ..default()
        },
        TextLayout::new_with_justify(Justify::Center),
        CenterText,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(20.0),
            ..default()
        },
    ));
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            border: UiRect::all(Val::Px(1.0)),
            display: Display::None,
            ..default()
        },
        BorderColor::all(Color::WHITE),
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.1)),
        SelectionBox,
    ));

    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            bottom: Val::Px(14.0),
            justify_content: JustifyContent::Center,
            column_gap: Val::Px(10.0),
            ..default()
        })
        .with_children(|row| {
            for (action, label) in [
                (Action::Start(Difficulty::Easy), "De"),
                (Action::Start(Difficulty::Normal), "Thuong"),
                (Action::Start(Difficulty::Hard), "Kho"),
                (Action::Buy(Kind::Soldier), "Linh 100"),
                (Action::Buy(Kind::Tank), "Xe tang 300"),
                (Action::SelectAll, "Tat ca"),
                (Action::Deselect, "Bo chon"),
                (Action::Pause, "Tam dung"),
                (Action::Resume, "Tiep tuc"),
                (Action::Menu, "Ve menu"),
            ] {
                row.spawn((
                    Button,
                    action,
                    Node {
                        padding: UiRect::axes(Val::Px(18.0), Val::Px(14.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.1, 0.15, 0.25, 0.9)),
                ))
                .with_child((
                    Text::new(label),
                    TextFont {
                        font_size: 20.0,
                        ..default()
                    },
                ));
            }
        });
}

/// Android đưa ứng dụng xuống nền thì tạm dừng ván.
fn pause_when_hidden(mut events: MessageReader<AppLifecycle>, mut s: ResMut<Session>) {
    for event in events.read() {
        if matches!(event, AppLifecycle::WillSuspend | AppLifecycle::Suspended) {
            apply(Action::Pause, &mut s);
        }
    }
}

fn keyboard_input(keys: Res<ButtonInput<KeyCode>>, mut s: ResMut<Session>) {
    let bindings = [
        (KeyCode::Digit1, Action::Start(Difficulty::Easy)),
        (KeyCode::Digit2, Action::Start(Difficulty::Normal)),
        (KeyCode::Digit3, Action::Start(Difficulty::Hard)),
        (KeyCode::Space, Action::Buy(Kind::Soldier)),
        (KeyCode::KeyT, Action::Buy(Kind::Tank)),
        (KeyCode::KeyQ, Action::SelectAll),
        (KeyCode::Escape, Action::Deselect),
        (KeyCode::KeyR, Action::Menu),
    ];
    for (key, action) in bindings {
        if keys.just_pressed(key) {
            apply(action, &mut s);
        }
    }
    if keys.just_pressed(KeyCode::KeyP) {
        let action = if s.phase == Phase::Paused {
            Action::Resume
        } else {
            Action::Pause
        };
        apply(action, &mut s);
    }
}

fn button_input(
    buttons: Query<(&Interaction, &Action), Changed<Interaction>>,
    mut s: ResMut<Session>,
) {
    // Chỉ xử lý một nút mỗi khung hình để một lần chạm không kích hai màn hình liên tiếp.
    let pressed = buttons.iter().find(|(i, _)| **i == Interaction::Pressed);
    if let Some((_, action)) = pressed {
        apply(*action, &mut s);
    }
}

fn update_camera(
    keys: Res<ButtonInput<KeyCode>>,
    touches: Res<Touches>,
    window: Single<&Window, With<PrimaryWindow>>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
) {
    let mut movement = Vec3::ZERO;
    for (a, b, dir) in [
        (KeyCode::KeyW, KeyCode::ArrowUp, Vec3::NEG_Z),
        (KeyCode::KeyS, KeyCode::ArrowDown, Vec3::Z),
        (KeyCode::KeyA, KeyCode::ArrowLeft, Vec3::NEG_X),
        (KeyCode::KeyD, KeyCode::ArrowRight, Vec3::X),
    ] {
        if keys.pressed(a) || keys.pressed(b) {
            movement += dir;
        }
    }
    let mut pos = camera.translation + movement.normalize_or_zero() * 20.0 * time.delta_secs();

    // Cuộn để phóng to / thu nhỏ dọc theo hướng nhìn.
    if scroll.delta.y != 0.0 {
        let zoomed = pos + camera.forward() * scroll.delta.y.signum() * 1.2;
        if (14.0..=50.0).contains(&zoomed.y) {
            pos = zoomed;
        }
    }
    // Hai ngón: kéo để di chuyển, chụm / mở để thu phóng.
    let mut fingers = touches.iter();
    if let (Some(a), Some(b)) = (fingers.next(), fingers.next()) {
        let drag = (a.delta() + b.delta()) * 0.5;
        let per_pixel = pos.y * 1.3 / window.height();
        pos.x -= drag.x * per_pixel;
        pos.z -= drag.y * per_pixel;
        let spread = a.position().distance(b.position())
            - a.previous_position().distance(b.previous_position());
        let zoomed = pos + camera.forward() * spread * 0.08;
        if (14.0..=50.0).contains(&zoomed.y) {
            pos = zoomed;
        }
    }
    pos.x = pos.x.clamp(-28.0, 28.0);
    pos.z = pos.z.clamp(-10.0, 55.0);
    camera.translation = pos;
}

fn ground_point(camera: &Camera, camera_tf: &GlobalTransform, screen: Vec2) -> Option<Pos> {
    let ray = camera.viewport_to_world(camera_tf, screen).ok()?;
    let distance = ray.intersect_plane(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y))?;
    let hit = ray.get_point(distance);
    Some([hit.x, hit.z])
}

/// Vị trí trên màn hình của quân ta.
fn units_on_screen(s: &Session, camera: &Camera, camera_tf: &GlobalTransform) -> Vec<(u32, Vec2)> {
    s.game
        .units
        .iter()
        .filter(|u| u.team == Team::Player)
        .filter_map(|u| {
            camera
                .world_to_viewport(camera_tf, world(u.pos, 0.7))
                .ok()
                .map(|v| (u.id, v))
        })
        .collect()
}

fn unit_near(units: &[(u32, Vec2)], point: Vec2, radius: f32) -> Option<u32> {
    units
        .iter()
        .filter(|(_, v)| v.distance(point) < radius)
        .min_by(|a, b| a.1.distance(point).total_cmp(&b.1.distance(point)))
        .map(|(id, _)| *id)
}

fn select_rect(s: &mut Session, units: &[(u32, Vec2)], rect: Rect) {
    s.selected.extend(
        units
            .iter()
            .filter(|(_, v)| rect.contains(*v))
            .map(|(id, _)| *id),
    );
}

/// Chuột trái: chọn một quân hoặc kéo khung. Chuột phải: ra lệnh.
fn mouse_input(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    ui: Query<&Interaction, With<Action>>,
    mut s: ResMut<Session>,
) {
    let (camera, camera_tf) = *camera;
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    if s.phase != Phase::Playing {
        return;
    }
    let over_ui = ui.iter().any(|i| *i != Interaction::None);

    if buttons.just_pressed(MouseButton::Left) && !over_ui {
        s.drag_start = Some(cursor);
    }
    if buttons.just_pressed(MouseButton::Right) && !over_ui {
        if let Some(point) = ground_point(camera, camera_tf, cursor) {
            let ids: Vec<u32> = s.selected.iter().copied().collect();
            s.game.command(&ids, point);
        }
    }
    if buttons.just_released(MouseButton::Left) {
        if let Some(start) = s.drag_start.take() {
            if !keys.pressed(KeyCode::ShiftLeft) && !keys.pressed(KeyCode::ShiftRight) {
                s.selected.clear();
            }
            let units = units_on_screen(&s, camera, camera_tf);
            if start.distance(cursor) < 6.0 {
                if let Some(id) = unit_near(&units, cursor, 30.0) {
                    s.selected.insert(id);
                }
            } else {
                select_rect(&mut s, &units, Rect::from_corners(start, cursor));
            }
        }
    }
}

/// Cảm ứng: chạm quân ta để chọn / bỏ chọn, chạm chỗ khác để ra lệnh, kéo một ngón để khoanh.
fn touch_input(
    touches: Res<Touches>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    ui: Query<&Interaction, With<Action>>,
    mut s: ResMut<Session>,
) {
    let (camera, camera_tf) = *camera;
    if s.phase != Phase::Playing || touches.iter().count() > 1 {
        // Hai ngón là điều khiển camera, hủy thao tác một ngón.
        if s.finger.take().is_some() {
            s.drag_start = None;
        }
        return;
    }
    let over_ui = ui.iter().any(|i| *i != Interaction::None);
    for touch in touches.iter_just_pressed() {
        if !over_ui {
            s.finger = Some(touch.id());
            s.drag_start = Some(touch.position());
        }
    }
    if touches.iter_just_canceled().next().is_some() {
        s.finger = None;
        s.drag_start = None;
    }
    for touch in touches.iter_just_released() {
        if s.finger != Some(touch.id()) {
            continue;
        }
        s.finger = None;
        let Some(start) = s.drag_start.take() else {
            continue;
        };
        let end = touch.position();
        let units = units_on_screen(&s, camera, camera_tf);
        if start.distance(end) > 16.0 {
            s.selected.clear();
            select_rect(&mut s, &units, Rect::from_corners(start, end));
        } else if let Some(id) = unit_near(&units, end, 32.0) {
            if !s.selected.remove(&id) {
                s.selected.insert(id);
            }
        } else if let Some(point) = ground_point(camera, camera_tf, end) {
            let ids: Vec<u32> = s.selected.iter().copied().collect();
            s.game.command(&ids, point);
        }
    }
}

fn simulate(time: Res<Time>, mut s: ResMut<Session>) {
    if s.phase != Phase::Playing {
        return;
    }
    let dt = time.delta_secs().min(0.05);
    let shots = s.game.step(dt);
    s.tracers.retain_mut(|t| {
        t.3 -= dt;
        t.3 > 0.0
    });
    s.tracers.extend(
        shots
            .iter()
            .map(|h| (world(h.from, 1.0), world(h.to, 1.0), h.team, 0.12)),
    );
    if s.game.winner.is_some() {
        s.phase = Phase::Over;
        s.drag_start = None;
    }
}

/// Đồng bộ thực thể 3D với danh sách quân trong mô phỏng.
fn sync_units(
    mut commands: Commands,
    s: Res<Session>,
    visuals: Res<Visuals>,
    mut views: ResMut<UnitViews>,
    mut transforms: Query<&mut Transform, Without<Camera3d>>,
) {
    // Ván mới dùng lại id từ 0 nên xóa hết hình khi ở menu.
    let in_menu = s.phase == Phase::Menu;
    let alive: HashSet<u32> = s.game.units.iter().map(|u| u.id).collect();
    views.0.retain(|id, entity| {
        let keep = !in_menu && alive.contains(id);
        if !keep {
            commands.entity(*entity).despawn();
        }
        keep
    });
    if in_menu {
        return;
    }

    for unit in &s.game.units {
        let y = match unit.kind {
            Kind::Soldier => 0.7,
            Kind::Tank => 0.35,
        };
        let position = world(unit.pos, y);
        if let Some(&entity) = views.0.get(&unit.id) {
            if let Ok(mut transform) = transforms.get_mut(entity) {
                let delta = position - transform.translation;
                if delta.length_squared() > 0.0001 {
                    transform.rotation = Quat::from_rotation_y(delta.x.atan2(delta.z));
                }
                transform.translation = position;
            }
            continue;
        }
        let mesh = match unit.kind {
            Kind::Soldier => visuals.soldier.clone(),
            Kind::Tank => visuals.tank.clone(),
        };
        let material = visuals.team[unit.team.index()].clone();
        let entity = commands
            .spawn((
                Mesh3d(mesh),
                MeshMaterial3d(material.clone()),
                Transform::from_translation(position),
            ))
            .with_children(|parent| {
                if unit.kind == Kind::Tank {
                    parent.spawn((
                        Mesh3d(visuals.turret.clone()),
                        MeshMaterial3d(material),
                        Transform::from_xyz(0.0, 0.55, 0.2),
                    ));
                }
            })
            .id();
        views.0.insert(unit.id, entity);
    }
}

/// Vòng chọn, thanh máu và vệt đạn.
fn draw_overlays(mut gizmos: Gizmos, s: Res<Session>) {
    if s.phase == Phase::Menu {
        return;
    }
    let flat = Quat::from_rotation_x(FRAC_PI_2);
    let mut health_bar = |center: Vec3, width: f32, ratio: f32| {
        let left = center - Vec3::X * width * 0.5;
        let mid = left + Vec3::X * width * ratio.clamp(0.0, 1.0);
        gizmos.line(left, mid, Color::srgb(0.2, 1.0, 0.3));
        gizmos.line(mid, left + Vec3::X * width, Color::srgb(0.5, 0.05, 0.05));
    };
    for u in &s.game.units {
        health_bar(world(u.pos, 1.8), 1.0, u.hp / u.kind.stats().hp);
    }
    for t in [Team::Player, Team::Enemy] {
        let ratio = s.game.base_hp[t.index()] / sim::BASE_HP;
        health_bar(world(t.base_pos(), 3.2), 5.0, ratio);
    }
    for u in s.game.units.iter().filter(|u| s.selected.contains(&u.id)) {
        let ring = Isometry3d::new(world(u.pos, 0.05), flat);
        gizmos.circle(ring, 0.75, Color::srgb(1.0, 0.9, 0.2));
    }
    for (from, to, team, _) in &s.tracers {
        let color = match team {
            Team::Player => Color::srgb(0.6, 0.85, 1.0),
            Team::Enemy => Color::srgb(1.0, 0.75, 0.3),
        };
        gizmos.line(*from, *to, color);
    }
}

// Font mặc định của Bevy không có đủ dấu tiếng Việt nên chữ trong game viết không dấu.
fn update_ui(
    s: Res<Session>,
    window: Single<&Window, With<PrimaryWindow>>,
    touches: Res<Touches>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut hud: Single<&mut Text, (With<HudText>, Without<CenterText>)>,
    mut center: Single<&mut Text, (With<CenterText>, Without<HudText>)>,
    mut buttons: Query<(&Action, &mut Node), Without<SelectionBox>>,
    mut boxes: Single<&mut Node, With<SelectionBox>>,
) {
    for (action, mut node) in &mut buttons {
        node.display = if action.visible_in(s.phase) {
            Display::Flex
        } else {
            Display::None
        };
    }

    let pointer = s
        .finger
        .and_then(|id| touches.get_pressed(id))
        .map(|t| t.position())
        .or_else(|| {
            window
                .cursor_position()
                .filter(|_| mouse.pressed(MouseButton::Left))
        });
    match (s.drag_start, pointer) {
        (Some(start), Some(end)) => {
            let rect = Rect::from_corners(start, end);
            boxes.display = Display::Flex;
            boxes.left = Val::Px(rect.min.x);
            boxes.top = Val::Px(rect.min.y);
            boxes.width = Val::Px(rect.width());
            boxes.height = Val::Px(rect.height());
        }
        _ => boxes.display = Display::None,
    }

    let g = &s.game;
    hud.0 = if s.phase == Phase::Menu {
        String::new()
    } else {
        format!(
            "Tien: {}   Quan: {}/{}   Dich: {}   Thoi gian: {:.0}s\n\
             Can cu ta: {:.0}   Can cu dich: {:.0}",
            g.credits[0],
            g.count(Team::Player),
            sim::UNIT_CAP,
            g.count(Team::Enemy),
            g.time,
            g.base_hp[0],
            g.base_hp[1],
        )
    };
    center.0 = match s.phase {
        Phase::Menu => {
            let help = if cfg!(target_os = "android") {
                "Cham quan de chon, cham dat / dich de ra lenh.\n\
                 Keo 1 ngon: khoanh quan    2 ngon: di chuyen, thu phong"
            } else {
                "Chuot trai: chon / keo khung    Chuot phai: di chuyen / tan cong\n\
                 WASD: camera    Cuon: thu phong"
            };
            format!(
                "COMMAND FRONTLINE\n\nPha huy can cu do, giu can cu xanh.\n\n{help}\n\nChon do kho:"
            )
        }
        Phase::Playing => String::new(),
        Phase::Paused => "TAM DUNG".into(),
        Phase::Over => {
            let title = if g.winner == Some(Team::Player) {
                "CHIEN THANG!"
            } else {
                "THAT BAI"
            };
            title.into()
        }
    };
}
