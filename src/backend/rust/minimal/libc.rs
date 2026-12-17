#[link(name = "c")]
unsafe extern "C" {
    #[link_name = "read"]
    fn libc_read(fd: i32, buf: *mut u8, count: usize) -> isize;
    #[link_name = "write"]
    fn libc_write(fd: i32, buf: *const u8, count: usize) -> isize;
    fn getrandom(buf: *mut u8, count: usize, flags: u32) -> isize;
    fn __errno_location() -> *const i32;
    fn malloc(size: usize) -> *mut u8;
    fn free(buf: *mut u8);
    fn _exit(status: i32) -> !;
    fn signal(number: i32, handler: usize) -> usize;
}

fn result(raw: isize) -> Result<usize, i32> {
    if raw < 0 {
        Err(unsafe { *__errno_location() })
    } else {
        Ok(raw as usize)
    }
}

pub fn init() {
    unsafe {
        signal(13, 1);
    }
}
pub fn read(buf: &mut [u8]) -> Result<usize, i32> {
    result(unsafe { libc_read(0, buf.as_mut_ptr(), buf.len()) })
}
pub fn write(fd: i32, buf: &[u8]) -> Result<usize, i32> {
    result(unsafe { libc_write(fd, buf.as_ptr(), buf.len()) })
}
pub fn entropy(buf: &mut [u8]) -> Result<usize, i32> {
    result(unsafe { getrandom(buf.as_mut_ptr(), buf.len(), 0) })
}
pub fn allocate(size: usize) -> *mut u8 {
    unsafe { malloc(size) }
}
pub fn release(ptr: *mut u8, _: usize) {
    unsafe { free(ptr) }
}
pub fn exit(status: u8) -> ! {
    unsafe { _exit(i32::from(status)) }
}
