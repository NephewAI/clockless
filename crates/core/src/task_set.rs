//! Opening one inherited counter per thread of a process.
//!
//! A thread created after its creator's fd opened inherits that event, so it must not be
//! opened again. Each attempt lists, opens and re-lists; any new tid means it may already
//! carry an inherited copy, so every fd is dropped and the attempt starts over.

use std::fs;
use std::io;

use crate::event::{
    EventDescriptor, EventRequest, InheritMode, OpenFailure, TaskId, open_instruction_event,
};
use crate::pmu::CorePmuSet;
use tracing::{debug, warn};

pub const MAX_OPEN_ATTEMPTS: usize = 64;

pub trait TaskLister {
    fn list_task_ids(&mut self, process: TaskId) -> io::Result<Vec<TaskId>>;
}

pub trait EventOpener {
    type OpenedEvents;
    fn open_task_events(&mut self, task: TaskId) -> Result<Self::OpenedEvents, OpenFailure>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskSetError {
    OpenFailed(OpenFailure),
    ListFailed { errno: i32 },
    NoSuchProcess,
    UnstableTaskSet,
}

/// Lists `/proc/<pid>/task`.
pub struct ProcTaskLister;

impl TaskLister for ProcTaskLister {
    fn list_task_ids(&mut self, process: TaskId) -> io::Result<Vec<TaskId>> {
        let mut tasks = Vec::new();
        for entry in fs::read_dir(format!("/proc/{}/task", process.0))? {
            if let Some(tid) = entry?.file_name().to_str().and_then(|n| n.parse().ok()) {
                tasks.push(TaskId(tid));
            }
        }
        Ok(tasks)
    }
}

/// Every core PMU's event for one thread.
#[derive(Debug)]
pub struct TaskEvents {
    pub task: TaskId,
    pub descriptors: Vec<EventDescriptor>,
}

/// Opens one event per core PMU with a fixed inherit mode.
pub struct PerfEventOpener<'a> {
    pub pmus: &'a CorePmuSet,
    pub inherit: InheritMode,
}

