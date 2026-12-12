//! Third Person Camera: a client-side over-the-shoulder camera for Horizon.
//!
//! Applies a configurable lateral and vertical offset to the vanilla third-person
//! camera, backing off when the offset would put the camera inside a block.
//! See the modding book's hook notes for `camera_pose`.

use std::sync::Mutex;

use mod_api::{
    self, CameraDistanceEvent, CameraPoseEvent, CameraType, ClientHost, ClientTickPostEvent,
    CrosshairTarget, EntityRef, Hooks, RenderLevelStage, RenderLevelStageEvent, SettingSpec,
    WorldDepth, WorldLine,
};

/// Attempted fractions of the requested lateral offset, safest last.
const OFFSET_STEPS: [f64; 4] = [1.0, 0.66, 0.33, 0.0];

/// How far past the interaction reach to look for entities under the eye ray.
const ENTITY_TRACE: f64 = 32.0;
const ENTITY_MARGIN: f64 = 2.0;

/// Segments used to fade the eye ray toward its end.
const FADE_SEGMENTS: usize = 48;

/// Marker just before the impact point, in blocks.
const RAY_TIP_GAP: f64 = 0.10;
const RAY_TIP_SCALE: f64 = 0.015;

/// Eye samples of the last two ticks, for frame interpolation.
#[derive(Default)]
struct AimState {
    initialized: bool,
    eye: [f64; 3],
    previous_eye: [f64; 3],
}

/// What the eyes aim at: a point on the target plane and its normal.
struct AimTarget {
    point: [f64; 3],
    normal: [f64; 3],
}

