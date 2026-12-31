use std::sync::atomic::{AtomicBool, Ordering};

static TERMINATE: AtomicBool = AtomicBool::new(false);

pub fn install_termination_handlers() {
    #[cfg(target_os = "macos")]
    unsafe {
        libc::signal(
            libc::SIGINT,
            on_unix_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGTERM,
            on_unix_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGHUP,
            on_unix_signal as *const () as libc::sighandler_t,
        );
    }
    #[cfg(target_os = "windows")]
    unsafe {
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(on_console_ctrl), 1);
    }
}

pub fn termination_requested() -> bool {
    TERMINATE.load(Ordering::SeqCst)
}

#[cfg(target_os = "macos")]
extern "C" fn on_unix_signal(_: libc::c_int) {
    TERMINATE.store(true, Ordering::SeqCst);
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn on_console_ctrl(ctrltype: u32) -> windows_sys::core::BOOL {
    match ctrltype {
        0 | 1 | 2 | 5 | 6 => {
            windows_restore_system_cursors();
            TERMINATE.store(true, Ordering::SeqCst);
            1
        }
        _ => 0,
    }
}

pub struct SystemCursorGuard {
    hidden: bool,
    #[cfg(target_os = "macos")]
    next_watchdog: std::time::Instant,
    #[cfg(target_os = "macos")]
    restore_deadline: Option<std::time::Instant>,
    #[cfg(target_os = "macos")]
    next_restore_attempt: std::time::Instant,
}

impl SystemCursorGuard {
    pub fn new() -> Self {
        Self {
            hidden: false,
            #[cfg(target_os = "macos")]
            next_watchdog: std::time::Instant::now(),
            #[cfg(target_os = "macos")]
            restore_deadline: None,
            #[cfg(target_os = "macos")]
            next_restore_attempt: std::time::Instant::now(),
        }
    }

    pub fn supported(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            macos_cursor::is_available()
        }
        #[cfg(target_os = "windows")]
        {
            true
        }
    }

    pub fn apply(&mut self, hide: bool) {
        if hide {
            #[cfg(target_os = "macos")]
            {
                self.restore_deadline = None;
            }
            if self.hidden {
                return;
            }
            #[cfg(target_os = "macos")]
            let ok = macos_cursor::hide();
            #[cfg(target_os = "windows")]
            let ok = windows_hide_system_cursors();
            if ok {
                self.hidden = true;
                #[cfg(target_os = "macos")]
                {
                    self.next_watchdog =
                        std::time::Instant::now() + std::time::Duration::from_millis(150);
                }
            }
        } else {
            if self.hidden {
                self.restore();
            }
        }
    }

    pub fn tick(&mut self) {
        #[cfg(target_os = "macos")]
        {
            let now = std::time::Instant::now();
            if self.hidden {
                if now >= self.next_watchdog {
                    self.next_watchdog = now + std::time::Duration::from_millis(150);
                    macos_cursor::keep_hidden();
                }
            } else if let Some(deadline) = self.restore_deadline {
                if now >= deadline {
                    macos_cursor::show_step();
                    macos_cursor::clear_background_prop();
                    self.restore_deadline = None;
                } else if now >= self.next_restore_attempt {
                    self.next_restore_attempt = now + std::time::Duration::from_millis(100);
                    if macos_cursor::is_visible() {
                        macos_cursor::clear_background_prop();
                        self.restore_deadline = None;
                    } else {
                        macos_cursor::show_step();
                    }
                }
            }
        }
    }

    pub fn restore(&mut self) {
        #[cfg(target_os = "macos")]
        {
            self.hidden = false;
            macos_cursor::show_step();
            let now = std::time::Instant::now();
            self.restore_deadline = Some(now + std::time::Duration::from_secs(3));
            self.next_restore_attempt = now + std::time::Duration::from_millis(50);
        }
        #[cfg(target_os = "windows")]
        {
            if self.hidden {
                windows_restore_system_cursors();
            }
            self.hidden = false;
        }
    }
}

impl Drop for SystemCursorGuard {
    fn drop(&mut self) {
        self.restore();
    }
}

#[cfg(target_os = "macos")]
mod macos_cursor {
    use std::ffi::{c_char, c_void};
    use std::sync::OnceLock;

