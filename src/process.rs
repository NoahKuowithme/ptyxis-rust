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
}

/// Parse one /proc/<pid>/stat line. comm is parenthesized and may itself
/// contain spaces and parentheses, so fields are split after the last ')'.
pub fn parse_stat(text: &str) -> Option<ProcStat> {
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    let pid: i32 = text[..open].trim().parse().ok()?;
    let comm = text[open + 1..close].to_string();
    // After comm: state ppid pgrp session tty_nr tpgid ...
    // Iterator only: this runs on the poll path, avoid a Vec per process.
    let mut fields = text[close + 1..].split_whitespace();
    let _state = fields.next()?;
    let ppid = fields.next()?.parse().ok()?;
    let pgrp = fields.next()?.parse().ok()?;
    let _session = fields.next()?;
    let _tty_nr = fields.next()?;
    let tpgid = fields.next()?.parse().ok()?;
    Some(ProcStat { pid, comm, ppid, pgrp, tpgid })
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

/// Classify the foreground process group from (comm, euid) pairs.
/// Superuser wins over remote (sudo ssh is still a local root process).
pub fn classify(foreground: &[(String, Option<u32>)]) -> Scarf {
    let mut remote = false;
    for (comm, euid) in foreground {
        // comm is truncated to 15 bytes by the kernel; compare as-is.
        if *euid == Some(0) || SUPERUSER_COMMANDS.contains(&comm.as_str()) {
            return Scarf::Superuser;
        }
        if REMOTE_COMMANDS.contains(&comm.as_str()) {
            remote = true;
        }
    }
    if remote {
        Scarf::Remote
    } else {
        Scarf::Normal
    }
}

fn read_stat(pid: i32) -> Option<ProcStat> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    parse_stat(&text)
}

/// Scarf state for a pane whose shell (or custom command) is `shell_pid`.
/// Returns Normal on any /proc failure so a vanished process never
/// leaves the header stuck red.
pub fn scarf_for_shell(shell_pid: i32) -> Scarf {
    let Some(shell) = read_stat(shell_pid) else {
        return Scarf::Normal;
    };
    let tpgid = shell.tpgid;
    if tpgid <= 0 {
        return Scarf::Normal;
    }
    // Idle shell: the foreground group is the shell itself. Only a root
    // shell counts as superuser then; scanning would also work but this
    // is the common case and stays one status read.
    if tpgid == shell.pgrp {
        let euid = std::fs::read_to_string(format!("/proc/{shell_pid}/status"))
            .ok()
            .and_then(|text| parse_status_euid(&text));
        return classify(&[(shell.comm.clone(), euid)]);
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
            if let Some(stat) = read_stat(pid) {
                if stat.pgrp == tpgid {
                    let euid = std::fs::read_to_string(format!("/proc/{pid}/status"))
                        .ok()
                        .and_then(|text| parse_status_euid(&text));
                    match classify(&[(stat.comm, euid)]) {
                        Scarf::Superuser => return Scarf::Superuser,
                        Scarf::Remote => remote = true,
                        Scarf::Normal => {}
                    }
                }
            }
        }
        if let Ok(children) =
            std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))
        {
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
    fn scarf_for_missing_shell_is_normal() {
        assert_eq!(scarf_for_shell(-1), Scarf::Normal);
        assert_eq!(scarf_for_shell(i32::MAX), Scarf::Normal);
        // Our own process has no controlling terminal foreground group
        // pointing at sudo; it must not report superuser.
        assert_ne!(scarf_for_shell(std::process::id() as i32), Scarf::Superuser);
    }
}
