//! Utilidades Win32 para achar, fechar e esperar o navegador de um perfil.
//!
//! O Chrome/Edge cria, por `--user-data-dir`, uma janela de mensagens
//! `Chrome_MessageWindow` cujo titulo e o caminho dessa pasta. Isso permite
//! descobrir o navegador de um perfil sem varrer processos, inclusive um que ja
//! estava aberto antes deste app iniciar.

#[cfg(windows)]
mod imp {
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    type Hwnd = *mut c_void;
    type Handle = *mut c_void;
    type EnumProc = unsafe extern "system" fn(Hwnd, isize) -> i32;

    #[link(name = "user32")]
    extern "system" {
        fn FindWindowExW(parent: Hwnd, after: Hwnd, class: *const u16, title: *const u16) -> Hwnd;
        fn GetWindowThreadProcessId(h: Hwnd, pid: *mut u32) -> u32;
        fn EnumWindows(cb: EnumProc, lparam: isize) -> i32;
        fn IsWindowVisible(h: Hwnd) -> i32;
        fn PostMessageW(h: Hwnd, msg: u32, wparam: usize, lparam: isize) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
        fn CloseHandle(h: Handle) -> i32;
    }

    const HWND_MESSAGE: isize = -3;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_OBJECT_0: u32 = 0;
    const WM_COMMAND: u32 = 0x0111;
    /// IDC_EXIT do Chrome: o mesmo comando do menu "Sair".
    const IDC_EXIT: usize = 34031;

    fn wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(Some(0)).collect()
    }

    pub fn instance_pid(user_data: &Path) -> Option<u32> {
        let class = wide(OsStr::new("Chrome_MessageWindow"));
        let title = wide(user_data.as_os_str());
        unsafe {
            let h = FindWindowExW(
                HWND_MESSAGE as Hwnd,
                std::ptr::null_mut(),
                class.as_ptr(),
                title.as_ptr(),
            );
            if h.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            (pid != 0).then_some(pid)
        }
    }

    struct Ctx {
        pid: u32,
        posted: u32,
    }

    unsafe extern "system" fn post_exit(h: Hwnd, lparam: isize) -> i32 {
        let ctx = &mut *(lparam as *mut Ctx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == ctx.pid && IsWindowVisible(h) != 0 && PostMessageW(h, WM_COMMAND, IDC_EXIT, 0) != 0 {
            ctx.posted += 1;
        }
        1
    }

    pub fn request_exit(pid: u32) -> bool {
        let mut ctx = Ctx { pid, posted: 0 };
        unsafe {
            EnumWindows(post_exit, &mut ctx as *mut Ctx as isize);
        }
        ctx.posted > 0
    }

    pub fn wait_exit(pid: u32, ms: u32) -> bool {
        unsafe {
            let h = OpenProcess(SYNCHRONIZE, 0, pid);
            if h.is_null() {
                return true; // ja nao existe
            }
            let r = WaitForSingleObject(h, ms);
            CloseHandle(h);
            r == WAIT_OBJECT_0
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::Path;
    pub fn instance_pid(_: &Path) -> Option<u32> {
        None
    }
    pub fn request_exit(_: u32) -> bool {
        false
    }
    pub fn wait_exit(_: u32, _: u32) -> bool {
        true
    }
}

pub use imp::{instance_pid, request_exit, wait_exit};
