//! Third Person Camera: a client-side over-the-shoulder camera for Horizon.
//!
//! Applies a configurable lateral and vertical offset to the vanilla third-person
//! camera, backing off when the offset would put the camera inside a block.
//! See the modding book's hook notes for `camera_pose`.

use std::sync::Mutex;

use mod_api::{
    self, CameraDistanceEvent, CameraPoseEvent, CameraType, ClientHost, CrosshairTarget, Hooks,
    RenderGuiPostEvent, SettingSpec,
};

/// Attempted fractions of the requested lateral offset, safest last.
const OFFSET_STEPS: [f64; 4] = [1.0, 0.66, 0.33, 0.0];

/// Aim samples of the last two ticks, for frame interpolation.
#[derive(Default)]
struct AimState {
    initialized: bool,
    eye: [f64; 3],
    previous_eye: [f64; 3],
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
        let _ = r.register_setting(SettingSpec::toggle(
            "crosshair",
            "third_person_camera.setting.crosshair",
            true,
        ));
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
                1.5,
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
        let _ = r.register_setting(
            SettingSpec::range(
                "crosshair_opacity",
                "third_person_camera.setting.crosshair_opacity",
                0.0,
                1.0,
                0.05,
                1.0,
            )
            .tooltip("third_person_camera.setting.crosshair_opacity.tooltip"),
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
    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        if !host.setting_bool("enabled").unwrap_or(true)
            || !host.setting_bool("crosshair").unwrap_or(true)
            || host.camera_type() != CameraType::ThirdPersonBack
        {
            return;
        }

        let [width, height] = event.draw.size();
        let Some(screen) = self.aim_screen(host, [width, height]) else {
            return;
        };
        let opacity = host
            .setting_f64("crosshair_opacity")
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        let color = ((opacity * 255.0).round() as u32) << 24 | 0x00FF_FFFF;
        event
            .draw
            .fill([screen[0] - 5.0, screen[1] - 0.5, 10.0, 1.0], color);
        event
            .draw
            .fill([screen[0] - 0.5, screen[1] - 5.0, 1.0, 10.0], color);
    }
}

impl Mod {
    /// Where to draw the crosshair: the exact aim point, with the eye and the
    /// hit distance interpolated between the last two ticks so it moves with
    /// the camera instead of stepping at tick rate.
    fn aim_screen(&self, host: &dyn ClientHost, size: [f32; 2]) -> Option<[f32; 2]> {
        let camera = host.camera()?;
        let entity = host.local_player()?.entity();
        let eye = entity.eye_position(host)?;
        let dir = entity.view_vector(host)?;
        let raw = aim_distance(host, eye, dir)?;
        let partial = f64::from(camera.partial_tick).clamp(0.0, 1.0);

        let (origin, distance) = {
            let mut state = self.aim.lock().ok()?;
            if !state.initialized {
                state.initialized = true;
                state.eye = eye;
                state.previous_eye = eye;
            } else if state.eye != eye {
                state.previous_eye = state.eye;
                state.eye = eye;
            }

            let origin = [
                state.previous_eye[0] + (state.eye[0] - state.previous_eye[0]) * partial,
                state.previous_eye[1] + (state.eye[1] - state.previous_eye[1]) * partial,
                state.previous_eye[2] + (state.eye[2] - state.previous_eye[2]) * partial,
            ];
            // The raycast is from the current tick's eye; shift its distance
            // along the view to match the interpolated eye.
            let shift = (state.eye[0] - origin[0]) * dir[0]
                + (state.eye[1] - origin[1]) * dir[1]
                + (state.eye[2] - origin[2]) * dir[2];
            (origin, raw + shift)
        };

        let point = [
            origin[0] + dir[0] * distance,
            origin[1] + dir[1] * distance,
            origin[2] + dir[2] * distance,
        ];
        let ndc = host.project(point)?;
        Some([
            (ndc[0] + 1.0) * 0.5 * size[0],
            (1.0 - ndc[1]) * 0.5 * size[1],
        ])
    }
}

/// Distance along the eye ray to what the eyes aim at.
fn aim_distance(host: &dyn ClientHost, eye: [f64; 3], dir: [f64; 3]) -> Option<f64> {
    let point = match host.crosshair_target() {
        Some(CrosshairTarget::Entity { point, .. }) => point,
        Some(CrosshairTarget::Block { hit, .. }) => hit.point,
        _ => match host.raycast(1024.0) {
            Some(hit) => [hit.x, hit.y, hit.z],
            None => return Some(64.0),
        },
    };
    let offset = [point[0] - eye[0], point[1] - eye[1], point[2] - eye[2]];
    Some(offset[0] * dir[0] + offset[1] * dir[1] + offset[2] * dir[2])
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
