//! Opening every thread of a simulated process whose threads spawn and exit while it's opened.

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, VecDeque},
    io,
    rc::Rc,
};

use eyre::Result;
use instruction_counter_core::{CounterError, CounterResult, TaskId, open_every_thread};
use proptest::{collection::vec, prelude::*, property_test};

/// # Process Mutation
///
/// What the simulated process does just before each list or open call.
#[derive(Clone, Copy, Debug)]
enum ProcessMutation {
    Idle,
    SpawnThread {
        creator: usize,
    },
    ExitThread {
        victim: usize,
    },
    /// The thread exits but stays listed, like a main thread after `pthread_exit`.
    BecomeZombie {
        victim: usize,
    },
}

/// # Simulated Process
///
/// Live threads mapped to the explicitly opened thread whose counter, or inherited copy, they
/// carry, and zombies: listed, but they can't be opened and create nothing.
#[derive(Default)]
struct SimulatedProcess {
    threads: BTreeMap<i32, Option<i32>>,
    zombies: BTreeSet<i32>,
    next_tid: i32,
    script: VecDeque<ProcessMutation>,
    double_counted: bool,
    live_handles: usize,
}

impl SimulatedProcess {
    fn create_shared(initial_threads: usize, script: Vec<ProcessMutation>) -> SharedProcess {
        let first = 100;
        let last = first + initial_threads as i32;
        Rc::new(RefCell::new(Self {
            threads: (first..last).map(|tid| (tid, None)).collect(),
            next_tid: last,
            script: script.into(),
            ..Self::default()
        }))
    }

    fn apply_next_mutation(&mut self) {
        match self.script.pop_front() {
            Some(ProcessMutation::SpawnThread { creator }) => self.spawn_thread(creator),
            Some(ProcessMutation::ExitThread { victim }) => self.exit_thread(victim),
            Some(ProcessMutation::BecomeZombie { victim }) => self.turn_zombie(victim),
            Some(ProcessMutation::Idle) | None => {}
        }
    }

    fn apply_every_mutation(&mut self) {
        while !self.script.is_empty() {
            self.apply_next_mutation();
        }
    }

    /// A new thread inherits whatever counter its creator carries.
    fn spawn_thread(&mut self, creator: usize) {
        if let Some(&inherited) = self
            .threads
            .values()
            .nth(creator % self.threads.len().max(1))
        {
            self.threads.insert(self.next_tid, inherited);
            self.next_tid += 1;
        }
    }

    fn exit_thread(&mut self, victim: usize) {
        if self.threads.len() > 1
            && let Some(&tid) = self.threads.keys().nth(victim % self.threads.len())
        {
            self.threads.remove(&tid);
        }
    }

    fn turn_zombie(&mut self, victim: usize) {
        if self.threads.len() > 1
            && let Some(&tid) = self.threads.keys().nth(victim % self.threads.len())
        {
            self.threads.remove(&tid);
            self.zombies.insert(tid);
        }
    }

    /// Closing a counter also removes every copy threads inherited from it.
    fn release_counter(&mut self, root: i32) {
        self.live_handles -= 1;
        for carried in self
            .threads
            .values_mut()
            .filter(|carried| **carried == Some(root))
        {
            *carried = None;
        }
    }

    fn is_every_thread_counted(&self) -> bool {
        self.threads.values().all(Option::is_some)
    }
}

type SharedProcess = Rc<RefCell<SimulatedProcess>>;

/// Lists the simulated process's threads, after it takes its next step.
fn list_simulated_threads(shared: &SharedProcess) -> io::Result<Vec<TaskId>> {
    let mut process = shared.borrow_mut();
    process.apply_next_mutation();
    if process.threads.is_empty() {
        return Err(io::Error::from_raw_os_error(libc::ENOENT));
    }
    let listed = process.threads.keys().chain(&process.zombies);
    Ok(listed.map(|&tid| TaskId(tid)).collect())
}

/// Dropping it closes the counter, like closing the fd.
struct SimulatedHandle {
    process: SharedProcess,
    root: i32,
}

impl Drop for SimulatedHandle {
    fn drop(&mut self) {
        self.process.borrow_mut().release_counter(self.root);
    }
}

/// Opens one simulated thread's counter, after the process takes its next step.
fn open_simulated_thread(shared: &SharedProcess, thread: TaskId) -> CounterResult<SimulatedHandle> {
    let mut process = shared.borrow_mut();
    process.apply_next_mutation();

    let Some(carried) = process.threads.get_mut(&thread.0) else {
        return Err(CounterError::CounterOpenFailed {
            thread,
            source: io::Error::from_raw_os_error(libc::ESRCH),
        });
    };
    let already_counted = carried.replace(thread.0).is_some();
    process.double_counted |= already_counted;
    process.live_handles += 1;

    Ok(SimulatedHandle {
        process: Rc::clone(shared),
        root: thread.0,
    })
}

fn any_mutation() -> impl Strategy<Value = ProcessMutation> {
    prop_oneof![
        2 => Just(ProcessMutation::Idle),
        3 => any::<usize>().prop_map(|creator| ProcessMutation::SpawnThread { creator }),
        1 => any::<usize>().prop_map(|victim| ProcessMutation::ExitThread { victim }),
        1 => any::<usize>().prop_map(|victim| ProcessMutation::BecomeZombie { victim }),
    ]
}

fn open_simulated(process: &SharedProcess) -> CounterResult<Vec<SimulatedHandle>> {
    open_every_thread(
        TaskId(100),
        |_| list_simulated_threads(process),
        |thread| open_simulated_thread(process, thread),
    )
}

