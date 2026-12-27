use std::fs;
use std::process::Command;

use crate::config::VmConfig;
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

/// Host CPUs of a hybrid processor, split by core type
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreGroups {
    pub performance: Vec<usize>,
    pub efficiency: Vec<usize>,
}

/// Efficiency cores top out at or below this share of the fastest core's clock. Cores of one type
/// differ by a few percent only, such as the favoured cores of Turbo Boost Max.
const EFFICIENCY_MAX_FREQ_PERCENT: u64 = 80;

fn parse_cpu_list(raw: &str) -> Vec<usize> {
    let mut cpus = Vec::new();
    for part in raw.trim().split(',').filter(|part| !part.is_empty()) {
        let (first, last) = part.split_once('-').unwrap_or((part, part));
        if let (Ok(first), Ok(last)) = (first.trim().parse::<usize>(), last.trim().parse::<usize>()) {
            cpus.extend(first..=last);
        }
    }
    cpus
}

fn split_by_max_freq(max_freqs: &[(usize, u64)]) -> Option<CoreGroups> {
    let fastest = max_freqs.iter().map(|(_, khz)| *khz).max()?;
    let (efficiency, performance): (Vec<_>, Vec<_>) = max_freqs
        .iter()
        .partition(|(_, khz)| khz * 100 <= fastest * EFFICIENCY_MAX_FREQ_PERCENT);
    let ids = |group: Vec<(usize, u64)>| group.into_iter().map(|(cpu, _)| cpu).collect::<Vec<_>>();
    (!efficiency.is_empty()).then(|| CoreGroups {
        performance: ids(performance),
        efficiency: ids(efficiency),
    })
}

fn allowed_cpus() -> Vec<usize> {
    // SAFETY: `set` is a plain bit mask that sched_getaffinity fills in, and CPU_ISSET stays within it
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        if libc::sched_getaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &mut set) != 0 {
            return Vec::new();
        }
        (0..libc::CPU_SETSIZE as usize)
            .filter(|cpu| libc::CPU_ISSET(*cpu, &set))
            .collect()
    }
}

/// `None` on processors with one core type, where the host's own placement is fine
pub fn detect_core_groups() -> Option<CoreGroups> {
    let allowed = allowed_cpus();
    let intel_list = |kind: &str| {
        fs::read_to_string(format!("/sys/devices/{kind}/cpus"))
            .map(|raw| parse_cpu_list(&raw))
            .unwrap_or_default()
    };
    let mut groups = CoreGroups {
        performance: intel_list("cpu_core"),
        efficiency: intel_list("cpu_atom"),
    };
    if groups.performance.is_empty() || groups.efficiency.is_empty() {
        let max_freqs: Vec<(usize, u64)> = allowed
            .iter()
            .filter_map(|cpu| {
                let path = format!("/sys/devices/system/cpu/cpu{cpu}/cpufreq/cpuinfo_max_freq");
                let khz = fs::read_to_string(path).ok()?.trim().parse().ok()?;
                Some((*cpu, khz))
            })
            .collect();
        groups = split_by_max_freq(&max_freqs)?;
    }
    groups.performance.retain(|cpu| allowed.contains(cpu));
    groups.efficiency.retain(|cpu| allowed.contains(cpu));
    (!groups.performance.is_empty() && !groups.efficiency.is_empty()).then_some(groups)
}

/// The host CPUs a vCPU may run on. Windows fills its first processors first, so those get the
/// performance cores; only a VM with more vCPUs than that uses the efficiency cores as well.
fn host_cpus_for_vcpu(vcpu: usize, groups: &CoreGroups) -> &[usize] {
    if vcpu < groups.performance.len() {
        &groups.performance
    } else {
        &groups.efficiency
    }
}

/// Keeps the vCPU threads (given in vCPU order) on the matching core type of a hybrid processor.
///
/// Left alone, some host schedulers park the busiest vCPUs on efficiency cores: with scx_lavd and
/// ananicy's nice level for QEMU they spent over 90% of their time there, which made Windows apps
/// take twice as long per frame and stutter.
pub fn place_vcpu_threads(thread_ids: &[i32], groups: &CoreGroups) -> Result<(), String> {
    for (vcpu, thread_id) in thread_ids.iter().enumerate() {
        // SAFETY: `set` is a plain bit mask, and the CPU numbers come from the kernel's own mask
        let failed = unsafe {
            let mut set: libc::cpu_set_t = std::mem::zeroed();
            for cpu in host_cpus_for_vcpu(vcpu, groups) {
                libc::CPU_SET(*cpu, &mut set);
            }
            libc::sched_setaffinity(*thread_id, std::mem::size_of::<libc::cpu_set_t>(), &set) != 0
        };
        if failed {
            return Err(format!(
                "Failed placing vCPU {vcpu}: {}",
                std::io::Error::last_os_error()
            ));
        }
    }
    Ok(())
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

    #[test]
    fn parses_kernel_cpu_lists() {
        assert_eq!(parse_cpu_list("0-3,8,10-11\n"), vec![0, 1, 2, 3, 8, 10, 11]);
        assert!(parse_cpu_list("\n").is_empty());
    }

    #[test]
    fn splits_core_types_by_clock() {
        // i7-14700HX in MHz: favoured cores at 5500, other performance cores at 5300, efficiency 3900
        let hybrid = [(0, 5300), (1, 5500), (2, 3900), (3, 3900)];
        assert_eq!(
            split_by_max_freq(&hybrid),
            Some(CoreGroups { performance: vec![0, 1], efficiency: vec![2, 3] })
        );
        assert_eq!(split_by_max_freq(&[(0, 5300), (1, 5500)]), None);
        assert_eq!(split_by_max_freq(&[]), None);
    }

    #[test]
    fn first_vcpus_get_performance_cores() {
        let groups = CoreGroups { performance: vec![0, 1], efficiency: vec![2, 3, 4] };
        assert_eq!(host_cpus_for_vcpu(0, &groups), [0, 1]);
        assert_eq!(host_cpus_for_vcpu(1, &groups), [0, 1]);
        assert_eq!(host_cpus_for_vcpu(2, &groups), [2, 3, 4]);
    }

    #[test]
    fn places_a_thread_on_its_group() {
        let Some(&cpu) = allowed_cpus().first() else { return };
        std::thread::spawn(move || {
            let groups = CoreGroups { performance: vec![cpu], efficiency: vec![] };
            // SAFETY: gettid has no arguments and cannot fail
            let thread_id = unsafe { libc::gettid() };
            place_vcpu_threads(&[thread_id], &groups).unwrap();
            assert_eq!(allowed_cpus(), vec![cpu]);
        })
        .join()
        .unwrap();
    }
}
