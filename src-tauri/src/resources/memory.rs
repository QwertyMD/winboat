use serde::Serialize;
use std::fs;
use std::time::{Duration, Instant};

use crate::config::VmConfig;

pub const STEP_MIB: u64 = 256;
pub const LEAST_HOST_LOW_MIB: u64 = 3072;
pub const BOOT_HOST_HEADROOM_MIB: u64 = 3072;
pub const HOST_LOW_DIVISOR: u64 = 8;
pub const GUEST_HEADROOM_MIB: u64 = 1024;
pub const GUEST_SPARE_MIB: u64 = 2048;
pub const GUEST_SLACK_MIB: u64 = 1024;
pub const GUEST_STARVED_MIB: u64 = 1024;
pub const GUEST_GROW_MIB: u64 = 2048;
pub const MAX_IDLE_SHRINK_MIB: u64 = 1024;
pub const LEAST_GUEST_MIB: u64 = 2048;
const SETTLE_TIMEOUT: Duration = Duration::from_secs(15);
const BOOT_IDLE_RECLAIM_GRACE: Duration = Duration::from_secs(45);

#[derive(Debug, Clone, Copy)]
pub struct BalloonReading {
    pub host_available_mib: u64,
    pub host_total_mib: u64,
    pub guest_max_mib: u64,
    pub guest_actual_mib: u64,
    pub guest_min_mib: u64,
    pub guest_usable_mib: Option<u64>,
    pub guest_went_silent: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRuntimeState {
    pub host_rss_mb: u64,
    pub balloon_actual_mb: u64,
    pub ram_ceiling_mb: u64,
    pub balloon_driver_active: bool,
}

pub fn read_host_memory_mib() -> (u64, u64) {
    let Ok(meminfo) = fs::read_to_string("/proc/meminfo") else {
        return (0, 0);
    };
    let mut total_kb = 0_u64;
    let mut avail_kb = 0_u64;
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
        }
    }
    (total_kb / 1024, avail_kb / 1024)
}

pub fn compute_dynamic_ram_ceiling_mib(host_total_mib: u64) -> u64 {
    if host_total_mib == 0 {
        return 8192;
    }
    let raw_cap = if host_total_mib <= 10_240 {
        host_total_mib / 2
    } else {
        // Reserve enough host RAM so Windows touching guest pages at boot cannot
        // starve accel-virt's HostRamLedger (~2 GiB MemAvailable floor).
        let reserve_mib = (host_total_mib / 4).max(7_424);
        host_total_mib
            .saturating_sub(reserve_mib)
            .min((host_total_mib * 75) / 100)
    };
    let rounded = (raw_cap / STEP_MIB) * STEP_MIB;
    let upper = host_total_mib.saturating_sub(2_048).max(LEAST_GUEST_MIB);
    rounded.clamp(LEAST_GUEST_MIB, upper)
}

pub fn resolve_vm_ram_ceiling_mib(
    vm: &VmConfig,
    host_total_mib: u64,
    host_available_mib: u64,
) -> u64 {
    if !vm.dynamic_memory {
        return (vm.ram_gb.max(2) as u64) * 1024;
    }
    let base = compute_dynamic_ram_ceiling_mib(host_total_mib);
    let floor = ((vm.ram_min_gb.max(2) as u64) * 1024)
        .max(LEAST_GUEST_MIB)
        .min(base);
    if host_available_mib > 0 {
        let avail_cap =
            ((host_available_mib.saturating_sub(BOOT_HOST_HEADROOM_MIB)) / STEP_MIB) * STEP_MIB;
        base.min(avail_cap.max(floor))
    } else {
        base
    }
}

pub fn read_process_rss_mb(pid: i32) -> Option<u64> {
    if pid <= 0 {
        return None;
    }
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb = rest.split_whitespace().next()?.parse::<u64>().ok()?;
            return Some(kb / 1024);
        }
    }
    None
}

pub fn host_low_mib(host_total_mib: u64) -> u64 {
    LEAST_HOST_LOW_MIB.max(host_total_mib / HOST_LOW_DIVISOR)
}

