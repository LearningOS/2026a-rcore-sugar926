use crate::sync::{Condvar, Mutex, MutexBlocking, MutexSpin, Semaphore};
use crate::task::{
    block_current_and_run_next, current_process, current_task, ProcessControlBlockInner,
};
use crate::timer::{add_timer, get_time_ms};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

/// Get the thread id of the current task.
fn current_tid() -> usize {
    current_task()
        .unwrap()
        .inner_exclusive_access()
        .res
        .as_ref()
        .unwrap()
        .tid
}

/// Ensure per-thread semaphore tracking tables are large enough.
fn ensure_sem_metadata(inner: &mut ProcessControlBlockInner, tid: usize, sem_cnt: usize) {
    let rows = inner.tasks.len().max(tid + 1);
    while inner.semaphore_allocation.len() < rows {
        inner.semaphore_allocation.push(Vec::new());
        inner.semaphore_need.push(Vec::new());
    }
    for row in inner.semaphore_allocation.iter_mut() {
        if row.len() < sem_cnt {
            row.resize(sem_cnt, 0);
        }
    }
    for row in inner.semaphore_need.iter_mut() {
        if row.len() < sem_cnt {
            row.resize(sem_cnt, 0);
        }
    }
    if inner.semaphore_total.len() < sem_cnt {
        inner.semaphore_total.resize(sem_cnt, 0);
    }
}

