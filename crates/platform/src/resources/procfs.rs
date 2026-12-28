//! Parsers for the Linux `/proc` files the resource monitor reads.
//!
//! Pure text parsing, compiled on Linux and for tests everywhere, so the
//! formats are checked on fixtures on every platform. Formats follow the
//! man pages proc_pid_stat(5), proc_stat(5), proc_pid_status(5) and
//! proc_meminfo(5) (<https://man7.org/linux/man-pages/man5/proc.5.html>).

use super::memory::kib_to_bytes;

/// `utime + stime` of `/proc/self/stat`, in clock ticks (USER_HZ).
///
/// Field 2 (`comm`) is in parentheses and may itself contain spaces and
/// `)`, so fields are counted from the last `)`. `utime` and `stime` are
/// fields 14 and 15. Per proc_pid_stat(5), `utime` already includes guest
/// time.
pub(crate) fn self_stat_cpu_ticks(stat: &str) -> Option<u64> {
    let after_comm = &stat[stat.rfind(')')? + 1..];
    // The first field after `comm` is field 3 (`state`).
    let mut fields = after_comm.split_ascii_whitespace().skip(14 - 3);
    let utime: u64 = fields.next()?.parse().ok()?;
    let stime: u64 = fields.next()?.parse().ok()?;
    utime.checked_add(stime)
}

/// Page faults of the process, with and without a read from the disk:
/// `minflt + majflt`, fields 10 and 12 of `/proc/self/stat`.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn self_stat_page_faults(stat: &str) -> Option<u64> {
    let after_comm = &stat[stat.rfind(')')? + 1..];
    let mut fields = after_comm.split_ascii_whitespace().skip(10 - 3);
    let minor: u64 = fields.next()?.parse().ok()?;
    let major: u64 = fields.nth(1)?.parse().ok()?;
    minor.checked_add(major)
}

/// Aggregate CPU time of `/proc/stat`, in clock ticks (USER_HZ).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StatCpu {
    /// user + nice + system + idle + iowait + irq + softirq + steal.
    pub total: u64,
    /// idle + iowait.
    pub idle: u64,
}

/// The aggregate `cpu` line of `/proc/stat`.
///
/// `guest` and `guest_nice` are left out of the total because they are
/// already in it: `account_guest_time` in the kernel's
/// `kernel/sched/cputime.c`
/// (<https://github.com/torvalds/linux/blob/master/kernel/sched/cputime.c>)
/// adds guest time to `CPUTIME_USER` (or `CPUTIME_NICE` for a niced task)
/// as well as to `CPUTIME_GUEST` (or `CPUTIME_GUEST_NICE`), just as
/// proc_pid_stat(5) documents that a task's `utime` includes its guest
/// time. Fields missing on old kernels count as zero; at least
/// `user nice system idle` must be present.
pub(crate) fn stat_cpu(stat: &str) -> Option<StatCpu> {
    let line = stat
        .lines()
        .find(|line| line.split_ascii_whitespace().next() == Some("cpu"))?;
    let mut values = [0_u64; 8];
    let mut present = 0;
    for (slot, field) in values.iter_mut().zip(line.split_ascii_whitespace().skip(1)) {
        *slot = field.parse().ok()?;
        present += 1;
    }
    if present < 4 {
        return None;
    }
    let [user, nice, system, idle, iowait, irq, softirq, steal] = values;
    let total = [nice, system, idle, iowait, irq, softirq, steal]
        .into_iter()
        .try_fold(user, u64::checked_add)?;
    Some(StatCpu {
        total,
        idle: idle.checked_add(iowait)?,
    })
}

/// Anonymous private memory of the process, resident or swapped:
/// `RssAnon + VmSwap` of `/proc/self/status`, in bytes.
///
/// `None` when `RssAnon` is missing (kernels before 4.5). A missing
/// `VmSwap` counts as zero. proc_pid_status(5) notes these values are
/// updated asynchronously and may be slightly stale.
pub(crate) fn status_private_bytes(status: &str) -> Option<u64> {
    let rss_anon = kib_field(status, "RssAnon:")?;
    let swap = kib_field(status, "VmSwap:").unwrap_or(0);
    kib_to_bytes(rss_anon.checked_add(swap)?)
}

/// Resident memory of the process, shared pages included: `VmRSS` of
/// `/proc/self/status`, in bytes. `None` when the line is missing.
pub(crate) fn status_resident_bytes(status: &str) -> Option<u64> {
    kib_to_bytes(kib_field(status, "VmRSS:")?)
}

/// `MemTotal` and `MemAvailable` of `/proc/meminfo`, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct MemInfo {
    /// Usable RAM: physical RAM minus reserved bits and the kernel binary
    /// (proc_meminfo(5)), not the installed amount.
    pub total: Option<u64>,
    /// Estimate of memory available for new work (Linux 3.14+).
    pub available: Option<u64>,
}