pub fn guest_floor_mib(reading: &BalloonReading) -> u64 {
    let mut floor = reading
        .guest_min_mib
        .max(LEAST_GUEST_MIB)
        .max(reading.guest_max_mib / 4);
    if let Some(usable) = reading.guest_usable_mib {
        let used = reading.guest_actual_mib.saturating_sub(usable);
        floor = floor.max(used.saturating_add(GUEST_HEADROOM_MIB));
    }
    floor.min(reading.guest_max_mib)
}

pub fn compute_balloon_target_mib(reading: &BalloonReading) -> Option<u64> {
    if reading.guest_went_silent && reading.guest_usable_mib.is_none() {
        return None;
    }
    if reading.guest_max_mib == 0 {
        return None;
    }
    let low = host_low_mib(reading.host_total_mib);
    let actual = reading.guest_actual_mib;
    let available = reading.host_available_mib;

    let shrink_to = |target: u64| -> Option<u64> {
        let clamped = target.min(reading.guest_max_mib);
        if actual.saturating_sub(clamped) >= STEP_MIB {
            Some((clamped / STEP_MIB) * STEP_MIB)
        } else {
            None
        }
    };
    let grow_by = |room: u64| -> Option<u64> {
        let target = actual.saturating_add(room).min(reading.guest_max_mib);
        if target.saturating_sub(actual) >= STEP_MIB {
            Some((target / STEP_MIB) * STEP_MIB)
        } else {
            None
        }
    };

    if available < low {
        let pressure = (2 * low).saturating_sub(available);
        let desired = actual.saturating_sub(pressure).max(guest_floor_mib(reading));
        return shrink_to(desired);
    }

    let Some(usable) = reading.guest_usable_mib else {
        return if available > 2 * low {
            grow_by(available.saturating_sub(2 * low))
        } else {
            None
        };
    };

    if usable < GUEST_STARVED_MIB {
        let room = available.saturating_sub(low).min(GUEST_GROW_MIB);
        return grow_by(room);
    }

    if usable > GUEST_SPARE_MIB + GUEST_SLACK_MIB {
        let excess = usable.saturating_sub(GUEST_SPARE_MIB).min(MAX_IDLE_SHRINK_MIB);
        let desired = actual.saturating_sub(excess).max(guest_floor_mib(reading));
        return shrink_to(desired);
    }

    None
}

#[derive(Default)]
pub struct DynamicMemoryController {
    reported: bool,
    went_silent: bool,
    first_reported_at: Option<Instant>,
    asked_mib: Option<u64>,
    asked_at: Option<Instant>,
}

impl DynamicMemoryController {
    pub fn reset(&mut self) {
        self.reported = false;
        self.went_silent = false;
        self.first_reported_at = None;
        self.asked_mib = None;
        self.asked_at = None;
    }

    fn is_settling(&self, actual_mib: u64) -> bool {
        let (Some(asked), Some(at)) = (self.asked_mib, self.asked_at) else {
            return false;
        };
        if at.elapsed() >= SETTLE_TIMEOUT {
            return false;
        }
        actual_mib.abs_diff(asked) >= STEP_MIB
    }

    pub fn plan_adjustment(
        &mut self,
        host_total_mib: u64,
        host_available_mib: u64,
        guest_max_mib: u64,
        guest_actual_mib: u64,
        guest_min_mib: u64,
        guest_usable_mib: Option<u64>,
    ) -> Option<u64> {
        if guest_usable_mib.is_some() {
            self.reported = true;
            self.went_silent = false;
            self.first_reported_at.get_or_insert_with(Instant::now);
        } else if self.reported {
            self.went_silent = true;
        }

        if self.is_settling(guest_actual_mib) {
            return None;
        }

        let reading = BalloonReading {
            host_available_mib,
            host_total_mib,
            guest_max_mib,
            guest_actual_mib,
            guest_min_mib,
            guest_usable_mib,
            guest_went_silent: self.went_silent,
        };
        let target = compute_balloon_target_mib(&reading)?;
        if target < guest_actual_mib
            && host_available_mib >= host_low_mib(host_total_mib)
            && self
                .first_reported_at
                .map(|t| t.elapsed() < BOOT_IDLE_RECLAIM_GRACE)
                .unwrap_or(false)
        {
            return None;
        }
        self.asked_mib = Some(target);
        self.asked_at = Some(Instant::now());
        Some(target)
    }