/// Ensure per-thread mutex tracking tables are large enough.
fn ensure_mutex_metadata(inner: &mut ProcessControlBlockInner, tid: usize, mutex_cnt: usize) {
    if inner.mutex_owner.len() < mutex_cnt {
        inner.mutex_owner.resize(mutex_cnt, None);
    }
    let rows = inner.tasks.len().max(tid + 1);
    if inner.mutex_waiting.len() < rows {
        inner.mutex_waiting.resize(rows, None);
    }
}
/// sleep syscall
pub fn sys_sleep(ms: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_sleep",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let expire_ms = get_time_ms() + ms;
    let task = current_task().unwrap();
    add_timer(expire_ms, task);
    block_current_and_run_next();
    0
}
/// mutex create syscall
pub fn sys_mutex_create(blocking: bool) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_mutex_create",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let mutex: Option<Arc<dyn Mutex>> = if !blocking {
        Some(Arc::new(MutexSpin::new()))
    } else {
        Some(Arc::new(MutexBlocking::new()))
    };
    let mut process_inner = process.inner_exclusive_access();
    if let Some(id) = process_inner
        .mutex_list
        .iter()
        .enumerate()
        .find(|(_, item)| item.is_none())
        .map(|(id, _)| id)
    {
        process_inner.mutex_list[id] = mutex;
        id as isize
    } else {
        process_inner.mutex_list.push(mutex);
        process_inner.mutex_list.len() as isize - 1
    }
}
/// mutex lock syscall
pub fn sys_mutex_lock(mutex_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_mutex_lock",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let tid = current_tid();
    let process = current_process();
    let mut process_inner = process.inner_exclusive_access();
    let mut mutex_cnt = process_inner.mutex_list.len();
    ensure_mutex_metadata(&mut process_inner, tid, mutex_cnt);
    let mutex = Arc::clone(process_inner.mutex_list[mutex_id].as_ref().unwrap());
    let enabled = process_inner.deadlock_detect;
    let locked = mutex.is_locked();
    if enabled && locked {
        // Check whether waiting would create a cycle in the wait-for graph.
        let mut cur = process_inner.mutex_owner.get(mutex_id).and_then(|x| *x);
        let mut deadlock = false;
        while let Some(t) = cur {
            if t == tid {
                deadlock = true;
                break;
            }
            match process_inner.mutex_waiting.get(t).and_then(|x| *x) {
                Some(m) => {
                    cur = process_inner.mutex_owner.get(m).and_then(|x| *x);
                }
                None => break,
            }
        }
        if deadlock {
            drop(process_inner);
            return -0xDEAD;
        }
        process_inner.mutex_waiting[tid] = Some(mutex_id);
    }
    drop(process_inner);
    drop(process);
    mutex.lock();
    let process = current_process();
    let mut process_inner = process.inner_exclusive_access();
    mutex_cnt = process_inner.mutex_list.len();
    ensure_mutex_metadata(&mut process_inner, tid, mutex_cnt);
    if enabled {
        process_inner.mutex_waiting[tid] = None;
    }
    process_inner.mutex_owner[mutex_id] = Some(tid);
    0
}
/// mutex unlock syscall
pub fn sys_mutex_unlock(mutex_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_mutex_unlock",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let tid = current_tid();
    let process = current_process();
    let process_inner = process.inner_exclusive_access();
    let mutex = Arc::clone(process_inner.mutex_list[mutex_id].as_ref().unwrap());
    drop(process_inner);
    mutex.unlock();
    let mut process_inner = process.inner_exclusive_access();
    let mutex_cnt = process_inner.mutex_list.len();
    ensure_mutex_metadata(&mut process_inner, tid, mutex_cnt);
    process_inner.mutex_owner[mutex_id] = None;
    0
}
/// semaphore create syscall
pub fn sys_semaphore_create(res_count: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_semaphore_create",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let mut process_inner = process.inner_exclusive_access();
    let id = if let Some(id) = process_inner
        .semaphore_list
        .iter()
        .enumerate()
        .find(|(_, item)| item.is_none())
        .map(|(id, _)| id)
    {
        process_inner.semaphore_list[id] = Some(Arc::new(Semaphore::new(res_count)));
        if id < process_inner.semaphore_total.len() {
            process_inner.semaphore_total[id] = res_count;
        } else {
            process_inner.semaphore_total.resize(id + 1, 0);
            process_inner.semaphore_total[id] = res_count;
        }
        id
    } else {
        process_inner
            .semaphore_list
            .push(Some(Arc::new(Semaphore::new(res_count))));
        process_inner.semaphore_total.push(res_count);
        process_inner.semaphore_list.len() - 1
    };
    id as isize
}
/// semaphore up syscall
pub fn sys_semaphore_up(sem_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_semaphore_up",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let tid = current_tid();
    let process = current_process();
    let process_inner = process.inner_exclusive_access();
    let sem = Arc::clone(process_inner.semaphore_list[sem_id].as_ref().unwrap());
    drop(process_inner);
    sem.up();
    let mut process_inner = process.inner_exclusive_access();
    let sem_cnt = process_inner.semaphore_list.len();
    ensure_sem_metadata(&mut process_inner, tid, sem_cnt);
    if process_inner.semaphore_allocation[tid][sem_id] > 0 {
        process_inner.semaphore_allocation[tid][sem_id] -= 1;
    }
    0
}
/// semaphore down syscall
pub fn sys_semaphore_down(sem_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_semaphore_down",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let tid = current_tid();
    let process = current_process();
    let mut process_inner = process.inner_exclusive_access();
    let sem_cnt = process_inner.semaphore_list.len();
    ensure_sem_metadata(&mut process_inner, tid, sem_cnt);
    let sem = Arc::clone(process_inner.semaphore_list[sem_id].as_ref().unwrap());
    let enabled = process_inner.deadlock_detect;
    if enabled {
        process_inner.semaphore_need[tid][sem_id] = 1;
        // Banker's algorithm safety check with the pending request as Need.
        let mut work = vec![0usize; sem_cnt];
        for j in 0..sem_cnt {
            let total = process_inner.semaphore_total.get(j).copied().unwrap_or(0);
            let mut allocated = 0usize;
            for row in process_inner.semaphore_allocation.iter() {
                allocated += row.get(j).copied().unwrap_or(0);
            }
            work[j] = total.saturating_sub(allocated);
        }
        let n = process_inner.semaphore_allocation.len();
        let mut finish = vec![false; n];
        loop {
            let mut progressed = false;
            for i in 0..n {
                if finish[i] {
                    continue;
                }
                let mut can = true;
                for j in 0..sem_cnt {
                    let need = process_inner.semaphore_need[i].get(j).copied().unwrap_or(0);
                    if need > work[j] {
                        can = false;
                        break;
                    }
                }
                if can {
                    for j in 0..sem_cnt {
                        work[j] += process_inner.semaphore_allocation[i]
                            .get(j)
                            .copied()
                            .unwrap_or(0);
                    }
                    finish[i] = true;
                    progressed = true;
                }
            }
            if !progressed {
                break;
            }
        }
        if !finish.iter().all(|&f| f) {
            process_inner.semaphore_need[tid][sem_id] = 0;
            return -0xDEAD;
        }
    }
    drop(process_inner);
    drop(process);
    sem.down();
    let process = current_process();
    let mut process_inner = process.inner_exclusive_access();
    let sem_cnt = process_inner.semaphore_list.len();
    ensure_sem_metadata(&mut process_inner, tid, sem_cnt);
    process_inner.semaphore_need[tid][sem_id] = 0;
    process_inner.semaphore_allocation[tid][sem_id] += 1;
    0
}
/// condvar create syscall
pub fn sys_condvar_create() -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_condvar_create",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let mut process_inner = process.inner_exclusive_access();
    let id = if let Some(id) = process_inner
        .condvar_list
        .iter()
        .enumerate()
        .find(|(_, item)| item.is_none())
        .map(|(id, _)| id)
    {
        process_inner.condvar_list[id] = Some(Arc::new(Condvar::new()));
        id
    } else {
        process_inner
            .condvar_list
            .push(Some(Arc::new(Condvar::new())));
        process_inner.condvar_list.len() - 1
    };
    id as isize
}
/// condvar signal syscall
pub fn sys_condvar_signal(condvar_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_condvar_signal",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let process_inner = process.inner_exclusive_access();
    let condvar = Arc::clone(process_inner.condvar_list[condvar_id].as_ref().unwrap());
    drop(process_inner);
    condvar.signal();
    0
}
/// condvar wait syscall
pub fn sys_condvar_wait(condvar_id: usize, mutex_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_condvar_wait",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let process_inner = process.inner_exclusive_access();
    let condvar = Arc::clone(process_inner.condvar_list[condvar_id].as_ref().unwrap());
    let mutex = Arc::clone(process_inner.mutex_list[mutex_id].as_ref().unwrap());
    drop(process_inner);
    condvar.wait(mutex);
    0
}
/// enable deadlock detection syscall
pub fn sys_enable_deadlock_detect(enabled: usize) -> isize {
    trace!("kernel: sys_enable_deadlock_detect");
    if enabled > 1 {
        return -1;
    }
    let process = current_process();
    process.inner_exclusive_access().deadlock_detect = enabled == 1;
    0
}
