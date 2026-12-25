use anyhow::{Result, anyhow};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Diagnostics::Debug::{
    IMAGEHLP_LINEW64, SYM_LOAD_FLAGS, SYMBOL_INFO, SYMOPT_CASE_INSENSITIVE, SYMOPT_DEFERRED_LOADS,
    SYMOPT_LOAD_LINES, SYMOPT_UNDNAME, SymCleanup, SymFromAddr, SymGetLineFromAddrW64,
    SymInitializeW, SymLoadModuleExW, SymSetOptions,
};
use windows::core::PCWSTR;

#[repr(C)]
#[derive(Debug, Clone)]
pub struct Image {
    pub pid: u32,     // process id, the image belongs to
    pub base: u64,    // base address of the image in memory
    pub size: u64,    // size of the image in bytes
    pub name: String, // absolute path of the image file
}
impl Image {
    #[inline(always)]
    pub fn short_name(&self) -> &str {
        match self.name.rsplit('\\').next() {
            Some(name) => name,
            None => self.name.as_str(),
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone)]
pub struct Symbolizer {
    h: HANDLE,
    buf: Vec<u64>, // buffer for SYMBOL_INFO struct, must be aligned to 8 bytes
}
type SymbolInfo = (Option<String>, Option<(String, u32)>); // function name, (file name, line number)
impl Symbolizer {
    const MAX_SYM_NAME: usize = 8192 * 2;
    #[inline(always)]
    pub fn new(target_image: &Image) -> Result<Self> {
        unsafe {
            let mut target_utf16: Vec<u16> = target_image.name.encode_utf16().collect();
            target_utf16.push(0); // null terminator for C string
            target_utf16.shrink_to_fit();

            // https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/nf-dbghelp-symsetoptions
            // set symbol options
            SymSetOptions(
                SYMOPT_DEFERRED_LOADS
                    | SYMOPT_UNDNAME
                    | SYMOPT_LOAD_LINES
                    | SYMOPT_CASE_INSENSITIVE,
            );
            // hprocess should be unique non-zero, not some process handle
            // just an identifier for the symbolizer instance, does not get dereferenced
            let h = HANDLE(std::ptr::dangling_mut::<core::ffi::c_void>());
            SymInitializeW(h, PCWSTR::null(), false)?; // false=allowed exited process

            // load target module into the symbolizer
            // https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/nf-dbghelp-symloadmoduleexw
            let r = SymLoadModuleExW(
                h,                               // handle process
                None,                            // handle module file
                PCWSTR(target_utf16.as_ptr()),   // module file name
                PCWSTR::null(),                  // module name, dbghelp sets it
                target_image.base,               // loaded address of dll
                target_image.size as u32,        // dll bytes size
                None,                            // MODLOAD_DATA, optional
                Some(SYM_LOAD_FLAGS::default()), // flags, optional
            );
            if r == 0 {
                let _ = SymCleanup(h);
                return Err(anyhow!("failed to SymLoadModuleExW"));
            }

            let buf = vec![
                0u64;
                (size_of::<SYMBOL_INFO>() + Self::MAX_SYM_NAME)
                    .div_ceil(align_of::<SYMBOL_INFO>()) // must be aligned to 8 bytes, for SYMBOL_INFO struct
            ];

            Ok(Self { h, buf })
        }
    }
    #[inline(always)]
    pub fn lookup(&mut self, addr: u64) -> Result<SymbolInfo> {
        let (mut func, mut file_line) = (None, None);
        unsafe {
            let syms = self.buf.as_mut_ptr() as *mut SYMBOL_INFO;
            (*syms).SizeOfStruct = size_of::<SYMBOL_INFO>() as u32;
            (*syms).MaxNameLen = Self::MAX_SYM_NAME as u32;
            // (*syms).Address = addr;

            let mut displ = 0u64;
            if SymFromAddr(self.h, addr, Some(&mut displ), syms).is_ok() {
                func = Some(
                    std::ffi::CStr::from_ptr((*syms).Name.as_ptr().cast())
                        .to_string_lossy()
                        .to_string(),
                );
            }

            let mut line = IMAGEHLP_LINEW64 {
                SizeOfStruct: size_of::<IMAGEHLP_LINEW64>() as u32,
                ..Default::default()
            };

            let mut displ_line = 0u32;
            if SymGetLineFromAddrW64(self.h, addr, &mut displ_line, &mut line).is_ok() {
                file_line = Some((line.FileName.to_string()?, line.LineNumber));
            }
        }

        Ok((func, file_line))
    }
}
impl Drop for Symbolizer {
    fn drop(&mut self) {
        unsafe {
            let _ = SymCleanup(self.h);
        }
    }
}
