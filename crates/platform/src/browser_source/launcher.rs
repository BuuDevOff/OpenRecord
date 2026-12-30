//! Starting a page's process on Linux and macOS (ADR-0399).
//!
//! The process gets an empty environment, its two pipes and nothing else,
//! and leads a process group of its own: ending the page ends the group,
//! so the browser it started goes with it.
//!
//! What Windows holds in a job object has no equivalent every Linux or
//! macOS has for a program without rights:
//!
//! - **memory**: on Linux the memory of the group's processes is added up
//!   once a second, and the group is ended past its limit; a page can take
//!   more for that second. On macOS it is not watched here: the system's
//!   web view runs a page in processes of its own, which WebKit limits.
//! - **processor**: not limited. The browser runs at a lower priority on
//!   Linux.

use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_process::{
    LimitHit, PluginChild, PluginLaunch, PluginLauncher, PluginPipes,
};
use rustix::process::{kill_process_group, waitid, Pid, Signal, WaitId, WaitIdOptions};

/// How long a process whose pipe closed has to end its browser itself,
/// which then removes what it keeps.
const LAST_WORDS: Duration = Duration::from_secs(3);

/// How often a process that is ending is looked at.
const LOOK: Duration = Duration::from_millis(20);

/// How often the memory of the group is added up.
const WEIGH_EVERY: Duration = Duration::from_secs(1);

/// Starts the processes of the pages.
#[derive(Debug, Clone, Copy, Default)]
pub struct PageProcessLauncher;

impl PluginLauncher for PageProcessLauncher {
    fn launch(&self, launch: &PluginLaunch<'_>) -> io::Result<PluginPipes> {
        let mut child = Command::new(launch.program)
            .args(launch.args)
            .env_clear()
            .current_dir(launch.working_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let mut child = Group {
            leader: child,
            memory: launch.limits.memory_bytes,
            weighed: Instant::now(),
            hit: None,
            ended: false,
        };
        let Some((input, output)) = pipes else {
            child.kill();
            return Err(io::Error::other("a process without its pipes"));
        };
        Ok(PluginPipes {
            input: Box::new(input),
            output: Box::new(output),
            child: Box::new(child),
        })
    }
}

/// A page's process and those it started.
#[derive(Debug)]
struct Group {
    leader: Child,
    /// Most bytes the group may hold.
    memory: u64,
    weighed: Instant,
    hit: Option<LimitHit>,
    ended: bool,
}

impl Group {
    fn id(&self) -> Option<Pid> {
        Pid::from_raw(i32::try_from(self.leader.id()).ok()?)
    }

    /// Whether the leader ended. It is not waited for, so its number, the
    /// group's, stays its own.
    fn leader_ended(&self) -> bool {
        let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        self.id()
            .is_none_or(|id| !matches!(waitid(WaitId::Pid(id), options), Ok(None)))
    }
}

impl PluginChild for Group {
    fn limit_hit(&mut self) -> Option<LimitHit> {
        if self.hit.is_none() && !self.ended && self.weighed.elapsed() >= WEIGH_EVERY {
            self.weighed = Instant::now();
            if held_by_group(self.leader.id()) > self.memory {
                self.hit = Some(LimitHit::Memory);
            }
        }
        self.hit
    }

