use anyhow::Result;
use ember::{SessionDropGuard, StatsCtx, available_pmcs, resolve_pmcs};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_INFORMATION};

fn main() -> Result<()> {
    let mut args = std::env::args_os();
    let _ = args.next(); // skip program name

    let exe = args
        .next()
        .ok_or_else(|| anyhow::anyhow!("missing target executable"))?;

    // // 'stats' or 'sample'
    // let mode = args
    //     .next()
    //     .ok_or_else(|| anyhow::anyhow!("missing mode: 'stats' or 'sample'"))?;
    //
    // match mode.to_str() {
    //     Some("stats") => {}
    //     Some("sample") => {}
    //     _ => return Err(anyhow::anyhow!("invalid mode: must be 'stats' or 'sample'")),
    // }

    let args = args.collect::<Vec<_>>();

    let pmcs = resolve_pmcs(&available_pmcs()?)?;
    let state = Box::into_raw(Box::new(StatsCtx::default()));

    let session_h = ember::start(ember::get_stats_flag())?;
    let _session_g = SessionDropGuard(session_h);
    ember::configure_pmc(session_h, &pmcs)?;

    let consumer = ember::consume(state.cast(), ember::on_stats_event)?;

    let mut target_process = std::process::Command::new(exe)
        .args(args)
        .stdout(std::process::Stdio::null())
        .spawn()?;
    let target_pid = target_process.id();
    let target_h = open_process(target_pid)?;
    let _process_guard = ProcessHandleGuard(target_h);
    target_process.wait()?;

    ember::stop(session_h)?;
    consumer
        .join()
        .map_err(|e| anyhow::anyhow!("failed to join consumer thread: {:?}", e))?;

    let s = unsafe { Box::from_raw(state) };
    let pmcs = ember::finalize(*s, pmcs, target_pid)?;

    let cycles = pmcs[0].1;
    let instructions = pmcs[1].1;
    let llc_ref = pmcs[2].1;
    let llc_miss = pmcs[3].1;
    let branch_instructions = pmcs[4].1;
    let branch_misses = pmcs[5].1;

    let ipc = instructions as f64 / cycles as f64;
    let bpi = branch_instructions as f64 / instructions as f64;

    let llc_miss_rate = llc_miss as f64 / llc_ref as f64 * 100.0;
    let branch_miss_rate = branch_misses as f64 / branch_instructions as f64 * 100.0;

    let (user_seconds, kernel_seconds) = get_process_times(target_h)?;
    let cpu_seconds = user_seconds + kernel_seconds;

    println!("instruction/cycle: {ipc:.2}");
    println!("branch/instruction: {bpi:.2}");

    println!("cpu-time: {cpu_seconds:.2}s (usr: {user_seconds:.2}s, knl: {kernel_seconds:.2}s)");

    println!("llc-miss rate: {llc_miss_rate:.2}%");
    println!("branch-miss rate: {branch_miss_rate:.2}%");

    Ok(())
}

// https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-openprocess
pub fn open_process(pid: u32) -> Result<HANDLE> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION, false, pid) }
        .map_err(|e| anyhow::anyhow!("failed to OpenProcess: {e}"))?;
    Ok(handle)
}

// https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes
pub fn get_process_times(handle: HANDLE) -> Result<(f64, f64)> {
    let mut kernel_time = FILETIME::default();
    let mut user_time = FILETIME::default();
    unsafe {
        GetProcessTimes(
            handle,
            &mut FILETIME::default(),
            &mut FILETIME::default(),
            &mut kernel_time,
            &mut user_time,
        )
        .map_err(|e| anyhow::anyhow!("failed to GetProcessTimes: {e}"))?;
    }

    let filetime_to_seconds = |ft: FILETIME| {
        let high = ft.dwHighDateTime as u64;
        let low = ft.dwLowDateTime as u64;
        // combine high and low parts into a single 64-bit value
        // this is fucking legacy windows shit
        let total_100ns = (high << 32) | low;
        total_100ns as f64 * 1e-7 // to seconds
    };

    Ok((
        filetime_to_seconds(user_time),
        filetime_to_seconds(kernel_time),
    ))
}

#[repr(C)]
#[derive(Debug, Clone)]
struct ProcessHandleGuard(HANDLE);
impl Drop for ProcessHandleGuard {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
