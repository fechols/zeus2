//! Affinity for Turbo ranks. Pick one allowed hardware thread per physical core.
use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pin {
    #[cfg(windows)]
    Group(u16, usize),
    #[cfg(target_os = "linux")]
    Logical(usize),
    #[cfg(target_os = "macos")]
    Scheduled(usize),
}
struct HostCore {
    speed: u64,
    pin: Pin,
    siblings: Vec<Pin>,
}

fn choose(mut cores: Vec<HostCore>, allowed: impl Fn(Pin) -> bool, limit: usize) -> Vec<Pin> {
    cores.sort_by_key(|c| std::cmp::Reverse(c.speed));
    let mut pins: Vec<_> = cores
        .into_iter()
        .filter_map(|c| std::iter::once(c.pin).chain(c.siblings).find(|&p| allowed(p)))
        .collect();
    if pins.len() > 4 {
        pins.pop();
    }
    pins.truncate(limit.min(64));
    pins
}
pub(crate) fn game(limit: usize) -> Result<Vec<Pin>> {
    #[cfg(windows)]
    let allowed = os::allowed().ok_or_else(|| anyhow::anyhow!("cannot query CPU affinity"))?;
    #[cfg(unix)]
    let allowed = |_| true;
    let pins = choose(os::host(), allowed, limit);
    ensure!(!pins.is_empty(), "Turbo needs an available physical core");
    Ok(pins)
}

pub(crate) fn hold(pin: Pin) -> Result<()> {
    ensure!(
        os::hold(pin),
        "cannot pin Turbo rank to {pin:?}: {}",
        std::io::Error::last_os_error()
    );
    Ok(())
}

/// Linux threads inherit the spawning thread's affinity. A decoder belongs
/// to the game, so keep the process mask that preceded Turbo rank pinning.
#[cfg(target_os = "linux")]
pub(crate) fn game_affinity() -> impl Fn() + Send + Sync {
    // SAFETY: the kernel fills exactly this cpu_set_t on success. A pid of
    // zero addresses only the calling thread in both operations.
    let mut mask: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::cpu_set_t>();
    let captured = unsafe { libc::sched_getaffinity(0, size, &mut mask) == 0 };
    move || {
        if captured {
            // SAFETY: mask is the previously captured set. If restoration
            // fails the decoder still works on its inherited CPU.
            unsafe { libc::sched_setaffinity(0, size, &mask); }
        }
    }
}

#[cfg(windows)]
mod os {
    use super::{HostCore, Pin};
    use windows_sys::Win32::System::SystemInformation::{
        GROUP_AFFINITY, GetLogicalProcessorInformationEx, RelationProcessorCore,
        SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadGroupAffinity};

    /// Query restrictions without changing affinity. A process mask is
    /// group-relative, so never apply one group's bit numbers to another.
    pub fn allowed() -> Option<impl Fn(Pin) -> bool> {
        use windows_sys::Win32::System::SystemInformation::{
            CpuSetInformation, GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION,
            SYSTEM_CPU_SET_INFORMATION_ALLOCATED, SYSTEM_CPU_SET_INFORMATION_ALLOCATED_TO_TARGET_PROCESS,
        };
        use windows_sys::Win32::System::Threading::{
            GetActiveProcessorGroupCount, GetCurrentProcess, GetProcessAffinityMask, GetProcessDefaultCpuSets,
            GetProcessGroupAffinity,
        };
        // SAFETY: all calls query our own process. Size probes precede
        // variable-length reads and each record is checked before use.
        unsafe {
            let process = GetCurrentProcess();
            let mut n = GetActiveProcessorGroupCount();
            let mut groups = vec![0u16; n as usize];
            if GetProcessGroupAffinity(process, &mut n, groups.as_mut_ptr()) == 0 {
                return None;
            }
            groups.truncate(n as usize);
            let mut mask = usize::MAX;
            let mut system_mask = 0;
            if n == 1 && GetProcessAffinityMask(process, &mut mask, &mut system_mask) == 0 {
                return None;
            }
            let mut count = 0;
            GetProcessDefaultCpuSets(process, std::ptr::null_mut(), 0, &mut count);
            let mut ids = vec![0u32; count as usize];
            if count != 0 && GetProcessDefaultCpuSets(process, ids.as_mut_ptr(), count, &mut count) == 0 {
                return None;
            }
            ids.truncate(count as usize);
            let mut bytes = 0;
            GetSystemCpuSetInformation(std::ptr::null_mut(), 0, &mut bytes, process, 0);
            let mut data = vec![0u64; (bytes as usize).div_ceil(8)];
            if bytes == 0 || GetSystemCpuSetInformation(data.as_mut_ptr().cast(), bytes, &mut bytes, process, 0) == 0 {
                return None;
            }
            let mut masks = std::collections::HashMap::<u16, usize>::new();
            let mut at = 0;
            while at + size_of::<SYSTEM_CPU_SET_INFORMATION>() <= bytes as usize {
                let s = data
                    .as_ptr()
                    .byte_add(at)
                    .cast::<SYSTEM_CPU_SET_INFORMATION>()
                    .read_unaligned();
                if s.Size == 0 || s.Size as usize > bytes as usize - at {
                    return None;
                }
                at += s.Size as usize;
                if s.Type != CpuSetInformation {
                    continue;
                }
                let set = s.Anonymous.CpuSet;
                let flags = set.Anonymous1.AllFlags as u32;
                if flags & SYSTEM_CPU_SET_INFORMATION_ALLOCATED != 0
                    && flags & SYSTEM_CPU_SET_INFORMATION_ALLOCATED_TO_TARGET_PROCESS == 0
                {
                    continue;
                }
                if groups.contains(&set.Group) && (ids.is_empty() || ids.contains(&set.Id)) {
                    *masks.entry(set.Group).or_default() |= mask & (1usize << set.LogicalProcessorIndex);
                }
            }
            Some(move |pin| matches!(pin, Pin::Group(g, bit) if masks.get(&g).is_some_and(|m| m & bit != 0)))
        }
    }

