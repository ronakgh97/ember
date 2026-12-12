use anyhow::{Result, anyhow};
use ember::{
    SampleCtx, SessionDropGuard, StatsCtx, available_pmcs, enable_system_profile_privilege,
    resolve_pmcs,
};
use std::ffi::OsString;
use std::process::{Child, Command, Stdio};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_INFORMATION};

fn main() -> Result<()> {
    let mut args = std::env::args_os();
    let _ = args.next(); // skip program name

    // 'stats' or 'sample'
    let mode = args
        .next()
        .ok_or_else(|| anyhow!("missing mode: 'stats' or 'sample'"))?;

    // target executable and its arguments
    let exe = args
        .next()
        .ok_or_else(|| anyhow!("missing target executable"))?;
    let args = args.collect::<Vec<_>>();

    match mode.to_str() {
        Some("stats") => {
            stats(exe, args)?;
        }
        Some("sample") => {
            sample(exe, args)?;
        }
        _ => return Err(anyhow!("invalid mode: must be 'stats' or 'sample'")),
    }

    Ok(())
}

fn stats(target_exe: OsString, args: Vec<OsString>) -> Result<()> {
    let pmcs = resolve_pmcs(&available_pmcs()?)?;
    let ctx = Box::into_raw(Box::new(StatsCtx::default()));

    enable_system_profile_privilege()?;
    let session_h = ember::start(ember::stats_flags())?;
    let _session_g = SessionDropGuard(session_h);
    ember::configure_pmc(session_h, &pmcs)?;

    let consumer = ember::consume(ctx.cast(), ember::on_stats_event)?;

    let mut target_process = spawn_target(&target_exe, args)?;
    let target_pid = target_process.id();
    let target_h = open_process(target_pid)?;
    let _process_guard = ProcessHandleGuard(target_h);
    target_process.wait()?;

    ember::stop(session_h)?;
    consumer
        .join()
        .map_err(|e| anyhow!("failed to join consumer thread: {:?}", e))?;

    let c = unsafe { Box::from_raw(ctx) };
    let stats = c.finalize(target_pid)?;

    let cycles = stats[0].1;
    let instructions = stats[1].1;
    let llc_ref = stats[2].1;
    let llc_miss = stats[3].1;
    let branch_instructions = stats[4].1;
    let branch_misses = stats[5].1;
    let syscalls = stats[6].1;

    let ipc = instructions as f64 / cycles as f64;
    let bpi = branch_instructions as f64 / instructions as f64;

    let llc_miss_rate = llc_miss as f64 / llc_ref as f64 * 100.0;
    let branch_miss_rate = branch_misses as f64 / branch_instructions as f64 * 100.0;

    let (usr_secs, knl_secs) = get_process_times(target_h)?;
    let cpu_secs = usr_secs + knl_secs;

    println!("instruction/cycle: {ipc:.2}");
    println!("branch/instruction: {bpi:.2}");

    println!("cpus-time: {cpu_secs:.2}s (usr: {usr_secs:.2}s, knl: {knl_secs:.2}s)");
    println!("syscalls: {syscalls}");

    println!("llc-miss rate: {llc_miss_rate:.2}%");
    println!("branch-miss rate: {branch_miss_rate:.2}%");

    Ok(())
}

fn sample(target_exe: OsString, args: Vec<OsString>) -> Result<()> {
    let pmcs = available_pmcs()?;
    let ctx = Box::into_raw(Box::new(SampleCtx::default()));

    enable_system_profile_privilege()?;
    let session_h = ember::start(ember::sample_flags())?;
    let _session_g = SessionDropGuard(session_h);
    ember::configure_interval(session_h, &pmcs, 1)?; // default 1ms interval,
    // no change needed later fck it

    let consumer = ember::consume(ctx.cast(), ember::on_sample_event)?;

    let mut target_process = spawn_target(&target_exe, args)?;
    let target_pid = target_process.id();
    target_process.wait()?;

    ember::stop(session_h)?;
    consumer
        .join()
        .map_err(|e| anyhow!("failed to join consumer thread: {:?}", e))?;

    let c = unsafe { Box::from_raw(ctx) };
    let result = c.finalize(target_pid)?;

    let sites_hits = result.sites; // sites, offset, hits
    let total_hits = result.hits; // total hits on target

    // find full exe path and name for symbolization
    let exe_path = std::fs::canonicalize(&target_exe)
        .map_err(|e| anyhow!("failed to canonicalize target executable path: {:?}", e))?
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();
    let exe_name = std::path::Path::new(&target_exe)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .expect("failed to get target executable name");
    let exe_img = result
        .images
        .iter()
        .find(|i| i.short_name().eq_ignore_ascii_case(&exe_name));

    let sym = exe_img.and_then(|img| {
        ember::Symbolizer::new(&exe_path, img)
            .map_err(|e| eprintln!("unable to find symbols for {exe_name}: {e}"))
            .ok()
    });
    // let sym: Option<ember::Symbolizer> = None;

    let short_path = |path: &str| -> String {
        let parts: Vec<&str> = path.split('\\').filter(|s| !s.is_empty()).collect();

        match parts.len() {
            0 => path.to_string(),
            1 => parts[0].to_string(),
            2 => format!("{}/{}", parts[0], parts[1]),
            n => format!(".../{}/{}/{}", parts[n - 3], parts[n - 2], parts[n - 1]),
        }
    };

    const LIMIT: usize = 12;

    println!("total samples: {total_hits}");
    println!("unique samples: {}", sites_hits.len());
    println!();
    println!(
        "{:>8}  {:>8}  {:<30}  {:<40}  {:<30}",
        "hits", "percent", "module+offset", "function", "file:line"
    );
    // iter through all the samples collected, and resolve symbols if possible
    for (module, offset, hits) in sites_hits.iter().take(LIMIT) {
        let (func, file_line) = match (&sym, exe_img) {
            // if symbolizer is available and the module matches the target exe, try to resolve the symbol
            (Some(s), Some(img)) if module.eq_ignore_ascii_case(&exe_name) => {
                s.lookup(img.base_addr() + offset).unwrap_or((None, None))
            }
            // fallback to raw sites and modules with offsets
            _ => (None, None),
        };
        // print always the module and offset,
        // and optionally the function name and line number
        println!(
            "{:>8}  {:>7.2}%  {:<30}  {:<40}  {:<30}",
            hits,
            (*hits as f64 / total_hits as f64) * 100.0,
            format!("{module}+{offset:#x}"),
            func.unwrap_or("<unavailable>".to_string()),
            file_line
                .map(|(file, line)| format!("{}:{}", short_path(&file), line))
                .unwrap_or("<unavailable>".to_string())
        );
    }

    if sites_hits.len() > LIMIT {
        println!("... and {} more samples", sites_hits.len() - LIMIT);
    }

    Ok(())
}

fn spawn_target(target_exe: &OsString, args: Vec<OsString>) -> Result<Child> {
    let p = Command::new(target_exe)
        .args(args)
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| anyhow!("failed to spawn target process: {:?}", e))?;
    Ok(p)
}

// these are addons, not related to core ETW system

// https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-openprocess
fn open_process(pid: u32) -> Result<HANDLE> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION, false, pid) }
        .map_err(|e| anyhow::anyhow!("failed to OpenProcess: {e}"))?;
    Ok(handle)
}

// https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes
fn get_process_times(handle: HANDLE) -> Result<(f64, f64)> {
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