#[derive(Default)]
struct Mod {
    aim: Mutex<AimState>,
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn mod_api::Registrar, _cx: &mod_api::RegistrationContext) {
        let _ = r.register_setting(SettingSpec::toggle(
            "enabled",
            "third_person_camera.setting.enabled",
            true,
        ));
        let _ = r.register_setting(
            SettingSpec::toggle("point", "third_person_camera.setting.point", true)
                .tooltip("third_person_camera.setting.point.tooltip"),
        );
        let _ = r.register_setting(
            SettingSpec::toggle("ray", "third_person_camera.setting.ray", true)
                .tooltip("third_person_camera.setting.ray.tooltip"),
        );
        let _ = r.register_setting(
            SettingSpec::range(
                "ray_width",
                "third_person_camera.setting.ray_width",
                1.0,
                6.0,
                1.0,
                3.0,
            )
            .tooltip("third_person_camera.setting.ray_width.tooltip"),
        );
        let _ = r.register_setting(
            SettingSpec::range(
                "ray_opacity",
                "third_person_camera.setting.ray_opacity",
                0.05,
                1.0,
                0.05,
                0.15,
            )
            .tooltip("third_person_camera.setting.ray_opacity.tooltip"),
        );
        let _ = r.register_setting(
            SettingSpec::range(
                "point_opacity",
                "third_person_camera.setting.point_opacity",
                0.05,
                1.0,
                0.05,
                0.20,
            )
            .tooltip("third_person_camera.setting.point_opacity.tooltip"),
        );
        let _ = r.register_setting(
            SettingSpec::range(
                "camera_distance",
                "third_person_camera.setting.camera_distance",
                1.0,
                12.0,
                0.25,
                4.0,
            )
            .tooltip("third_person_camera.setting.camera_distance.tooltip"),
        );
        let _ = r.register_setting(SettingSpec::choice(
            "shoulder",
            "third_person_camera.setting.shoulder",
            [
                "third_person_camera.shoulder.left",
                "third_person_camera.shoulder.center",
                "third_person_camera.shoulder.right",
            ],
            2,
        ));
        let _ = r.register_setting(
            SettingSpec::range(
                "lateral_offset",
                "third_person_camera.setting.lateral_offset",
                0.0,
                3.0,
                0.05,
                0.45,
            )
            .tooltip("third_person_camera.setting.lateral_offset.tooltip"),
        );
        let _ = r.register_setting(
            SettingSpec::range(
                "vertical_offset",
                "third_person_camera.setting.vertical_offset",
                -0.5,
                1.5,
                0.05,
                0.15,
            )
            .tooltip("third_person_camera.setting.vertical_offset.tooltip"),
        );
    }

    fn camera_distance(&self, host: &dyn ClientHost, event: &mut CameraDistanceEvent<'_>) {
        if !host.setting_bool("enabled").unwrap_or(true) {
            return;
        }
        event.distance = host.setting_f64("camera_distance").unwrap_or(4.0) as f32;
    }

    fn camera_pose(&self, host: &dyn ClientHost, event: &mut CameraPoseEvent<'_>) {
        if !host.setting_bool("enabled").unwrap_or(true) {
            return;
        }
        if host.camera_type() != CameraType::ThirdPersonBack {
            return;
        }

        let shoulder = host.setting_choice("shoulder").unwrap_or(2);
        let lateral = host.setting_f64("lateral_offset").unwrap_or(0.45) * (shoulder as f64 - 1.0);
        let vertical = host.setting_f64("vertical_offset").unwrap_or(0.15);
        if lateral == 0.0 && vertical == 0.0 {
            return;
        }

        // Camera right vector: (-cos yaw, 0, -sin yaw), yaw in degrees.
        let yaw = (event.yaw as f64).to_radians();
        let dx = -yaw.cos() * lateral;
        let dz = -yaw.sin() * lateral;
        let base = *event.position;

        for fraction in OFFSET_STEPS {
            let candidate = [
                base[0] + dx * fraction,
                base[1] + vertical,
                base[2] + dz * fraction,
            ];
            if !camera_blocked(host, candidate) {
                event.position.copy_from_slice(&candidate);
                return;
            }
        }
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
        let player = host.local_player();
        let eye = player.and_then(|player| player.entity().eye_position(host));
        let Ok(mut state) = self.aim.lock() else {
            return;
        };
        match eye {
            Some(eye) => {
                if state.initialized {
                    state.previous_eye = state.eye;
                } else {
                    state.initialized = true;
                    state.previous_eye = eye;
                }
                state.eye = eye;
            }
            None => state.initialized = false,
        }
    }

    fn render_level_stage(&self, host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
        if event.stage != RenderLevelStage::AfterLevel {
            return;
        }
        if !host.setting_bool("enabled").unwrap_or(true)
            || host.camera_type() != CameraType::ThirdPersonBack
        {
            return;
        }
        let show_ray = host.setting_bool("ray").unwrap_or(true);
        let show_point = host.setting_bool("point").unwrap_or(true);
        if !show_ray && !show_point {
            return;
        }

        let Some(entity) = host.local_player().map(|player| player.entity()) else {
            return;
        };
        let Some(eye) = entity.eye_position(host) else {
            return;
        };
        let Some(dir) = entity.view_vector(host) else {
            return;
        };
        let partial = f64::from(event.view.partial_tick).clamp(0.0, 1.0);
        let target = aim_target(host, eye, dir, partial);
        let origin = match self.aim.lock() {
            Ok(state) if state.initialized => lerp3(state.previous_eye, state.eye, partial),
            _ => eye,
        };
        let depth = face_depth(target.normal, target.point, origin, dir);
        let full = depth - 0.02;
        if full <= 0.05 {
            return;
        }

        let width = host.setting_f64("ray_width").unwrap_or(3.0).clamp(1.0, 6.0) as f32;
        let opacity = host
            .setting_f64("ray_opacity")
            .unwrap_or(0.15)
            .clamp(0.05, 1.0);
        let point_opacity = host
            .setting_f64("point_opacity")
            .unwrap_or(0.20)
            .clamp(0.05, 1.0);
        let mut lines = Vec::with_capacity(FADE_SEGMENTS + 3);

        if show_ray && opacity > 0.0 {
            // First half solid, second half fading to transparent at the cut.
            let mid = full * 0.5;
            let fade = full - mid;
            let solid = argb(opacity);
            lines.push(WorldLine::new(
                origin,
                along(origin, dir, mid),
                solid,
                width,
                WorldDepth::Tested,
            ));
            for index in 0..FADE_SEGMENTS {
                let start = index as f64 / FADE_SEGMENTS as f64;
                let end = (index + 1) as f64 / FADE_SEGMENTS as f64;
                let from = along(origin, dir, mid + fade * start);
                let to = along(origin, dir, mid + fade * end);
                let color = argb(opacity * (1.0 - start));
                lines.push(WorldLine::new(from, to, color, width, WorldDepth::Tested));
            }
        }

        if show_point {
            // Screen-aligned cross just before the impact point.
            let tip = (full - RAY_TIP_GAP).max(0.0);
            if tip > 0.02 {
                let point_color = argb(point_opacity);
                let mut right = normalize(cross(dir, [0.0, 1.0, 0.0]));
                if right == [0.0, 0.0, 0.0] {
                    right = [1.0, 0.0, 0.0];
                }
                let up = normalize(cross(right, dir));
                let arm = (RAY_TIP_SCALE * tip).clamp(0.04, 0.30);
                let center = along(origin, dir, tip);
                let point_width = width + 1.0;
                let arm_right = [right[0] * arm, right[1] * arm, right[2] * arm];
                let arm_up = [up[0] * arm, up[1] * arm, up[2] * arm];
                lines.push(WorldLine::new(
                    [
                        center[0] - arm_right[0],
                        center[1] - arm_right[1],
                        center[2] - arm_right[2],
                    ],
                    [
                        center[0] + arm_right[0],
                        center[1] + arm_right[1],
                        center[2] + arm_right[2],
                    ],
                    point_color,
                    point_width,
                    WorldDepth::Tested,
                ));
                lines.push(WorldLine::new(
                    [
                        center[0] - arm_up[0],
                        center[1] - arm_up[1],
                        center[2] - arm_up[2],
                    ],
                    [
                        center[0] + arm_up[0],
                        center[1] + arm_up[1],
                        center[2] + arm_up[2],
                    ],
                    point_color,
                    point_width,
                    WorldDepth::Tested,
                ));
            }
        }

        let _ = event.draw.lines(&lines);
    }
}