pub(crate) fn meminfo(meminfo: &str) -> MemInfo {
    MemInfo {
        total: kib_field(meminfo, "MemTotal:").and_then(kib_to_bytes),
        available: kib_field(meminfo, "MemAvailable:").and_then(kib_to_bytes),
    }
}

/// The value of a `Key:   1234 kB` line.
fn kib_field(text: &str, key: &str) -> Option<u64> {
    let line = text.lines().find_map(|line| line.strip_prefix(key))?;
    let value = line.trim().strip_suffix("kB")?.trim_end();
    value.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_faults_are_both_kinds_of_this_process_only() {
        let stat = "77 (a) prog) R 1 77 77 0 -1 0 1200 9 34 8 5 6 0 0 20 0 1 0 1 1 1";
        assert_eq!(self_stat_page_faults(stat), Some(1234));
        assert_eq!(self_stat_page_faults("77 (prog) R 1"), None);
    }

    #[test]
    fn self_stat_survives_a_comm_with_spaces_and_parentheses() {
        // Fields 3.. : state ppid pgrp session tty_nr tpgid flags minflt
        // cminflt majflt cmajflt utime(14) stime(15) cutime cstime ...
        let stat = "4242 (my ) (prog x) S 1 4242 4242 0 -1 4194560 1200 0 3 0 \
                    250 75 9 4 20 0 12 0 123456 456789 789 18446744073709551615";
        assert_eq!(self_stat_cpu_ticks(stat), Some(325));
    }

    #[test]
    fn self_stat_rejects_truncated_input() {
        assert_eq!(self_stat_cpu_ticks("4242 (prog) S 1 2"), None);
        assert_eq!(self_stat_cpu_ticks("no parenthesis at all"), None);
        assert_eq!(
            self_stat_cpu_ticks("1 (p) S 1 1 1 0 -1 0 0 0 0 0 x 5"),
            None
        );
    }

    #[test]
    fn stat_cpu_sums_user_to_steal_and_skips_guest() {
        let stat = "cpu  100 20 30 400 50 6 7 8 900 1000\n\
                    cpu0 50 10 15 200 25 3 3 4 450 500\n\
                    intr 12345\n";
        assert_eq!(
            stat_cpu(stat),
            Some(StatCpu {
                total: 100 + 20 + 30 + 400 + 50 + 6 + 7 + 8,
                idle: 400 + 50,
            })
        );
    }

    #[test]
    fn stat_cpu_accepts_old_kernels_without_trailing_fields() {
        assert_eq!(
            stat_cpu("cpu 10 0 5 85\n"),
            Some(StatCpu {
                total: 100,
                idle: 85,
            })
        );
        assert_eq!(stat_cpu("cpu 10 0 5\n"), None);
        assert_eq!(stat_cpu("cpu0 10 0 5 85\n"), None);
        assert_eq!(stat_cpu("cpu 10 x 5 85\n"), None);
    }

    #[test]
    fn status_private_is_rss_anon_plus_swap() {
        let status = "Name:\tprog\nVmRSS:\t  9000 kB\nRssAnon:\t    2048 kB\n\
                      RssFile:\t 6000 kB\nVmSwap:\t      16 kB\n";
        assert_eq!(status_private_bytes(status), Some((2048 + 16) * 1024));
        let no_swap = "RssAnon:\t    2048 kB\n";
        assert_eq!(status_private_bytes(no_swap), Some(2048 * 1024));
    }

    #[test]
    fn status_resident_is_vm_rss() {
        let status = "Name:\tprog\nVmRSS:\t  9000 kB\nRssAnon:\t    2048 kB\n";
        assert_eq!(status_resident_bytes(status), Some(9000 * 1024));
        assert_eq!(status_resident_bytes("RssAnon:\t 2048 kB\n"), None);
    }

    #[test]
    fn status_private_is_none_before_linux_4_5() {
        let old = "Name:\tprog\nVmRSS:\t  9000 kB\nVmSwap:\t 0 kB\n";
        assert_eq!(status_private_bytes(old), None);
    }

    #[test]
    fn meminfo_reads_total_and_available() {
        let text = "MemTotal:       32768000 kB\nMemFree:         1000000 kB\n\
                    MemAvailable:   20000000 kB\nBuffers:          100 kB\n";
        assert_eq!(
            meminfo(text),
            MemInfo {
                total: Some(32_768_000 * 1024),
                available: Some(20_000_000 * 1024),
            }
        );
    }

    #[test]
    fn meminfo_without_mem_available_before_linux_3_14() {
        let text = "MemTotal:       32768000 kB\nMemFree:         1000000 kB\n";
        assert_eq!(
            meminfo(text),
            MemInfo {
                total: Some(32_768_000 * 1024),
                available: None,
            }
        );
    }
}
