use alloc::alloc::{GlobalAlloc, Layout};
use core::{cell::OnceCell, panic::PanicInfo, ptr};

#[cfg(cdt_bare)]
#[path = "bare.rs"]
pub mod os;
#[cfg(not(cdt_bare))]
#[path = "libc.rs"]
pub mod os;

pub fn finish(status: u8) -> ! {
    crate::console::flush();
    os::exit(status)
}

#[cfg(not(cdt_bare))]
#[unsafe(no_mangle)]
extern "C" fn main() -> i32 {
    os::init();
    let status = crate::cdt_main();
    crate::console::flush();
    i32::from(status)
}

#[cfg(cdt_bare)]
#[unsafe(no_mangle)]
extern "C" fn cdt_linux_start() -> ! {
    os::init();
    finish(crate::cdt_main())
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    crate::console::flush();
    let _ = crate::console::write_all(2, b"C\xce\x94 runtime error: panic\n");
    finish(1)
}

struct Allocator;

#[global_allocator]
static ALLOCATOR: Allocator = Allocator;

unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let header = core::mem::size_of::<*mut u8>();
        let align = layout.align().max(core::mem::align_of::<*mut u8>());
        let Some(length) = layout
            .size()
            .checked_add(header)
            .and_then(|n| n.checked_add(align - 1))
        else {
            return ptr::null_mut();
        };
        let base = os::allocate(length);
        if base.is_null() {
            return base;
        }
        // The extra alignment bytes and header are inside this allocation.
        let aligned = base.map_addr(|address| (address + header + align - 1) & !(align - 1));
        unsafe { aligned.cast::<*mut u8>().sub(1).write(base) };
        aligned
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        let header = core::mem::size_of::<*mut u8>();
        let align = layout.align().max(core::mem::align_of::<*mut u8>());
        let length = layout.size() + header + align - 1;
        let base = unsafe { pointer.cast::<*mut u8>().sub(1).read() };
        os::release(base, length);
    }
}

// Minimal programs execute on one thread and install no user signal handlers.
pub mod sync {
    use super::OnceCell;

    pub struct Mutex<T>(core::cell::RefCell<T>);

    // Minimal programs execute on one thread.
    unsafe impl<T: Send> Sync for Mutex<T> {}
    impl<T> Mutex<T> {
        pub const fn new(value: T) -> Self {
            Self(core::cell::RefCell::new(value))
        }
        pub fn lock(&self) -> Result<core::cell::RefMut<'_, T>, core::cell::BorrowMutError> {
            self.0.try_borrow_mut()
        }
    }

    pub struct OnceLock<T>(OnceCell<T>);
    // Only the generated executable can create these cells. It cannot start threads.
    unsafe impl<T> Sync for OnceLock<T> {}
    impl<T> OnceLock<T> {
        pub const fn new() -> Self {
            Self(OnceCell::new())
        }
        pub fn get(&self) -> Option<&T> {
            self.0.get()
        }
        pub fn set(&self, value: T) -> Result<(), T> {
            self.0.set(value)
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn rust_eh_personality() {}