    fn kill(&mut self) {
        if std::mem::replace(&mut self.ended, true) {
            return;
        }
        let until = Instant::now() + LAST_WORDS;
        while self.hit.is_none() && !self.leader_ended() && Instant::now() < until {
            thread::sleep(LOOK);
        }
        if let Some(id) = self.id() {
            // Refused when nobody is left in the group.
            let _ = kill_process_group(id, Signal::KILL);
        }
        let _ = self.leader.wait();
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Bytes the processes of `group` hold for themselves, what they share
/// with others left out; 0 where the system does not say.
fn held_by_group(group: u32) -> u64 {
    let Ok(entries) = fs::read_dir("/proc") else {
        return 0;
    };
    let page = u64::try_from(rustix::param::page_size()).unwrap_or(4096);
    entries
        .flatten()
        .filter_map(|entry| {
            let folder = entry.path();
            let name = entry.file_name();
            name.to_str()?.parse::<u32>().ok()?;
            let stat = fs::read_to_string(folder.join("stat")).ok()?;
            (group_of(&stat)? == group).then_some(())?;
            pages_held(&fs::read_to_string(folder.join("statm")).ok()?)
        })
        .sum::<u64>()
        .saturating_mul(page)
}

/// The process group in `/proc/<pid>/stat`, after the program's name,
/// which may hold anything.
fn group_of(stat: &str) -> Option<u32> {
    let (_, fields) = stat.rsplit_once(") ")?;
    fields.split(' ').nth(2)?.parse().ok()
}

/// The pages in memory that are not shared, from `/proc/<pid>/statm`.
fn pages_held(statm: &str) -> Option<u64> {
    let mut fields = statm.split_whitespace().skip(1);
    let resident: u64 = fields.next()?.parse().ok()?;
    let shared: u64 = fields.next()?.parse().ok()?;
    Some(resident.saturating_sub(shared))
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::path::Path;

    use openrecord_application::ports::plugin_process::ProcessLimits;

    use super::*;

    fn launch(script: &str, memory_bytes: u64) -> PluginPipes {
        PageProcessLauncher
            .launch(&PluginLaunch {
                in_time: false,
                program: Path::new("/bin/sh"),
                args: &["-c".into(), script.into()],
                working_dir: Path::new("/"),
                limits: ProcessLimits {
                    memory_bytes,
                    processor_percent: 50,
                },
            })
            .unwrap()
    }

    fn line(output: &mut Box<dyn Read + Send>) -> String {
        let mut line = String::new();
        let mut byte = [0];
        while output.read(&mut byte).unwrap() == 1 && byte[0] != b'\n' {
            line.push(char::from(byte[0]));
        }
        line
    }

    #[test]
    fn a_process_has_no_environment_and_ends_with_its_children() {
        std::env::var_os("PATH").expect("the test itself has an environment");
        let mut pipes = launch(
            "/bin/sleep 300 & echo $! ${HOME-none} ${USER-none}; wait",
            u64::MAX,
        );
        let said = line(&mut pipes.output);
        let (sleeper, environment) = said.split_once(' ').unwrap();
        assert_eq!(environment, "none none");
        let sleeper = Pid::from_raw(sleeper.parse().unwrap()).unwrap();
        assert!(rustix::process::test_kill_process(sleeper).is_ok());
        pipes.child.kill();
        pipes.child.kill();
        // Its parent is gone: the system waits for it soon.
        let until = Instant::now() + Duration::from_secs(20);
        while !gone(sleeper) {
            assert!(Instant::now() < until, "the child still runs");
            thread::sleep(LOOK);
        }
    }

    /// Whether `process` ended, waited for or not: in a container nobody
    /// may wait for it.
    fn gone(process: Pid) -> bool {
        rustix::process::test_kill_process(process).is_err()
            || fs::read_to_string(format!("/proc/{}/stat", process.as_raw_nonzero()))
                .is_ok_and(|stat| stat.contains(") Z "))
    }

    #[test]
    fn a_process_ends_by_itself_when_its_pipe_closes() {
        let mut pipes = launch("read line; echo \"$line\"; read more; echo end", u64::MAX);
        writeln!(pipes.input, "one").unwrap();
        assert_eq!(line(&mut pipes.output), "one");
        drop(pipes.input);
        let started = Instant::now();
        pipes.child.kill();
        assert!(started.elapsed() < LAST_WORDS, "nothing was waited for");
        assert_eq!(line(&mut pipes.output), "end");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_group_past_its_memory_is_noticed() {
        let mut pipes = launch("echo ready; read line", 1);
        assert_eq!(line(&mut pipes.output), "ready");
        assert_eq!(pipes.child.limit_hit(), None, "not weighed yet");
        thread::sleep(WEIGH_EVERY);
        assert_eq!(pipes.child.limit_hit(), Some(LimitHit::Memory));
        pipes.child.kill();
        assert_eq!(pipes.child.limit_hit(), Some(LimitHit::Memory));
    }

    #[test]
    fn a_group_and_its_memory_are_read_from_the_system() {
        let stat = "4242 (a) b) (c) S 1 777 777 0 -1 4194560 1 0";
        assert_eq!(group_of(stat), Some(777));
        assert_eq!(group_of(""), None);
        assert_eq!(pages_held("900 500 200 10 0 90 0\n"), Some(300));
        assert_eq!(pages_held("900"), None);
    }
}
