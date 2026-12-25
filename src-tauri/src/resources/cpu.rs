use std::fs;
use std::process::Command;

use crate::config::{CpuPriority, VmConfig};
use crate::constants::SYSTEMD_VM_SCOPE_UNIT;
use crate::specs::command_exists;

pub fn detect_logical_cpus() -> u32 {
    std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(4)
}

pub fn parse_phys_address_bits(cpuinfo: &str) -> u32 {
    for line in cpuinfo.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("address sizes") {
            if let Some((_, rest)) = line.split_once(':') {
                if let Some(num) = rest
                    .split_whitespace()
                    .find_map(|tok| tok.parse::<u32>().ok())
                {
                    if (32..=64).contains(&num) {
                        return num;
                    }
                }
            }
        }
    }
    39
}

pub fn detect_phys_address_bits() -> u32 {
    fs::read_to_string("/proc/cpuinfo")
        .map(|raw| parse_phys_address_bits(&raw))
        .unwrap_or(39)
}

pub fn resolve_vm_cpu_count(vm: &VmConfig) -> u32 {
    let logical = detect_logical_cpus().max(2);
    if vm.dynamic_cpu {
        logical
    } else {
        vm.cpu_cores.clamp(2, logical)
    }
}

pub fn systemd_user_scope_available() -> bool {
    if !command_exists("systemd-run") || !command_exists("systemctl") {
        return false;
    }
    Command::new("systemctl")
        .args(["--user", "is-system-running"])
        .output()
        .map(|out| {
            let text = String::from_utf8_lossy(&out.stdout);
            let s = text.trim();
            matches!(s, "running" | "degraded")
        })
        .unwrap_or(false)
}

pub fn apply_live_cpu_priority(priority: CpuPriority) -> Result<(), String> {
    if !command_exists("systemctl") {
        return Ok(());
    }
    let active = Command::new("systemctl")
        .args(["--user", "is-active", "--quiet", SYSTEMD_VM_SCOPE_UNIT])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !active {
        return Ok(());
    }
    let weight = priority.systemd_weight();
    let out = Command::new("systemctl")
        .args([
            "--user",
            "set-property",
            SYSTEMD_VM_SCOPE_UNIT,
            &format!("CPUWeight={weight}"),
        ])
        .output()
        .map_err(|e| format!("Failed invoking systemctl: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "Failed setting CPUWeight={weight}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_phys_address_bits_from_cpuinfo() {
        let sample = "model name\t: Intel(R) Core(TM) i7-14700HX\naddress sizes\t: 39 bits physical, 48 bits virtual\n";
        assert_eq!(parse_phys_address_bits(sample), 39);
        assert_eq!(parse_phys_address_bits("no address info"), 39);
        assert_eq!(parse_phys_address_bits("address sizes: 46 bits physical, 48 bits virtual"), 46);
    }

    #[test]
    fn dynamic_cpu_uses_all_logical_threads() {
        let mut vm = VmConfig::default();
        vm.dynamic_cpu = true;
        vm.cpu_cores = 2;
        assert_eq!(resolve_vm_cpu_count(&vm), detect_logical_cpus().max(2));

        vm.dynamic_cpu = false;
        vm.cpu_cores = 2;
        assert_eq!(resolve_vm_cpu_count(&vm), 2);
    }
}