    type DisplayIdFn = unsafe extern "C" fn() -> u32;
    type CursorDisplayFn = unsafe extern "C" fn(u32) -> i32;
    type CursorVisibleFn = unsafe extern "C" fn() -> i32;
    type MainConnectionFn = unsafe extern "C" fn() -> u32;
    type SetPropFn = unsafe extern "C" fn(u32, u32, *const c_void, *const c_void) -> i32;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithCString(
            allocator: *const c_void,
            cstr: *const c_char,
            encoding: u32,
        ) -> *const c_void;
        static kCFBooleanTrue: *const c_void;
        static kCFBooleanFalse: *const c_void;
    }

    struct Api {
        main_display: DisplayIdFn,
        hide: CursorDisplayFn,
        show: CursorDisplayFn,
        is_visible: CursorVisibleFn,
        set_prop: SetPropFn,
        cid: u32,
        key: usize,
        ktrue: usize,
        kfalse: usize,
    }

    unsafe fn sym<T: Copy>(handle: *mut c_void, name: &[u8]) -> Option<T> {
        let ptr = unsafe { libc::dlsym(handle, name.as_ptr().cast()) };
        if ptr.is_null() {
            None
        } else {
            Some(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&ptr) })
        }
    }

    pub fn is_available() -> bool {
        api().is_some()
    }

    fn api() -> Option<&'static Api> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(|| unsafe {
            let cg = libc::dlopen(
                c"/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics".as_ptr(),
                libc::RTLD_NOW,
            );
            let cf = libc::dlopen(
                c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation".as_ptr(),
                libc::RTLD_NOW,
            );
            if cg.is_null() || cf.is_null() {
                return None;
            }
            let mut sl = libc::dlopen(
                c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight".as_ptr(),
                libc::RTLD_NOW,
            );
            if sl.is_null() {
                sl = libc::RTLD_DEFAULT;
            }
            let key = CFStringCreateWithCString(
                std::ptr::null(),
                c"SetsCursorInBackground".as_ptr(),
                0x0800_0100,
            );
            if key.is_null() {
                return None;
            }
            let api = Api {
                main_display: sym(cg, b"CGMainDisplayID\0")?,
                hide: sym(cg, b"CGDisplayHideCursor\0")?,
                show: sym(cg, b"CGDisplayShowCursor\0")?,
                is_visible: sym(cg, b"CGCursorIsVisible\0")?,
                set_prop: sym(sl, b"CGSSetConnectionProperty\0")?,
                cid: sym::<MainConnectionFn>(sl, b"CGSMainConnectionID\0")?(),
                key: key as usize,
                ktrue: kCFBooleanTrue as usize,
                kfalse: kCFBooleanFalse as usize,
            };
            Some(api)
        })
        .as_ref()
    }

    fn on_main_thread() -> bool {
        objc2_foundation::MainThreadMarker::new().is_some()
    }

    pub fn is_visible() -> bool {
        if !on_main_thread() {
            return true;
        }
        let Some(api) = api() else { return true };
        unsafe { (api.is_visible)() != 0 }
    }

    pub fn hide() -> bool {
        if !on_main_thread() {
            return false;
        }
        let Some(api) = api() else { return false };
        unsafe {
            (api.set_prop)(
                api.cid,
                api.cid,
                api.key as *const c_void,
                api.ktrue as *const c_void,
            );
            if (api.is_visible)() == 0 {
                return true;
            }
            (api.hide)((api.main_display)()) == 0
        }
    }

    pub fn keep_hidden() {
        if !on_main_thread() {
            return;
        }
        let Some(api) = api() else { return };
        unsafe {
            if (api.is_visible)() != 0 {
                (api.hide)((api.main_display)());
            }
        }
    }

    pub fn show_step() {
        if !on_main_thread() {
            return;
        }
        let Some(api) = api() else { return };
        unsafe {
            // WindowServer ignores CGDisplayShowCursor from a background connection once
            // SetsCursorInBackground is false; keep it true until is_visible() confirms.
            (api.set_prop)(
                api.cid,
                api.cid,
                api.key as *const c_void,
                api.ktrue as *const c_void,
            );
            let display = (api.main_display)();
            for _ in 0..8 {
                (api.show)(display);
            }
        }
    }

    pub fn clear_background_prop() {
        if !on_main_thread() {
            return;
        }
        let Some(api) = api() else { return };
        unsafe {
            (api.set_prop)(
                api.cid,
                api.cid,
                api.key as *const c_void,
                api.kfalse as *const c_void,
            );
        }
    }
}

#[cfg(target_os = "windows")]
fn windows_hide_system_cursors() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateCursor, OCR_APPSTARTING, OCR_CROSS, OCR_HAND, OCR_IBEAM, OCR_NO, OCR_NORMAL,
        OCR_SIZEALL, OCR_SIZENESW, OCR_SIZENS, OCR_SIZENWSE, OCR_SIZEWE, OCR_UP, OCR_WAIT,
        SetSystemCursor,
    };
    let and_plane = [0xffu8; 128];
    let xor_plane = [0u8; 128];
    let mut any_ok = false;
    unsafe {
        for id in [
            OCR_NORMAL,
            OCR_IBEAM,
            OCR_WAIT,
            OCR_CROSS,
            OCR_UP,
            OCR_APPSTARTING,
            OCR_HAND,
            OCR_NO,
            OCR_SIZEALL,
            OCR_SIZENS,
            OCR_SIZEWE,
            OCR_SIZENWSE,
            OCR_SIZENESW,
        ] {
            let cursor = CreateCursor(
                std::ptr::null_mut(),
                0,
                0,
                32,
                32,
                and_plane.as_ptr().cast(),
                xor_plane.as_ptr().cast(),
            );
            if !cursor.is_null() {
                if SetSystemCursor(cursor, id) != 0 {
                    any_ok = true;
                } else {
                    windows_sys::Win32::UI::WindowsAndMessaging::DestroyCursor(cursor);
                }
            }
        }
    }
    any_ok
}

#[cfg(target_os = "windows")]
fn windows_restore_system_cursors() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_SETCURSORS, SPIF_SENDCHANGE, SystemParametersInfoW,
    };
    unsafe {
        SystemParametersInfoW(SPI_SETCURSORS, 0, std::ptr::null_mut(), SPIF_SENDCHANGE);
    }
}
