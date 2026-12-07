use anyhow::Result;
use ember::{PMCState, SessionDropGuard, stop};
use windows::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, PROFILE_SOURCE_INFO, TraceProfileSourceListInfo, TraceQueryInformation,
};
use windows::core::PCWSTR;

fn main() -> Result<()> {
    let mut args = std::env::args_os();
    let _ = args.next(); // skip program name

    let exe = args
        .next()
        .ok_or_else(|| anyhow::anyhow!("missing target exe"))?;
    let args = args.collect::<Vec<_>>();

    let state = Box::into_raw(Box::new(PMCState::default()));

    let session_handler = ember::start()?;
    let _guard = SessionDropGuard(session_handler);
    ember::configure(session_handler)?;

    let consumer = ember::consume(state)?;

    let mut target = std::process::Command::new(exe)
        .args(args)
        .stdout(std::process::Stdio::null())
        .spawn()?;
    let target_pid = target.id();
    let _status = target.wait()?;

    stop(session_handler)?;
    consumer
        .join()
        .map_err(|e| anyhow::anyhow!("failed to join consumer thread: {:?}", e))?;

    let s = unsafe { Box::from_raw(state) };

    let pmcs = ember::finalize(*s, target_pid)?;

    println!("{:?}", pmcs);
    Ok(())
}

#[allow(unused)]
fn available_pmc_src() -> Result<Vec<(u32, String)>> {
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

        let mut srcs = vec![];
        let mut p = buf.as_ptr() as *const u8;
        loop {
            let e = &*(p as *const PROFILE_SOURCE_INFO);
            srcs.push((e.Source, PCWSTR(e.Description.as_ptr()).to_string()?));
            if e.NextEntryOffset == 0 {
                break;
            }
            p = p.add(e.NextEntryOffset as usize);
        }
        Ok(srcs)
    }
}