/// The plane or entity the eyes aim at.
fn aim_target(host: &dyn ClientHost, eye: [f64; 3], dir: [f64; 3], partial: f64) -> AimTarget {
    if let Some(target) = host.crosshair_target() {
        match target {
            CrosshairTarget::Entity { entity, point } => {
                let point = interpolate_point(host, entity, point, partial);
                return entity_target(point, dir);
            }
            CrosshairTarget::Block { hit, .. } => {
                let normal = if hit.face == [0, 0, 0] {
                    neg(dir)
                } else {
                    [
                        f64::from(hit.face[0]),
                        f64::from(hit.face[1]),
                        f64::from(hit.face[2]),
                    ]
                };
                let block = AimTarget {
                    point: hit.point,
                    normal,
                };
                let depth = dot3(sub3(hit.point, eye), dir);
                return choose_target(host, eye, dir, Some((block, depth)), partial);
            }
            _ => {}
        }
    }

    let block = host.raycast(1024.0).map(|hit| {
        let point = [hit.x, hit.y, hit.z];
        let depth = dot3(sub3(point, eye), dir);
        let target = AimTarget {
            point,
            normal: neg(dir),
        };
        (target, depth)
    });
    choose_target(host, eye, dir, block, partial)
}

/// The nearest of a block target and an entity traced along the eye ray.
fn choose_target(
    host: &dyn ClientHost,
    eye: [f64; 3],
    dir: [f64; 3],
    block: Option<(AimTarget, f64)>,
    partial: f64,
) -> AimTarget {
    if let Some((depth, _)) = nearest_entity(host, eye, dir, partial) {
        if block
            .as_ref()
            .is_none_or(|(_, block_depth)| depth < *block_depth)
        {
            return AimTarget {
                point: along(eye, dir, depth),
                normal: neg(dir),
            };
        }
    }

    block.map(|(target, _)| target).unwrap_or(AimTarget {
        point: along(eye, dir, 64.0),
        normal: neg(dir),
    })
}

fn interpolate_point(
    host: &dyn ClientHost,
    entity: EntityRef,
    point: [f64; 3],
    partial: f64,
) -> [f64; 3] {
    let Some(velocity) = entity.velocity(host) else {
        return point;
    };
    let back = 1.0 - partial;
    [
        point[0] - velocity[0] * back,
        point[1] - velocity[1] * back,
        point[2] - velocity[2] * back,
    ]
}

fn entity_target(point: [f64; 3], dir: [f64; 3]) -> AimTarget {
    AimTarget {
        point,
        normal: neg(dir),
    }
}

