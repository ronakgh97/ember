use anyhow::Result;
use windows::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, PROFILE_SOURCE_INFO, TraceProfileSourceListInfo, TraceQueryInformation,
};
use windows::core::PCWSTR;

fn main() -> Result<()> {
    fn available_sources() -> Result<Vec<(u32, String)>> {
        unsafe {
            let h = CONTROLTRACE_HANDLE::default();
            let mut len = 0u32;
            let _ = TraceQueryInformation(
                h,
                TraceProfileSourceListInfo,
                std::ptr::null_mut(),
                0,
                Some(&mut len),
            );
            let mut buf = vec![0u64; (len as usize).div_ceil(8)];
            TraceQueryInformation(
                h,
                TraceProfileSourceListInfo,
                buf.as_mut_ptr().cast(),
                len,
                Some(&mut len),
            )
            .ok()?;

            let mut out = Vec::new();
            let mut p = buf.as_ptr() as *const u8;
            loop {
                let e = &*(p as *const PROFILE_SOURCE_INFO);
                out.push((e.Source, PCWSTR(e.Description.as_ptr()).to_string()?));
                if e.NextEntryOffset == 0 {
                    break;
                }
                p = p.add(e.NextEntryOffset as usize);
            }
            Ok(out)
        }
    }

    dbg!(available_sources()?);

    Ok(())
}