    pub fn driver_active(&self) -> bool {
        self.reported && !self.went_silent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_safe_dynamic_ceiling_for_16gb_host() {
        assert_eq!(compute_dynamic_ram_ceiling_mib(8_192), 4_096);
        assert_eq!(compute_dynamic_ram_ceiling_mib(15_600), 7_936);
        assert_eq!(compute_dynamic_ram_ceiling_mib(15_685), 8_192);
        assert_eq!(compute_dynamic_ram_ceiling_mib(32_768), 24_576);
        assert_eq!(compute_dynamic_ram_ceiling_mib(65_536), 49_152);
    }

    #[test]
    fn clamps_dynamic_ceiling_to_available_host_ram() {
        let mut vm = VmConfig::default();
        vm.dynamic_memory = true;
        vm.ram_min_gb = 2;
        assert_eq!(resolve_vm_ram_ceiling_mib(&vm, 15_685, 12_288), 8_192);
        // 7500 - 3072 = 4428 -> rounded down to multiple of 256 = 4352
        assert_eq!(resolve_vm_ram_ceiling_mib(&vm, 15_685, 7_500), 4_352);
        // Respects guest min floor when host is already very low
        assert_eq!(resolve_vm_ram_ceiling_mib(&vm, 15_685, 3_500), 2_048);
    }

    #[test]
    fn shrinks_under_host_pressure_but_respects_floor() {
        let r = BalloonReading {
            host_available_mib: 1500,
            host_total_mib: 16_000,
            guest_max_mib: 12_288,
            guest_actual_mib: 8_192,
            guest_min_mib: 2_048,
            guest_usable_mib: Some(4_096),
            guest_went_silent: false,
        };
        let target = compute_balloon_target_mib(&r).unwrap();
        assert!(target < 8_192);
        assert!(target >= 5_120); // used(4096) + headroom(1024)
    }

    #[test]
    fn grows_when_guest_starved_and_host_has_headroom() {
        let r = BalloonReading {
            host_available_mib: 9_000,
            host_total_mib: 16_000,
            guest_max_mib: 12_288,
            guest_actual_mib: 6_144,
            guest_min_mib: 2_048,
            guest_usable_mib: Some(512),
            guest_went_silent: false,
        };
        assert_eq!(compute_balloon_target_mib(&r), Some(8_192));
    }

    #[test]
    fn reclaims_spare_guest_memory_when_idle() {
        let r = BalloonReading {
            host_available_mib: 8_000,
            host_total_mib: 16_000,
            guest_max_mib: 12_288,
            guest_actual_mib: 10_240,
            guest_min_mib: 2_048,
            guest_usable_mib: Some(5_120),
            guest_went_silent: false,
        };
        let target = compute_balloon_target_mib(&r).unwrap();
        assert!(target < 10_240);
        assert_eq!(target, 9_216);
    }

    #[test]
    fn defers_idle_reclaim_during_boot_grace_unless_host_pressured() {
        let mut ctrl = DynamicMemoryController::default();
        // Idle guest with plenty of free host RAM right after first balloon report: deferred
        assert_eq!(
            ctrl.plan_adjustment(16_000, 8_000, 8_192, 8_192, 2_048, Some(5_120)),
            None
        );
        // Emergency host-pressure shrink still fires immediately even during boot grace
        let target = ctrl
            .plan_adjustment(16_000, 1_500, 8_192, 8_192, 2_048, Some(4_096))
            .expect("host-pressure shrink should not be deferred");
        assert!(target < 8_192);
    }

    #[test]
    fn silent_shutdown_leaves_balloon_alone() {
        let r = BalloonReading {
            host_available_mib: 1000,
            host_total_mib: 16_000,
            guest_max_mib: 12_288,
            guest_actual_mib: 8_192,
            guest_min_mib: 2_048,
            guest_usable_mib: None,
            guest_went_silent: true,
        };
        assert_eq!(compute_balloon_target_mib(&r), None);
    }
}