    pub fn host() -> Vec<HostCore> {
        let mut bytes = 0u32;
        // SAFETY: with no buffer the call only says how long one must be.
        unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, std::ptr::null_mut(), &mut bytes) };
        if bytes == 0 {
            return Vec::new();
        }
        // (u64s: the records are aligned as a pointer is.)
        let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
        // SAFETY: a buffer of the length the system asked for.
        if unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, buffer.as_mut_ptr().cast(), &mut bytes) }
            == 0
        {
            return Vec::new();
        }
        let mut cores = Vec::new();
        let mut at = 0usize;
        // (A record is as long as it says, which for a core is less than the
        // structure's declared size: that is of the largest kind of record.)
        const CORE_BYTES: usize = std::mem::offset_of!(SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX, Anonymous)
            + size_of::<windows_sys::Win32::System::SystemInformation::PROCESSOR_RELATIONSHIP>();
        while at + CORE_BYTES <= bytes as usize {
            // SAFETY: the system wrote a record here, `Size` bytes long, and
            // a record of a core holds a `Processor` with one group at least.
            let (size, core) = unsafe {
                let record = buffer
                    .as_ptr()
                    .byte_add(at)
                    .cast::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>();
                let core = ((*record).Relationship == RelationProcessorCore).then(|| {
                    let p = &(*record).Anonymous.Processor;
                    (p.EfficiencyClass, p.GroupMask[0])
                });
                ((*record).Size as usize, core)
            };
            if let Some((class, group)) = core
                && group.Mask != 0
            {
                let first = 1usize << group.Mask.trailing_zeros();
                let siblings = (0..usize::BITS)
                    .map(|bit| 1usize << bit)
                    .filter(|&bit| group.Mask & bit != 0 && bit != first)
                    .map(|bit| Pin::Group(group.Group, bit))
                    .collect();
                cores.push(HostCore {
                    speed: class as u64,
                    pin: Pin::Group(group.Group, first),
                    siblings,
                });
            }
            if size == 0 {
                break;
            }
            at += size;
        }
        cores
    }

    pub fn hold(pin: Pin) -> bool {
        let Pin::Group(group, mask) = pin;
        let affinity = GROUP_AFFINITY {
            Mask: mask,
            Group: group,
            Reserved: [0; 3],
        };
        // SAFETY: the calling thread, and a group and mask the system gave.
        unsafe { SetThreadGroupAffinity(GetCurrentThread(), &affinity, std::ptr::null_mut()) != 0 }
    }
}
#[cfg(target_os = "linux")]
mod os {
    use super::{HostCore, Pin};

    fn read(cpu: usize, what: &str) -> Option<String> {
        std::fs::read_to_string(format!("/sys/devices/system/cpu/cpu{cpu}/{what}"))
            .ok()
            .map(|s| s.trim().to_string())
    }

    /// The numbers of a list as the kernel writes one: "0-3,8,10-11".
    fn list(text: &str) -> Vec<usize> {
        let mut out = Vec::new();
        for part in text.trim().split(',').filter(|p| !p.is_empty()) {
            let (a, b) = part.split_once('-').unwrap_or((part, part));
            if let (Ok(a), Ok(b)) = (a.trim().parse::<usize>(), b.trim().parse::<usize>()) {
                out.extend(a..=b);
            }
        }
        out
    }

