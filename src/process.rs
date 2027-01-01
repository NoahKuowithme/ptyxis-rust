// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Ptyxis Rust contributors

//! Foreground-process tracking for the superuser/remote window scarf.
//!
//! Upstream Ptyxis denotes sudo and SSH in the headerbar through
//! efficient foreground process tracking in its agent. This rewrite has
//! no agent, so it polls /proc for the focused pane: the shell's
//! controlling terminal reports the foreground process group (tpgid in
//! /proc/<shell>/stat), and every process in that group is classified.
//! A root effective uid anywhere in the foreground group means a
//! superuser command is running (sudo itself, or the apt/topgrade child
//! it spawned in the same group); an ssh/mosh/telnet process means a
//! remote session. Background jobs are in other process groups and do
//! not trigger the scarf.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scarf {
    Normal,
    Superuser,
    Remote,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcStat {
    pub pid: i32,
    pub comm: String,
    pub ppid: i32,
    pub pgrp: i32,
    /// Foreground process group of the controlling terminal, -1 if none.
    pub tpgid: i32,
    /// Process start time (field 22, clock ticks since boot); with the
    /// pid it identifies one process incarnation across pid reuse.
    pub starttime: u64,
}

/// Borrowing view of one /proc/<pid>/stat line: the poll path parses
/// this twice a second per window, so it must not allocate.
pub struct StatFields<'a> {
    pub comm: &'a str,
    pub ppid: i32,
    pub pgrp: i32,
    pub tpgid: i32,
    pub starttime: u64,
}

/// Parse one /proc/<pid>/stat line. comm is parenthesized and may itself
/// contain spaces and parentheses, so fields are split after the last ')'.
pub fn parse_stat_fields(text: &str) -> Option<StatFields<'_>> {
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    let comm = &text[open + 1..close];
    // After comm: state ppid pgrp session tty_nr tpgid flags minflt
    // cminflt majflt cmajflt utime stime cutime cstime priority nice
    // num_threads itrealvalue starttime ...
    // Iterator only: this runs on the poll path, avoid a Vec per process.
    let mut fields = text[close + 1..].split_whitespace();
    let _state = fields.next()?;
    let ppid = fields.next()?.parse().ok()?;
    let pgrp = fields.next()?.parse().ok()?;
    let _session = fields.next()?;
    let _tty_nr = fields.next()?;
    let tpgid = fields.next()?.parse().ok()?;
    // Skip flags..itrealvalue (13 fields) to starttime. Short synthetic
    // lines in tests may end earlier; starttime is then 0.
    let starttime = fields
        .nth(13)
        .and_then(|field| field.parse().ok())
        .unwrap_or(0);
    Some(StatFields {
        comm,
        ppid,
        pgrp,
        tpgid,
        starttime,
    })
}

pub fn parse_stat(text: &str) -> Option<ProcStat> {
    let open = text.find('(')?;
    let pid: i32 = text[..open].trim().parse().ok()?;
    let fields = parse_stat_fields(text)?;
    Some(ProcStat {
        pid,
        comm: fields.comm.to_string(),
        ppid: fields.ppid,
        pgrp: fields.pgrp,
        tpgid: fields.tpgid,
        starttime: fields.starttime,
    })
}

/// Effective uid from /proc/<pid>/status ("Uid:\treal\teffective\t...").
pub fn parse_status_euid(text: &str) -> Option<u32> {
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            let mut parts = rest.split_whitespace();
            let _real = parts.next()?;
            return parts.next()?.parse().ok();
        }
    }
    None
}

const REMOTE_COMMANDS: &[&str] = &["ssh", "mosh", "mosh-client", "telnet", "rlogin"];
const SUPERUSER_COMMANDS: &[&str] = &["sudo", "sudo-rs", "doas", "pkexec", "su"];

/// Classify one foreground process. comm is truncated to 15 bytes by
/// the kernel; compare as-is.
pub fn classify_comm(comm: &str, euid: Option<u32>) -> Scarf {
    if euid == Some(0) || SUPERUSER_COMMANDS.contains(&comm) {
        Scarf::Superuser
    } else if REMOTE_COMMANDS.contains(&comm) {
        Scarf::Remote
    } else {
        Scarf::Normal
    }
}

/// Classify the foreground process group from (comm, euid) pairs.
/// Superuser wins over remote (sudo ssh is still a local root process).
pub fn classify(foreground: &[(String, Option<u32>)]) -> Scarf {
    let mut remote = false;
    for (comm, euid) in foreground {
        match classify_comm(comm, *euid) {
            Scarf::Superuser => return Scarf::Superuser,
            Scarf::Remote => remote = true,
            Scarf::Normal => {}
        }
    }
    if remote {
        Scarf::Remote
    } else {
        Scarf::Normal
    }
}