/// The nearest entity box crossed by the eye ray within `ENTITY_TRACE`.
fn nearest_entity(
    host: &dyn ClientHost,
    eye: [f64; 3],
    dir: [f64; 3],
    partial: f64,
) -> Option<(f64, EntityRef)> {
    let local = host.local_player()?.entity();
    let level = local.level(host)?;
    let end = along(eye, dir, ENTITY_TRACE);
    let (min, max) = segment_box(eye, end, ENTITY_MARGIN);
    let candidates = level.entities_in(host, min, max)?;

    let mut best: Option<(f64, EntityRef)> = None;
    for entity in candidates {
        if entity.id() == local.id() {
            continue;
        }
        let Some([mut min, mut max]) = entity.bounding_box(host) else {
            continue;
        };
        if let Some(velocity) = entity.velocity(host) {
            let back = 1.0 - partial;
            for axis in 0..3 {
                let shift = velocity[axis] * back;
                min[axis] -= shift;
                max[axis] -= shift;
            }
        }
        if let Some(depth) = ray_box(eye, dir, min, max, ENTITY_TRACE)
            && best.is_none_or(|(best, _)| depth < best)
        {
            best = Some((depth, entity));
        }
    }
    best
}

fn segment_box(from: [f64; 3], to: [f64; 3], margin: f64) -> ([f64; 3], [f64; 3]) {
    let mut min = [0.0; 3];
    let mut max = [0.0; 3];
    for axis in 0..3 {
        min[axis] = from[axis].min(to[axis]) - margin;
        max[axis] = from[axis].max(to[axis]) + margin;
    }
    (min, max)
}

/// The entry distance of a ray into an axis-aligned box, if it crosses it.
fn ray_box(
    origin: [f64; 3],
    dir: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
    max_distance: f64,
) -> Option<f64> {
    let mut near: f64 = 0.0;
    let mut far: f64 = max_distance;
    for axis in 0..3 {
        if dir[axis].abs() < 1e-8 {
            if origin[axis] < min[axis] || origin[axis] > max[axis] {
                return None;
            }
            continue;
        }
        let inverse = 1.0 / dir[axis];
        let mut first = (min[axis] - origin[axis]) * inverse;
        let mut second = (max[axis] - origin[axis]) * inverse;
        if first > second {
            std::mem::swap(&mut first, &mut second);
        }
        near = near.max(first);
        far = far.min(second);
        if near > far {
            return None;
        }
    }
    (near > 0.0).then_some(near)
}

fn neg(value: [f64; 3]) -> [f64; 3] {
    [-value[0], -value[1], -value[2]]
}

/// Distance along the eye ray to the target plane.
fn face_depth(normal: [f64; 3], point: [f64; 3], eye: [f64; 3], dir: [f64; 3]) -> f64 {
    let denominator = dot3(normal, dir);
    let depth = if denominator.abs() > 1e-4 {
        dot3(normal, sub3(point, eye)) / denominator
    } else {
        dot3(sub3(point, eye), dir)
    };
    depth.clamp(0.05, 2048.0)
}

fn lerp3(from: [f64; 3], to: [f64; 3], t: f64) -> [f64; 3] {
    [
        from[0] + (to[0] - from[0]) * t,
        from[1] + (to[1] - from[1]) * t,
        from[2] + (to[2] - from[2]) * t,
    ]
}

fn along(origin: [f64; 3], dir: [f64; 3], distance: f64) -> [f64; 3] {
    [
        origin[0] + dir[0] * distance,
        origin[1] + dir[1] * distance,
        origin[2] + dir[2] * distance,
    ]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(value: [f64; 3]) -> [f64; 3] {
    let length = dot3(value, value).sqrt();
    if length < 1e-6 {
        [0.0; 3]
    } else {
        [value[0] / length, value[1] / length, value[2] / length]
    }
}

/// Packed ARGB from an opacity in `0..=1`, white.
fn argb(opacity: f64) -> u32 {
    ((opacity.clamp(0.0, 1.0) * 255.0).round() as u32) << 24 | 0x00FF_FFFF
}

/// Whether `pos` lies inside any collision box of its block.
fn camera_blocked(host: &dyn ClientHost, pos: [f64; 3]) -> bool {
    let block = [
        pos[0].floor() as i32,
        pos[1].floor() as i32,
        pos[2].floor() as i32,
    ];
    host.block_collision(block).iter().any(|bbox| {
        pos[0] >= block[0] as f64 + bbox[0]
            && pos[0] <= block[0] as f64 + bbox[3]
            && pos[1] >= block[1] as f64 + bbox[1]
            && pos[1] <= block[1] as f64 + bbox[4]
            && pos[2] >= block[2] as f64 + bbox[2]
            && pos[2] <= block[2] as f64 + bbox[5]
    })
}