    pub fn host() -> Vec<HostCore> {
        // The logical processors this process may run on (a taskset is the
        // user's word on which cores the console has).
        // SAFETY: a set of the size given, which the call fills in.
        let allowed: Vec<usize> = unsafe {
            let mut set: libc::cpu_set_t = std::mem::zeroed();
            if libc::sched_getaffinity(0, size_of::<libc::cpu_set_t>(), &mut set) != 0 {
                return Vec::new();
            }
            (0..libc::CPU_SETSIZE as usize)
                .filter(|&n| libc::CPU_ISSET(n, &set))
                .collect()
        };
        // An x86 hybrid's efficiency cores, where the kernel lists them.
        let atoms = std::fs::read_to_string("/sys/devices/cpu_atom/cpus")
            .map(|s| list(&s))
            .unwrap_or_default();
        // One of each physical core's logical processors, with what the
        // host says of its speed: an Arm's capacity, and its part number.
        // A core's other logical processors are its siblings.
        let mut seen = Vec::new();
        let mut found = Vec::new();
        let mut siblings: Vec<Vec<Pin>> = Vec::new();
        for &cpu in &allowed {
            let core = (read(cpu, "topology/physical_package_id"), read(cpu, "topology/core_id"));
            if core.1.is_none() && allowed.len() > 1 {
                return Vec::new();
            }
            if let Some(first) = seen.iter().position(|c| *c == core) {
                siblings[first].push(Pin::Logical(cpu));
                continue;
            }
            seen.push(core);
            siblings.push(Vec::new());
            let capacity = read(cpu, "cpu_capacity")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let part = read(cpu, "regs/identification/midr_el1")
                .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
                .map(|midr| midr >> 4 & 0xFFF);
            found.push((cpu, capacity, part));
        }
        // Arm's little cores by their part numbers (Cortex-A53, A55, A510,
        // A520), for a kernel whose capacities all read the same.
        const LITTLE: [u64; 4] = [0xD03, 0xD05, 0xD46, 0xD80];
        let by_capacity = found.iter().any(|f| f.1 != found[0].1);
        found
            .iter()
            .zip(siblings)
            .map(|(&(cpu, capacity, part), siblings)| {
                let speed = if by_capacity {
                    capacity
                } else if atoms.contains(&cpu) || part.is_some_and(|p| LITTLE.contains(&p)) {
                    0
                } else {
                    1
                };
                HostCore {
                    speed,
                    pin: Pin::Logical(cpu),
                    siblings,
                }
            })
            .collect()
    }

    pub fn hold(Pin::Logical(cpu): Pin) -> bool {
        // SAFETY: cpu came from sched_getaffinity, pid 0 is this thread.
        unsafe {
            let mut set = std::mem::zeroed();
            libc::CPU_SET(cpu, &mut set);
            libc::sched_setaffinity(0, size_of::<libc::cpu_set_t>(), &set) == 0
        }
    }
}

// macOS schedules work across its performance and efficiency cores. A
// rank is an independent thread, not a promise of hard CPU affinity.
#[cfg(target_os = "macos")]
mod os {
    use super::*;
    pub fn host() -> Vec<HostCore> {
        (0..std::thread::available_parallelism().map_or(1, usize::from))
            .map(|i| HostCore { speed: 1, pin: Pin::Scheduled(i), siblings: vec![] })
            .collect()
    }

    pub fn hold(_: Pin) -> bool {
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, priority: i32) -> i32;
        }
        // QOS_CLASS_USER_INITIATED, on the calling rank only.
        unsafe { pthread_set_qos_class_self_np(0x19, 0) == 0 }
    }
}

#[test]
fn one_slot_per_allowed_core_and_one_spare_above_four() {
    #[cfg(windows)]
    let pin = |i| Pin::Group(0, 1usize << i);
    #[cfg(target_os = "linux")]
    let pin = Pin::Logical;
    #[cfg(target_os = "macos")]
    let pin = Pin::Scheduled;
    let host = |n: usize| {
        (0..n)
            .map(|i| HostCore {
                speed: i as u64,
                pin: pin(i),
                siblings: vec![pin(i + 8)],
            })
            .collect()
    };
    assert_eq!(choose(host(2), |_| true, 64), [pin(1), pin(0)]);
    assert_eq!(choose(host(5), |p| p != pin(3), 64), [pin(4), pin(11), pin(2), pin(1)]);
    assert_eq!(
        choose(host(5), |p| p != pin(3) && p != pin(11), 64),
        [pin(4), pin(2), pin(1), pin(0)]
    );
    assert_eq!(choose(host(4), |_| true, 2), [pin(3), pin(2)]);
}