impl EventOpener for PerfEventOpener<'_> {
    type OpenedEvents = TaskEvents;

    fn open_task_events(&mut self, task: TaskId) -> Result<TaskEvents, OpenFailure> {
        let descriptors = self
            .pmus
            .list_pmus()
            .iter()
            .map(|&pmu| {
                open_instruction_event(&EventRequest {
                    task,
                    pmu,
                    inherit: self.inherit,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(TaskEvents { task, descriptors })
    }
}

/// Opens every thread of `process` so that each thread carries exactly one event per PMU.
pub fn open_stable_task_set<L: TaskLister, O: EventOpener>(
    process: TaskId,
    lister: &mut L,
    opener: &mut O,
) -> Result<Vec<O::OpenedEvents>, TaskSetError> {
    for attempt in 1..=MAX_OPEN_ATTEMPTS {
        let listed = list_sorted_tasks(process, lister)?;
        let (opened_ids, opened) = open_listed_tasks(&listed, opener)?;
        if opened.is_empty() {
            return Err(TaskSetError::NoSuchProcess);
        }
        let relisted = match list_sorted_tasks(process, lister) {
            Err(TaskSetError::NoSuchProcess) => {
                debug!(
                    pid = process.0,
                    attempt,
                    threads = opened.len(),
                    "process exited after opening"
                );
                return Ok(opened);
            }
            other => other?,
        };
        if relisted.iter().all(|t| opened_ids.binary_search(t).is_ok()) {
            debug!(
                pid = process.0,
                attempt,
                threads = opened.len(),
                "opened every thread"
            );
            return Ok(opened);
        }
        debug!(
            pid = process.0,
            attempt,
            listed = listed.len(),
            relisted = relisted.len(),
            "threads appeared while opening; retrying"
        );
        drop(opened);
    }
    warn!(
        pid = process.0,
        attempts = MAX_OPEN_ATTEMPTS,
        "threads kept appearing; giving up"
    );
    Err(TaskSetError::UnstableTaskSet)
}

fn list_sorted_tasks<L: TaskLister>(
    process: TaskId,
    lister: &mut L,
) -> Result<Vec<TaskId>, TaskSetError> {
    let mut tasks = lister.list_task_ids(process).map_err(classify_list_error)?;
    tasks.sort_unstable();
    tasks.dedup();
    Ok(tasks)
}

fn classify_list_error(error: io::Error) -> TaskSetError {
    match error.raw_os_error() {
        Some(libc::ENOENT) | Some(libc::ESRCH) => TaskSetError::NoSuchProcess,
        Some(errno) => TaskSetError::ListFailed { errno },
        None => TaskSetError::ListFailed { errno: 0 },
    }
}

fn open_listed_tasks<O: EventOpener>(
    listed: &[TaskId],
    opener: &mut O,
) -> Result<(Vec<TaskId>, Vec<O::OpenedEvents>), TaskSetError> {
    let mut ids = Vec::with_capacity(listed.len());
    let mut opened = Vec::with_capacity(listed.len());
    for &task in listed {
        match opener.open_task_events(task) {
            Ok(events) => {
                ids.push(task);
                opened.push(events);
            }
            Err(failure) if failure.errno == libc::ESRCH => {}
            Err(failure) => return Err(TaskSetError::OpenFailed(failure)),
        }
    }
    Ok((ids, opened))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::cell::RefCell;
    use std::collections::{BTreeMap, VecDeque};
    use std::rc::Rc;

    /// One thing the simulated process does before each list or open call.
    #[derive(Clone, Copy, Debug)]
    enum ProcessMutation {
        Idle,
        SpawnThread { creator: usize },
        ExitThread { victim: usize },
    }

    /// Thread state: `root` is the explicitly opened tid whose event (or inherited copy) it carries.
    #[derive(Default)]
    struct SimulatedProcess {
        threads: BTreeMap<i32, Option<i32>>,
        next_tid: i32,
        script: VecDeque<ProcessMutation>,
        double_counted: bool,
        live_handles: usize,
    }

    impl SimulatedProcess {
        fn apply_next_mutation(&mut self) {
            match self.script.pop_front() {
                Some(ProcessMutation::SpawnThread { creator }) => self.spawn_thread(creator),
                Some(ProcessMutation::ExitThread { victim }) => self.exit_thread(victim),
                Some(ProcessMutation::Idle) | None => {}
            }
        }

        fn spawn_thread(&mut self, creator: usize) {
            if self.threads.is_empty() {
                return;
            }
            let creator_root = *self
                .threads
                .values()
                .nth(creator % self.threads.len())
                .unwrap();
            self.threads.insert(self.next_tid, creator_root);
            self.next_tid += 1;
        }

        fn exit_thread(&mut self, victim: usize) {
            if self.threads.len() <= 1 {
                return;
            }
            let tid = *self
                .threads
                .keys()
                .nth(victim % self.threads.len())
                .unwrap();
            self.threads.remove(&tid);
        }

        fn release_root(&mut self, root: i32) {
            self.live_handles -= 1;
            for carried in self.threads.values_mut() {
                if *carried == Some(root) {
                    *carried = None;
                }
            }
        }
    }

    type SharedProcess = Rc<RefCell<SimulatedProcess>>;

    struct SimulatedLister(SharedProcess);

    impl TaskLister for SimulatedLister {
        fn list_task_ids(&mut self, _process: TaskId) -> io::Result<Vec<TaskId>> {
            let mut process = self.0.borrow_mut();
            process.apply_next_mutation();
            if process.threads.is_empty() {
                return Err(io::Error::from_raw_os_error(libc::ENOENT));
            }
            Ok(process.threads.keys().map(|&t| TaskId(t)).collect())
        }
    }

    struct SimulatedOpener(SharedProcess);

    /// Dropping it closes the explicit event and every inherited copy, like closing the fd.
    struct SimulatedHandle {
        process: SharedProcess,
        root: i32,
    }

    impl Drop for SimulatedHandle {
        fn drop(&mut self) {
            self.process.borrow_mut().release_root(self.root);
        }
    }

    impl EventOpener for SimulatedOpener {
        type OpenedEvents = SimulatedHandle;

        fn open_task_events(&mut self, task: TaskId) -> Result<SimulatedHandle, OpenFailure> {
            let mut process = self.0.borrow_mut();
            process.apply_next_mutation();
            let Some(carried) = process.threads.get_mut(&task.0) else {
                return Err(OpenFailure {
                    errno: libc::ESRCH,
                    task,
                });
            };
            let already_counted = carried.is_some();
            *carried = Some(task.0);
            process.double_counted |= already_counted;
            process.live_handles += 1;
            Ok(SimulatedHandle {
                process: Rc::clone(&self.0),
                root: task.0,
            })
        }
    }

    fn mutation_strategy() -> impl Strategy<Value = ProcessMutation> {
        prop_oneof![
            2 => Just(ProcessMutation::Idle),
            3 => any::<usize>().prop_map(|creator| ProcessMutation::SpawnThread { creator }),
            1 => any::<usize>().prop_map(|victim| ProcessMutation::ExitThread { victim }),
        ]
    }

    fn create_process(initial: usize, script: Vec<ProcessMutation>) -> SharedProcess {
        let mut process = SimulatedProcess {
            next_tid: 100 + initial as i32,
            script: script.into(),
            ..SimulatedProcess::default()
        };
        for tid in 100..100 + initial as i32 {
            process.threads.insert(tid, None);
        }
        Rc::new(RefCell::new(process))
    }

    proptest! {
        #[test]
        fn covers_every_thread_exactly_once(
            initial in 1usize..12,
            script in prop::collection::vec(mutation_strategy(), 0..40),
            after in prop::collection::vec(mutation_strategy(), 0..20),
        ) {
            let process = create_process(initial, script);
            let mut lister = SimulatedLister(Rc::clone(&process));
            let mut opener = SimulatedOpener(Rc::clone(&process));
            let opened = open_stable_task_set(TaskId(100), &mut lister, &mut opener).unwrap();

            let mut state = process.borrow_mut();
            prop_assert!(!state.double_counted, "a thread carried two events");
            prop_assert_eq!(state.live_handles, opened.len(), "dropped attempts left events open");
            prop_assert!(state.threads.values().all(Option::is_some), "a live thread is uncounted");

            state.script = after.into();
            while !state.script.is_empty() {
                state.apply_next_mutation();
            }
            prop_assert!(state.threads.values().all(Option::is_some), "a later thread is uncounted");
        }
    }

    #[test]
    fn reports_a_missing_process() {
        let process = create_process(1, vec![]);
        process.borrow_mut().threads.clear();
        let mut lister = SimulatedLister(Rc::clone(&process));
        let mut opener = SimulatedOpener(Rc::clone(&process));
        assert_eq!(
            open_stable_task_set(TaskId(100), &mut lister, &mut opener).err(),
            Some(TaskSetError::NoSuchProcess)
        );
    }

    #[test]
    fn lists_the_current_process_threads() {
        let tasks = ProcTaskLister
            .list_task_ids(TaskId::read_current_process())
            .unwrap();
        assert!(tasks.contains(&TaskId::read_current_thread()));
    }
}
