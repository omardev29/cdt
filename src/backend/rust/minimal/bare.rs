use core::{
    arch::{asm, global_asm},
    ptr,
};

global_asm!(
    ".global _start",
    ".type _start,@function",
    "_start:",
    "xor ebp, ebp",
    "and rsp, -16",
    "call cdt_linux_start",
    "ud2",
);

fn syscall(number: usize, args: [usize; 6]) -> isize {
    let result: isize;
    unsafe {
        asm!("syscall",
            inlateout("rax") number => result,
            in("rdi") args[0], in("rsi") args[1], in("rdx") args[2],
            in("r10") args[3], in("r8") args[4], in("r9") args[5],
            lateout("rcx") _, lateout("r11") _,
            options(nostack));
    }
    result
}

fn result(value: isize) -> Result<usize, i32> {
    if value < 0 {
        Err((-value) as i32)
    } else {
        Ok(value as usize)
    }
}

pub fn init() {
    // Linux x86-64 kernel sigaction layout. SIG_IGN makes failed pipe writes report EPIPE.
    let action = [1_usize, 0, 0, 0];
    let _ = syscall(13, [13, action.as_ptr().addr(), 0, 8, 0, 0]);
}
pub fn read(buf: &mut [u8]) -> Result<usize, i32> {
    result(syscall(0, [0, buf.as_mut_ptr().addr(), buf.len(), 0, 0, 0]))
}
pub fn write(fd: i32, buf: &[u8]) -> Result<usize, i32> {
    result(syscall(
        1,
        [fd as usize, buf.as_ptr().addr(), buf.len(), 0, 0, 0],
    ))
}
pub fn entropy(buf: &mut [u8]) -> Result<usize, i32> {
    result(syscall(
        318,
        [buf.as_mut_ptr().addr(), buf.len(), 0, 0, 0, 0],
    ))
}
pub fn allocate(size: usize) -> *mut u8 {
    result(syscall(9, [0, size, 3, 0x22, usize::MAX, 0]))
        .map_or(ptr::null_mut(), ptr::with_exposed_provenance_mut)
}
pub fn release(ptr: *mut u8, size: usize) {
    let _ = syscall(11, [ptr.addr(), size, 0, 0, 0, 0]);
}
pub fn exit(status: u8) -> ! {
    unsafe {
        asm!("syscall", in("rax") 231_usize, in("rdi") usize::from(status), options(noreturn, nostack));
    }
}

// Rust may lower copies and fills to these C ABI symbols even with no_std.
// The volatile byte operations keep LLVM from rewriting them into recursive calls.
#[unsafe(no_mangle)]
unsafe extern "C" fn memcpy(dst: *mut u8, src: *const u8, count: usize) -> *mut u8 {
    unsafe {
        asm!("rep movsb", inout("rdi") dst => _, inout("rsi") src => _, inout("rcx") count => _, options(nostack));
    }
    dst
}
#[unsafe(no_mangle)]
unsafe extern "C" fn memmove(dst: *mut u8, src: *const u8, count: usize) -> *mut u8 {
    if dst.addr() > src.addr() && dst.addr() - src.addr() < count {
        for index in (0..count).rev() {
            unsafe {
                dst.add(index)
                    .write_volatile(src.add(index).read_volatile())
            };
        }
        dst
    } else {
        unsafe { memcpy(dst, src, count) }
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn memset(dst: *mut u8, value: i32, count: usize) -> *mut u8 {
    unsafe {
        asm!("rep stosb", inout("rdi") dst => _, in("al") value as u8, inout("rcx") count => _, options(nostack));
    }
    dst
}
#[unsafe(no_mangle)]
unsafe extern "C" fn memcmp(lhs: *const u8, rhs: *const u8, count: usize) -> i32 {
    for index in 0..count {
        let a = unsafe { lhs.add(index).read_volatile() };
        let b = unsafe { rhs.add(index).read_volatile() };
        if a != b {
            return i32::from(a) - i32::from(b);
        }
    }
    0
}
#[unsafe(no_mangle)]
unsafe extern "C" fn bcmp(lhs: *const u8, rhs: *const u8, count: usize) -> i32 {
    unsafe { memcmp(lhs, rhs, count) }
}
