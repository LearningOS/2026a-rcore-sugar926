//! Process management syscalls
use crate::config::PAGE_SIZE;
use crate::mm::{PageTable, VirtAddr, PTEFlags};
use crate::task::{
    change_program_brk, current_user_token, exit_current_and_run_next,
    get_current_syscall_times, mmap_current, munmap_current, suspend_current_and_run_next,
};
use crate::timer::get_time_us;

#[repr(C)]
#[derive(Debug)]
pub struct TimeVal {
    pub sec: usize,
    pub usec: usize,
}

/// Convert a user virtual address into a raw physical pointer (in kernel
/// direct-mapped physical memory), checking page-table permissions.
fn user_byte_ptr(token: usize, addr: usize, write: bool) -> Option<*mut u8> {
    let page_table = PageTable::from_token(token);
    let vpn = VirtAddr::from(addr).floor();
    let pte = page_table.translate(vpn)?;
    let flags = pte.flags();
    if !pte.is_valid() || (flags & PTEFlags::U) == PTEFlags::empty() {
        return None;
    }
    if write {
        if (flags & (PTEFlags::R | PTEFlags::W)) != (PTEFlags::R | PTEFlags::W) {
            return None;
        }
    } else if (flags & PTEFlags::R) == PTEFlags::empty() {
        return None;
    }
    let offset = addr & (PAGE_SIZE - 1);
    Some(unsafe { pte.ppn().get_bytes_array().as_mut_ptr().add(offset) })
}

/// Copy `src` to a user virtual address, handling page boundaries.
fn user_write_bytes(token: usize, dst: usize, src: &[u8]) -> bool {
    for i in 0..src.len() {
        let addr = match dst.checked_add(i) {
            Some(addr) => addr,
            None => return false,
        };
        if user_byte_ptr(token, addr, true).is_none() {
            return false;
        }
    }
    for (i, byte) in src.iter().enumerate() {
        let addr = match dst.checked_add(i) {
            Some(addr) => addr,
            None => return false,
        };
        let ptr = match user_byte_ptr(token, addr, true) {
            Some(ptr) => ptr,
            None => return false,
        };
        unsafe {
            *ptr = *byte;
        }
    }
    true
}

/// task exits and submit an exit code
pub fn sys_exit(_exit_code: i32) -> ! {
    trace!("kernel: sys_exit");
    exit_current_and_run_next();
    panic!("Unreachable in sys_exit!");
}

/// current task gives up resources for other tasks
pub fn sys_yield() -> isize {
    trace!("kernel: sys_yield");
    suspend_current_and_run_next();
    0
}

/// get time with second and microsecond
pub fn sys_get_time(ts: *mut TimeVal, _tz: usize) -> isize {
    trace!("kernel: sys_get_time");
    let us = get_time_us();
    let tv = TimeVal {
        sec: us / 1_000_000,
        usec: us % 1_000_000,
    };
    let token = current_user_token();
    let src = unsafe {
        core::slice::from_raw_parts(
            &tv as *const TimeVal as *const u8,
            core::mem::size_of::<TimeVal>(),
        )
    };
    if user_write_bytes(token, ts as usize, src) {
        0
    } else {
        -1
    }
}

/// trace syscall under virtual memory
pub fn sys_trace(trace_request: usize, id: usize, data: usize) -> isize {
    trace!("kernel: sys_trace");
    let token = current_user_token();
    match trace_request {
        0 => match user_byte_ptr(token, id, false) {
            Some(ptr) => unsafe { *ptr as isize },
            None => -1,
        },
        1 => match user_byte_ptr(token, id, true) {
            Some(ptr) => {
                unsafe {
                    *ptr = data as u8;
                }
                0
            }
            None => -1,
        },
        2 => get_current_syscall_times(id) as isize,
        _ => -1,
    }
}

/// map anonymous memory
pub fn sys_mmap(start: usize, len: usize, prot: usize) -> isize {
    trace!("kernel: sys_mmap");
    if mmap_current(VirtAddr::from(start), len, prot) {
        0
    } else {
        -1
    }
}

/// unmap anonymous memory
pub fn sys_munmap(start: usize, len: usize) -> isize {
    trace!("kernel: sys_munmap");
    if munmap_current(VirtAddr::from(start), len) {
        0
    } else {
        -1
    }
}

/// change data segment size
pub fn sys_sbrk(size: i32) -> isize {
    trace!("kernel: sys_sbrk");
    if let Some(old_brk) = change_program_brk(size) {
        old_brk as isize
    } else {
        -1
    }
}