/// Read a small /proc file into a caller-provided stack buffer and
/// return it as text. The 500ms poll must not allocate a String (and a
/// formatted path) per read: at idle that was two allocations plus two
/// file reads per window per poll, forever. Files longer than the
/// buffer are truncated, which is safe for stat/status (the fields we
/// parse sit at the front); the children list keeps read_to_string.
fn read_proc<'a>(pid: i32, suffix: &str, buffer: &'a mut [u8]) -> Option<&'a str> {
    use std::io::{Read, Write};
    let mut path = [0u8; 64];
    let mut cursor: &mut [u8] = &mut path;
    write!(cursor, "/proc/{pid}/{suffix}").ok()?;
    let path_len = 64 - cursor.len();
    let path = std::str::from_utf8(&path[..path_len]).ok()?;
    let mut file = std::fs::File::open(path).ok()?;
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(_) => return None,
        }
    }
    std::str::from_utf8(&buffer[..filled]).ok()
}

fn read_euid(pid: i32, buffer: &mut [u8]) -> Option<u32> {
    read_proc(pid, "status", buffer).and_then(parse_status_euid)
}

/// Cache for the idle-shell case, the overwhelmingly common poll: the
/// shell itself is the foreground group, so its scarf only depends on
/// its comm and euid, which cannot change without an exec (comm and/or
/// starttime key change) or a new shell (pid/starttime change). A hit
/// costs one stat read and no status read, no allocation.
#[derive(Debug, Default)]
pub struct ScarfCache {
    shell_pid: i32,
    starttime: u64,
    comm: String,
    scarf: Scarf,
}

impl Default for Scarf {
    fn default() -> Self {
        Scarf::Normal
    }
}

/// Scarf state for a pane whose shell (or custom command) is `shell_pid`.
/// Returns Normal on any /proc failure so a vanished process never
/// leaves the header stuck red.
pub fn scarf_for_shell(shell_pid: i32) -> Scarf {
    scarf_for_shell_cached(shell_pid, &mut ScarfCache::default())
}

