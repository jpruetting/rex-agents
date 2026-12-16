use std::{
    fs::{File, OpenOptions},
    io::IsTerminal,
    os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
};

// tcgetpgrp on a non-controlling terminal returns ENOTTY on Linux and macOS.
// Both kernels expose the controlling device and its foreground group together
// in the process snapshot, independently of redirected standard streams.
#[derive(PartialEq)]
struct Process {
    pid: i32,
    parent: i32,
    started: u64,
    group: i32,
    device: Option<u32>,
    foreground: i32,
}

#[cfg(target_os = "linux")]
fn process(pid: i32) -> Option<Process> {
    let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    // Field 2 (comm) may contain parentheses, spaces and non-UTF-8 bytes.
    let end = stat.iter().rposition(|&b| b == b')')?;
    let mut fields = std::str::from_utf8(&stat[end + 1..])
        .ok()?
        .split_ascii_whitespace();
    let parent = fields.nth(1)?.parse().ok()?; // 4: ppid
    let group = fields.next()?.parse().ok()?;
    let device = fields.nth(1)?.parse::<i32>().ok()? as u32; // 7: tty_nr
    let foreground = fields.next()?.parse().ok()?; // 8: tpgid
    let started = fields.nth(13)?.parse().ok()?; // 22: starttime
    Some(Process {
        pid,
        parent,
        started,
        group,
        device: (device != 0).then_some(device),
        foreground,
    })
}

#[cfg(target_os = "macos")]
fn process(pid: i32) -> Option<Process> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: the buffer is sized for PROC_PIDTBSDINFO and only read after
    // the kernel has returned the complete structure.
    let info = unsafe {
        if libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        ) != size
        {
            return None;
        }
        info.assume_init()
    };
    (info.pbi_pid == pid as u32).then_some(Process {
        pid,
        parent: info.pbi_ppid as i32,
        started: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
        group: info.pbi_pgid as i32,
        device: (info.e_tdev != u32::MAX).then_some(info.e_tdev),
        foreground: info.e_tpgid as i32,
    })
}

pub struct Terminal {
    tty: File,
    processes: Vec<Process>,
}

impl Terminal {
    // A parent may exit, change foreground groups or lose its terminal while
    // the caller waits for the state lock. Never reopen a saved device name.
    pub(super) fn recheck(&mut self) -> Option<&mut File> {
        self.processes
            .iter()
            .all(|p| process(p.pid).as_ref() == Some(p))
            .then_some(&mut self.tty)
    }
}

fn ancestry() -> Option<Vec<Process>> {
    let caller = process(std::process::id() as i32)?;
    if caller.device.is_some() {
        return None;
    }
    let mut processes = vec![caller];
    for _ in 0..32 {
        let parent = processes.last()?.parent;
        if parent <= 1 {
            return None;
        }
        let ancestor = process(parent)?;
        // Stop at the first attached ancestor, even if it belongs to another pane.
        let attached = ancestor.device.is_some();
        processes.push(ancestor);
        if attached {
            return Some(processes);
        }
    }
    None
}

pub(super) fn open(id: &super::Identity) -> Option<Terminal> {
    // A session leader can switch terminals without changing PID or group.
    // Snapshot its device before asking Rex, and recheck it before writing.
    let mut processes = ancestry()?;
    let ancestor = processes.last()?;
    let device = ancestor.device?;
    if ancestor.group <= 0 || ancestor.group != ancestor.foreground {
        return None;
    }
    let pid = super::foreground_pid(id).ok()?;
    let foreground = process(pid)?;
    if foreground.device != ancestor.device
        || foreground.group != ancestor.group
        || foreground.foreground != ancestor.group
    {
        return None;
    }
    if pid != ancestor.pid {
        processes.push(foreground);
    }
    #[cfg(target_os = "linux")]
    let path = format!("/dev/pts/{}", libc::minor(device.into()));
    #[cfg(target_os = "macos")]
    let path = format!("/dev/ttys{:03}", libc::minor(device as i32));
    let tty = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let meta = tty.metadata().ok()?;
    if !meta.file_type().is_char_device() || meta.rdev() != u64::from(device) || !tty.is_terminal()
    {
        return None;
    }
    // Different devpts mounts can assign the same device number. Match an
    // open node, including descriptors the shell saved while redirecting I/O.
    #[cfg(target_os = "linux")]
    if !std::fs::read_dir(format!("/proc/{pid}/fd"))
        .ok()?
        .take(64)
        .flatten()
        .any(|fd| {
            std::fs::metadata(fd.path())
                .is_ok_and(|m| m.dev() == meta.dev() && m.ino() == meta.ino())
        })
    {
        return None;
    }
    Some(Terminal { tty, processes })
}
