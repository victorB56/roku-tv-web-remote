use serde::{Deserialize, Serialize};

use crate::shared::domain::remote_keys::RemoteKey;

pub const DEFAULT_VOLUME_STEP_DELAY_MS: u64 = 110;

/// Live audio telemetry read from Roku `GET /query/audio-device`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioState {
    pub volume: u8,
    pub muted: bool,
    pub audio_device_name: Option<String>,
    pub global_muted: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeDirection {
    Up,
    Down,
    None,
}

/// Deterministic plan to move volume from `current` to `target` (0..=100) via Delta steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumePlan {
    pub current: u8,
    pub target: u8,
    pub delta: i16,
    pub direction: VolumeDirection,
    pub steps: u8,
    pub step_delay_ms: u64,
}

impl VolumePlan {
    pub fn compute(current: u8, target: u8) -> Self {
        let clamped_current = current.min(100);
        let clamped_target = target.min(100);
        let delta = clamped_target as i16 - clamped_current as i16;
        let direction = if delta > 0 {
            VolumeDirection::Up
        } else if delta < 0 {
            VolumeDirection::Down
        } else {
            VolumeDirection::None
        };
        Self {
            current: clamped_current,
            target: clamped_target,
            delta,
            direction,
            steps: delta.unsigned_abs() as u8,
            step_delay_ms: DEFAULT_VOLUME_STEP_DELAY_MS,
        }
    }

    pub fn key(&self) -> Option<RemoteKey> {
        match self.direction {
            VolumeDirection::Up => Some(RemoteKey::VolumeUp),
            VolumeDirection::Down => Some(RemoteKey::VolumeDown),
            VolumeDirection::None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_plan_computes_positive_negative_and_zero_delta() {
        let up = VolumePlan::compute(20, 35);
        assert_eq!(up.delta, 15);
        assert_eq!(up.steps, 15);
        assert_eq!(up.direction, VolumeDirection::Up);
        assert_eq!(up.key(), Some(RemoteKey::VolumeUp));

        let down = VolumePlan::compute(42, 18);
        assert_eq!(down.delta, -24);
        assert_eq!(down.steps, 24);
        assert_eq!(down.direction, VolumeDirection::Down);
        assert_eq!(down.key(), Some(RemoteKey::VolumeDown));

        let same = VolumePlan::compute(50, 50);
        assert_eq!(same.delta, 0);
        assert_eq!(same.steps, 0);
        assert_eq!(same.direction, VolumeDirection::None);
        assert_eq!(same.key(), None);
    }

    #[test]
    fn volume_plan_clamps_to_0_100() {
        let clamped = VolumePlan::compute(90, 150);
        assert_eq!(clamped.target, 100);
        assert_eq!(clamped.delta, 10);
        assert_eq!(clamped.steps, 10);
    }
}