pub fn scarf_for_shell_cached(shell_pid: i32, cache: &mut ScarfCache) -> Scarf {
    let mut buffer = [0u8; 4096];
    let Some(shell) = read_proc(shell_pid, "stat", &mut buffer).and_then(parse_stat_fields) else {
        return Scarf::Normal;
    };
    let (comm, pgrp, tpgid, starttime) = (shell.comm, shell.pgrp, shell.tpgid, shell.starttime);
    if tpgid <= 0 {
        return Scarf::Normal;
    }
    // Idle shell: the foreground group is the shell itself. Only a root
    // shell counts as superuser then.
    if tpgid == pgrp {
        if cache.shell_pid == shell_pid && cache.starttime == starttime && cache.comm == comm {
            return cache.scarf;
        }
        // A superuser command name needs no euid read at all.
        let scarf = if SUPERUSER_COMMANDS.contains(&comm) {
            Scarf::Superuser
        } else {
            // Separate buffer: `comm` borrows the stat buffer.
            let mut status_buffer = [0u8; 4096];
            classify_comm(comm, read_euid(shell_pid, &mut status_buffer))
        };
        cache.shell_pid = shell_pid;
        cache.starttime = starttime;
        cache.comm.clear();
        cache.comm.push_str(comm);
        cache.scarf = scarf;
        return scarf;
    }
    // Walk only the shell's descendant tree instead of scanning all of
    // /proc every poll: foreground-group members are descendants of the
    // shell (sudo/apt/ssh chains included). The tpgid leader is seeded
    // too in case it was reparented. Bounded BFS with early exit on
    // superuser, so a busy system costs a handful of reads, not
    // hundreds. Children come from /proc/<pid>/task/<pid>/children.
    let mut remote = false;
    let mut queue: Vec<i32> = vec![tpgid, shell_pid];
    let mut seen: Vec<i32> = Vec::new();
    while let Some(pid) = queue.pop() {
        if seen.len() >= 64 || seen.contains(&pid) {
            continue;
        }
        seen.push(pid);
        if pid != shell_pid {
            let mut stat_buffer = [0u8; 4096];
            if let Some(stat) = read_proc(pid, "stat", &mut stat_buffer).and_then(parse_stat_fields)
            {
                if stat.pgrp == tpgid {
                    // Superuser command names classify without a
                    // status read; everything else needs the euid to
                    // catch root children (apt under sudo).
                    let scarf = if SUPERUSER_COMMANDS.contains(&stat.comm) {
                        Scarf::Superuser
                    } else {
                        classify_comm(stat.comm, read_euid(pid, &mut buffer))
                    };
                    match scarf {
                        Scarf::Superuser => return Scarf::Superuser,
                        Scarf::Remote => remote = true,
                        Scarf::Normal => {}
                    }
                }
            }
        }
        if let Ok(children) = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")) {
            queue.extend(
                children
                    .split_whitespace()
                    .filter_map(|child| child.parse::<i32>().ok()),
            );
        }
    }
    if remote {
        Scarf::Remote
    } else {
        Scarf::Normal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stat_with_spaces_and_parens_in_comm() {
        let stat =
            parse_stat("1234 (my (weird) proc) S 1000 1234 1234 34816 5678 4194304 100 0").unwrap();
        assert_eq!(stat.pid, 1234);
        assert_eq!(stat.comm, "my (weird) proc");
        assert_eq!(stat.ppid, 1000);
        assert_eq!(stat.pgrp, 1234);
        assert_eq!(stat.tpgid, 5678);
        assert!(parse_stat("garbage").is_none());
        assert!(parse_stat("1 (x) S 0").is_none());
    }

    #[test]
    fn parses_effective_uid() {
        assert_eq!(
            parse_status_euid("Name:\tsudo\nUid:\t1000\t0\t0\t0\nGid:\t1000\t0\t0\t0\n"),
            Some(0)
        );
        assert_eq!(
            parse_status_euid("Uid:\t1000\t1000\t1000\t1000\n"),
            Some(1000)
        );
        assert_eq!(parse_status_euid("Name:\tx\n"), None);
    }

    fn group(items: &[(&str, Option<u32>)]) -> Vec<(String, Option<u32>)> {
        items
            .iter()
            .map(|(comm, euid)| (comm.to_string(), *euid))
            .collect()
    }

    #[test]
    fn classifies_sudo_and_its_root_children() {
        // sudo prompting for a password: sudo itself runs as root.
        assert_eq!(classify(&group(&[("sudo", Some(0))])), Scarf::Superuser);
        // topgrade -> sudo -> apt: apt is root in the same fg group.
        assert_eq!(
            classify(&group(&[
                ("topgrade", Some(1000)),
                ("sudo", Some(0)),
                ("apt", Some(0)),
            ])),
            Scarf::Superuser
        );
        // Even if status is unreadable, the command name denotes sudo.
        assert_eq!(classify(&group(&[("sudo", None)])), Scarf::Superuser);
        // Root shell at idle.
        assert_eq!(classify(&group(&[("zsh", Some(0))])), Scarf::Superuser);
    }

    #[test]
    fn classifies_remote_and_normal() {
        assert_eq!(classify(&group(&[("ssh", Some(1000))])), Scarf::Remote);
        assert_eq!(
            classify(&group(&[("mosh-client", Some(1000))])),
            Scarf::Remote
        );
        assert_eq!(classify(&group(&[("zsh", Some(1000))])), Scarf::Normal);
        assert_eq!(classify(&group(&[("vim", Some(1000))])), Scarf::Normal);
        assert_eq!(classify(&[]), Scarf::Normal);
        // sudo wins over ssh.
        assert_eq!(
            classify(&group(&[("ssh", Some(1000)), ("sudo", Some(0))])),
            Scarf::Superuser
        );
    }

    #[test]
    fn parses_starttime_field() {
        // fields after tpgid: flags minflt cminflt majflt cmajflt utime
        // stime cutime cstime priority nice num_threads itrealvalue
        // starttime
        let stat =
            parse_stat("42 (zsh) S 1 42 42 34816 42 4194304 100 0 0 0 10 5 0 0 20 0 1 0 987654")
                .unwrap();
        assert_eq!(stat.starttime, 987654);
        assert_eq!(stat.tpgid, 42);
        // Short lines still parse, starttime defaults to 0.
        assert_eq!(
            parse_stat("42 (zsh) S 1 42 42 34816 42").unwrap().starttime,
            0
        );
    }

    #[test]
    fn scarf_cache_reuses_idle_result() {
        // Our own process: whatever it classifies as, a second cached
        // call must agree, and a missing pid must not poison the cache
        // into reporting superuser afterwards.
        let mut cache = ScarfCache::default();
        let pid = std::process::id() as i32;
        let first = scarf_for_shell_cached(pid, &mut cache);
        assert_eq!(scarf_for_shell_cached(pid, &mut cache), first);
        assert_eq!(scarf_for_shell_cached(-1, &mut cache), Scarf::Normal);
        assert_ne!(scarf_for_shell_cached(pid, &mut cache), Scarf::Superuser);
    }

    #[test]
    fn scarf_for_missing_shell_is_normal() {
        assert_eq!(scarf_for_shell(-1), Scarf::Normal);
        assert_eq!(scarf_for_shell(i32::MAX), Scarf::Normal);
        // Our own process has no controlling terminal foreground group
        // pointing at sudo; it must not report superuser.
        assert_ne!(scarf_for_shell(std::process::id() as i32), Scarf::Superuser);
    }
}
