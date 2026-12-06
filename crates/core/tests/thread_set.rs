//! Opening every thread of a simulated process whose threads spawn and exit while it's opened.

use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    io,
    rc::Rc,
};

use instruction_counter_core::{
    CounterError, CounterResult, TaskId,
    thread_set::{EventOpener, ProcThreadLister, ThreadLister, ThreadSetOpener},
};
use proptest::{collection::vec, prelude::*, property_test};

/// # Process Mutation
///
/// What the simulated process does just before each list or open call.
#[derive(Clone, Copy, Debug)]
enum ProcessMutation {
    Idle,
    SpawnThread { creator: usize },
    ExitThread { victim: usize },
}

/// # Simulated Process
///
/// Threads mapped to the explicitly opened thread whose counter, or inherited copy, they carry.
#[derive(Default)]
struct SimulatedProcess {
    threads: BTreeMap<i32, Option<i32>>,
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
        if self.threads.len() > 1 {
            let tid = *self
                .threads
                .keys()
                .nth(victim % self.threads.len())
                .unwrap();
            self.threads.remove(&tid);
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

struct SimulatedLister(SharedProcess);

impl ThreadLister for SimulatedLister {
    fn list_threads(&mut self, _process: TaskId) -> io::Result<Vec<TaskId>> {
        let mut process = self.0.borrow_mut();
        process.apply_next_mutation();
        if process.threads.is_empty() {
            return Err(io::Error::from_raw_os_error(libc::ENOENT));
        }
        Ok(process.threads.keys().map(|&tid| TaskId(tid)).collect())
    }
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

struct SimulatedOpener(SharedProcess);

impl EventOpener for SimulatedOpener {
    type ThreadHandle = SimulatedHandle;

    fn open_thread_events(&mut self, thread: TaskId) -> CounterResult<SimulatedHandle> {
        let mut process = self.0.borrow_mut();
        process.apply_next_mutation();

        let Some(carried) = process.threads.get_mut(&thread.0) else {
            return Err(CounterError::EventOpenFailed {
                thread,
                source: io::Error::from_raw_os_error(libc::ESRCH),
            });
        };
        let already_counted = carried.replace(thread.0).is_some();
        process.double_counted |= already_counted;
        process.live_handles += 1;

        Ok(SimulatedHandle {
            process: Rc::clone(&self.0),
            root: thread.0,
        })
    }
}

fn any_mutation() -> impl Strategy<Value = ProcessMutation> {
    prop_oneof![
        2 => Just(ProcessMutation::Idle),
        3 => any::<usize>().prop_map(|creator| ProcessMutation::SpawnThread { creator }),
        1 => any::<usize>().prop_map(|victim| ProcessMutation::ExitThread { victim }),
    ]
}

fn open_simulated(process: &SharedProcess) -> CounterResult<Vec<SimulatedHandle>> {
    ThreadSetOpener {
        lister: SimulatedLister(Rc::clone(process)),
        opener: SimulatedOpener(Rc::clone(process)),
    }
    .open_every_thread(TaskId(100))
}

#[property_test]
fn counts_every_thread_exactly_once(
    #[strategy = 1usize..12] initial_threads: usize,
    #[strategy = vec(any_mutation(), 0..40)] while_opening: Vec<ProcessMutation>,
    #[strategy = vec(any_mutation(), 0..20)] after_opening: Vec<ProcessMutation>,
) {
    let process = SimulatedProcess::create_shared(initial_threads, while_opening);
    let handles = open_simulated(&process).unwrap();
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
fn lists_this_process_and_its_thread() {
    let threads = ProcThreadLister
        .list_threads(TaskId::read_current_process())
        .unwrap();
    assert!(threads.contains(&TaskId::read_current_thread()));
}