#[property_test]
fn counts_every_thread_exactly_once(
    #[strategy = 1usize..12] initial_threads: usize,
    #[strategy = vec(any_mutation(), 0..40)] while_opening: Vec<ProcessMutation>,
    #[strategy = vec(any_mutation(), 0..20)] after_opening: Vec<ProcessMutation>,
) {
    let process = SimulatedProcess::create_shared(initial_threads, while_opening);
    let handles = open_simulated(&process)?;
    let mut state = process.borrow_mut();

    prop_assert!(!state.double_counted, "a thread carried two counters");
    prop_assert_eq!(
        state.live_handles,
        handles.len(),
        "an abandoned attempt left counters open"
    );
    prop_assert!(
        state.is_every_thread_counted(),
        "a thread is uncounted after opening"
    );

    state.script = after_opening.into();
    state.apply_every_mutation();
    prop_assert!(
        state.is_every_thread_counted(),
        "a thread spawned later is uncounted"
    );
}

#[test]
fn reports_a_missing_process() {
    let process = SimulatedProcess::create_shared(0, vec![]);
    assert!(matches!(
        open_simulated(&process),
        Err(CounterError::NoSuchProcess(_))
    ));
}

#[test]
#[cfg_attr(miri, ignore = "Miri fakes thread ids, so they aren't in /proc")]
fn lists_this_process_and_its_thread() -> Result<()> {
    let threads = TaskId::read_current_process().list_threads()?;
    assert!(threads.contains(&TaskId::read_current_thread()));
    Ok(())
}

/// A main thread that called `pthread_exit` stays listed as a zombie, but opening it fails.
#[test]
fn opens_a_process_whose_main_thread_exited() -> Result<()> {
    let zombie = TaskId(100);
    let opened = open_every_thread(
        zombie,
        |_| Ok(vec![zombie, TaskId(101)]),
        |thread| {
            if thread == zombie {
                return Err(CounterError::CounterOpenFailed {
                    thread,
                    source: io::Error::from_raw_os_error(libc::ESRCH),
                });
            }
            Ok(thread)
        },
    )?;

    assert_eq!(opened, vec![TaskId(101)]);
    Ok(())
}

/// A forked child must not reuse the parent's thread id, or its thread counters count the parent.
#[test]
#[cfg_attr(miri, ignore = "Miri can't fork")]
fn reads_the_child_thread_id_after_fork() {
    assert_eq!(
        fork_and_check_child_thread_id(),
        0,
        "the child read its parent's thread id"
    );
}

/// Forks, has the child check that it reads its own thread id, and returns the child's exit
/// status: 0 when it did.
fn fork_and_check_child_thread_id() -> i32 {
    // Read it once first, so any per-thread cache is filled before forking.
    TaskId::read_current_thread();
    // SAFETY: the child only reads a thread local and calls `gettid` and `_exit`, which take no
    // locks and allocate nothing, so the other threads frozen mid-way can't deadlock it.
    let child = unsafe { libc::fork() };
    assert!(child >= 0, "fork failed");
    if child == 0 {
        let real = current_thread_id();
        let correct = TaskId::read_current_thread() == real;
        // SAFETY: `_exit` ends the child without running the test harness or any destructors.
        unsafe { libc::_exit(i32::from(!correct)) };
    }

    let mut status = 0;
    // SAFETY: `child` is this process's child, and `status` is writable.
    let waited = unsafe { libc::waitpid(child, &mut status, 0) };
    assert_eq!(waited, child);
    libc::WEXITSTATUS(status)
}

/// The calling thread's id, straight from the kernel.
fn current_thread_id() -> TaskId {
    // SAFETY: `gettid` has no preconditions.
    TaskId(unsafe { libc::gettid() })
}

/// Every listed thread can exit while a thread one of them spawned keeps the process alive.
#[test]
fn retries_when_every_listed_thread_exits_but_a_new_one_lives() -> Result<()> {
    let listings = RefCell::new(VecDeque::from([
        vec![TaskId(100), TaskId(101)],
        vec![TaskId(102)],
        vec![TaskId(102)],
    ]));
    let opened = open_every_thread(
        TaskId(100),
        |_| Ok(listings.borrow_mut().pop_front().unwrap_or_default()),
        |thread| {
            if thread != TaskId(102) {
                return Err(CounterError::CounterOpenFailed {
                    thread,
                    source: io::Error::from_raw_os_error(libc::ESRCH),
                });
            }
            Ok(thread)
        },
    )?;

    assert_eq!(opened, vec![TaskId(102)]);
    Ok(())
}

#[property_test]
fn reads_every_thread_its_own_id(#[strategy = 1usize..16] threads: usize) {
    let ids: Vec<(TaskId, TaskId, TaskId)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let first = TaskId::read_current_thread();
                    let cached = TaskId::read_current_thread();
                    (first, cached, current_thread_id())
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok())
            .collect()
    });

    prop_assert_eq!(ids.len(), threads);
    for (first, cached, real) in &ids {
        prop_assert_eq!(first, real);
        prop_assert_eq!(cached, real);
    }
    let distinct: std::collections::BTreeSet<_> = ids.iter().map(|(first, ..)| first).collect();
    prop_assert_eq!(distinct.len(), threads);
}

/// Forking from a thread other than the main one must also leave the child its own id.
#[test]
#[cfg_attr(miri, ignore = "Miri can't fork")]
fn reads_the_child_thread_id_after_forking_from_a_spawned_thread() -> Result<()> {
    let status = std::thread::spawn(fork_and_check_child_thread_id)
        .join()
        .map_err(|_| eyre::eyre!("the forking thread panicked"))?;

    assert_eq!(status, 0, "the child read its parent's thread id");
    Ok(())
}
