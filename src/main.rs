use anyhow::{Result, anyhow};
use colored::Colorize;
use comfy_table::{Attribute, Cell, CellAlignment, ContentArrangement, Table};
use std::ffi::OsString;

use comfy_table::presets::NOTHING;
use ember::sym::{Image, Symbolizer};
use ember::{SampleCtx, SessionDropGuard, StatsCtx, ThreadCtx, available_pmcs, resolve_pmcs};
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_INFORMATION};

fn main() -> Result<()> {
    let mut args = std::env::args_os();
    let _ = args.next(); // skip program name

    let subcommand = args
        .next()
        .ok_or_else(|| anyhow!("missing mode: 'stats/thread/sample/help'"))?;

    match subcommand.to_str() {
        Some("stats") => {
            let target = args
                .next()
                .ok_or_else(|| anyhow!("missing target executable"))?;
            stats(target, args.collect())?;
        }
        Some("thread") => {
            let target = args
                .next()
                .ok_or_else(|| anyhow!("missing target executable"))?;
            thread(target, args.collect())?;
        }
        Some("sample") => {
            let flag = args
                .next()
                .ok_or_else(|| anyhow!("missing sample flags: 'timer/cache-miss/branch-miss'"))?
                .to_string_lossy()
                .to_string();
            if flag != "timer" && flag != "cache-miss" && flag != "branch-miss" {
                return Err(anyhow!(
                    "invalid sample flag: must be 'timer/cache-miss/branch-miss'"
                ));
            }

            let target = args
                .next()
                .ok_or_else(|| anyhow!("missing target executable"))?;
            sample(target, args.collect(), flag.as_str())?
        }
        Some("help") => {
            println!(
                "{}",
                "ember is a minimal straightforward profiler for x64 Windows".bold()
            );
            println!("Usage: ember <cmd> [flags...] <target-exe> [target-args...]");
            println!("Modes:");
            println!("  stats - collect performance counters and system metrics");
            println!("  thread - collect thread scheduling events and analyze CPU utilization");
            println!(
                "  sample <events> - collect stack samples and aggregate them (events = timer/cache-miss/branch-miss)"
            );
        }
        _ => {
            return Err(anyhow!(
                "invalid subcommand: must be 'stats/thread/sample/help'"
            ));
        }
    }

    Ok(())
}

fn stats(target_exe: OsString, args: Vec<OsString>) -> Result<()> {
    let flag = Arc::new(AtomicBool::new(false));
    let spinner_handle = start_spinner(Arc::clone(&flag));

    let pmcs = resolve_pmcs(&available_pmcs()?)?;

    let ctx = Box::into_raw(Box::new(StatsCtx::default()));
    let session_h = ember::start(ember::stats_flags())?;
    let _session_g = SessionDropGuard(session_h);

    ember::configure_pmc_event(session_h, &pmcs)?;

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
    flag.store(true, Ordering::Relaxed); // stop spinner
    let _ = spinner_handle.join();

    let cycles = stats.cycles;
    let instructions = stats.instructions;
    let llc_refs = stats.llc_refs;
    let llc_misses = stats.llc_misses;
    let branch_instructions = stats.branch_instructions;
    let branch_misses = stats.branch_mispredicts;

    let ipc = instructions as f64 / cycles as f64;
    let bpi = branch_instructions as f64 / instructions as f64;

    let llc_miss_rate = llc_misses as f64 / llc_refs as f64 * 100.0;
    let branch_miss_rate = branch_misses as f64 / branch_instructions as f64 * 100.0;

    let syscalls = stats.syscalls;
    let (usr_secs, knl_secs) = get_process_times(target_h)?;
    let cpu_secs = usr_secs + knl_secs;

    let cswitches = stats.cswitches;
    let tmigrations = stats.tmigrations;

    println!("instruction/cycle: {ipc:.2}");
    println!("branch/instruction: {bpi:.2}");
    println!("llc-miss rate: {llc_miss_rate:.2}%");
    println!("branch-miss rate: {branch_miss_rate:.2}%");

    println!("cpu-time: {cpu_secs:.2}s (usr: {usr_secs:.2}s, knl: {knl_secs:.2}s)");
    println!("syscalls: {syscalls}");

    println!("context switches: {cswitches}");
    println!("thread migrations: {tmigrations}");

    Ok(())
}

fn thread(target_exe: OsString, args: Vec<OsString>) -> Result<()> {
    let flag = Arc::new(AtomicBool::new(false));
    let spinner_handle = start_spinner(Arc::clone(&flag));

    let ctx = Box::into_raw(Box::new(ThreadCtx::default()));
    let session_h = ember::start(ember::thread_flags())?;
    let _session_g = SessionDropGuard(session_h);

    let consumer = ember::consume(ctx.cast(), ember::on_thread_event)?;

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
    flag.store(true, Ordering::Relaxed);
    let _ = spinner_handle.join();

    let cpu_busy = &stats.cpu_busy; // cpu -> busy time in ticks

    let system_qc = stats.freq as f64;
    let clock_time = stats.wall_time as f64 / system_qc; // in seconds
    let cpu_time = cpu_busy.values().sum::<i64>() as f64 / system_qc;
    let parallelism = cpu_time / clock_time;
    let threads = &stats.threads_stats;
    let non_idle_threads = stats
        .threads_stats
        .iter()
        .filter(|t| t.on_cpu_for as f64 / stats.wall_time as f64 > 0.02)
        .count();
    let parallelism_eff = parallelism / non_idle_threads as f64;
    let target_images = &stats.target_images;

    let target_image = target_filename(&target_exe.to_string_lossy());
    let mut sym = match sym_for(target_images, &target_image) {
        Some(s) => Some(s),
        None => {
            eprintln!("unable to find symbols for {target_image}");
            None
        }
    };

    let mut table = build_format_table(vec![
        header_cell("thread id", CellAlignment::Right),
        header_cell("migrations", CellAlignment::Right),
        header_cell("cpu time(s)", CellAlignment::Right),
        header_cell("cpu util%", CellAlignment::Right),
        header_cell("avg runtime(s)", CellAlignment::Right),
        header_cell("wait time(s)", CellAlignment::Right),
        header_cell("longest wait(s)", CellAlignment::Left),
        header_cell("start location", CellAlignment::Left),
    ]);

    for t in threads.iter() {
        let thread_id = t.tid;
        let on_cpu_for = t.on_cpu_for as f64 / system_qc;
        let total_waiting = t.waiting() as f64 / system_qc;
        let wait_list = t.wait_reasons;
        let avg_runtime = on_cpu_for / t.switch_ins as f64;
        let cpu_util = on_cpu_for / clock_time * 100.0;

        let (longest_wait, reason) = wait_list
            .iter()
            .enumerate()
            .max_by_key(|&(_, &time)| time)
            .map(|(i, &time)| (time as f64 / system_qc, ember::wait_reason(i)))
            .unwrap_or((0.0, "Unknown".to_string()));

        let start_location = stats.sym_start_addr(t.start_addr, &target_image, sym.as_mut())?;

        table.add_row(vec![
            Cell::new(thread_id).set_alignment(CellAlignment::Right),
            Cell::new(t.migrations).set_alignment(CellAlignment::Right),
            Cell::new(format!("{on_cpu_for:.4}")).set_alignment(CellAlignment::Right),
            Cell::new(format!("{cpu_util:.2}")).set_alignment(CellAlignment::Right),
            Cell::new(format!("{avg_runtime:.4}")).set_alignment(CellAlignment::Right),
            Cell::new(format!("{total_waiting:.4}")).set_alignment(CellAlignment::Right),
            Cell::new(format!("{longest_wait:.4} ({reason})")),
            Cell::new(start_location),
        ]);
    }

    println!(
        "clock time: {:.2}s \ncpu time: {:.2}s \nparallelism: {:.2} \nefficiency: {:.2}%",
        clock_time,
        cpu_time,
        parallelism,
        parallelism_eff * 100.0
    );
    println!("{table}");

    Ok(())
}

fn sample(target_exe: OsString, args: Vec<OsString>, event: &str) -> Result<()> {
    let flag = Arc::new(AtomicBool::new(false));
    let spinner_handle = start_spinner(Arc::clone(&flag));

    let pmcs = available_pmcs()?;
    let ctx = Box::into_raw(Box::new(SampleCtx::default()));
    let session_h = ember::start(ember::sample_flags())?;
    let _session_g = SessionDropGuard(session_h);

    ember::configure_sampling_event(session_h, &pmcs, event)?; // all default settings, I think, trust me
    // no change needed later, so fck it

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
    flag.store(true, Ordering::Relaxed); // stop spinner
    let _ = spinner_handle.join();

    let total_hits = &result.hits; // total hits on target
    let modules_info = &result.modules_info; // modules, offset, hits, (already sorted)
    let target_images = &result.target_images; // all loaded images in the target process

    // find full exe path and name for symbolization
    // this is just for string parsing, image.name is already the full path
    // we extract short name for comparison with modules_info.module
    let target_image = target_filename(&target_exe.to_string_lossy());
    let mut sym = match sym_for(target_images, &target_image) {
        Some(s) => Some(s),
        None => {
            eprintln!("unable to find symbols for {target_image}");
            None
        }
    };
    // let sym: Option<ember::Symbolizer> = None;

    const LIMIT: usize = 12;

    let truncate_str = |str: &str| -> String {
        if str.len() > 30 {
            let mut s = str.to_string();
            s.truncate(27);
            s.push_str("...");
            s.shrink_to_fit();
            s
        } else {
            str.to_string()
        }
    };

    let mut table = build_format_table(vec![
        header_cell("samples", CellAlignment::Right),
        header_cell("samples%", CellAlignment::Right),
        header_cell("function or module+offset", CellAlignment::Left),
        header_cell("file:line", CellAlignment::Left),
    ]);

    // iter through all the samples collected, and resolve symbols if possible
    let exe_img = target_images
        .iter()
        .find(|i| i.short_name().eq_ignore_ascii_case(&target_image));
    for (module, offset, hits) in modules_info.iter().take(LIMIT) {
        let (func, file_line) = match (&mut sym, exe_img) {
            // if symbolizer is available and the module matches the target exe, try to resolve the symbol
            (Some(s), Some(img)) if module.eq_ignore_ascii_case(img.short_name()) => {
                s.lookup(img.base + offset).unwrap_or((None, None))
            }
            // fallback to raw sites and modules with offsets
            _ => (None, None),
        };
        // prefer the resolved function name,
        // fallback to module+offset, and optionally the line number
        table.add_row(vec![
            Cell::new(hits).set_alignment(CellAlignment::Right),
            Cell::new(format!(
                "{:.2}",
                (*hits as f64 / *total_hits as f64) * 100.0
            ))
            .set_alignment(CellAlignment::Right),
            Cell::new(
                func.map(|f| truncate_str(&f))
                    .unwrap_or_else(|| format!("{module}+{offset:#x}")),
            ),
            Cell::new(
                file_line
                    .map(|(file, line)| format!("{}:{}", shorten_path(&file), line))
                    .unwrap_or_else(|| "<unavailable>".to_string()),
            ),
        ]);
    }

    println!(
        "total samples: {total_hits} (unique: {})",
        modules_info.len()
    );
    println!("{table}");
    if modules_info.len() > LIMIT {
        println!("... and {} more samples", modules_info.len() - LIMIT);
    }

    let funcs = &result.aggregate_stacksamples(&target_image, sym.as_mut());
    let stack_total: u64 = funcs.iter().map(|(_, _, self_hits)| *self_hits).sum();

    let mut table = build_format_table(vec![
        header_cell("self %", CellAlignment::Right),
        header_cell("total %", CellAlignment::Right),
        header_cell("function or module+offset", CellAlignment::Left),
    ]);

    for (func, total, self_hits) in funcs.iter().take(LIMIT) {
        table.add_row(vec![
            Cell::new(format!(
                "{:.2}",
                (*self_hits as f64 / stack_total as f64) * 100.0
            ))
            .set_alignment(CellAlignment::Right),
            Cell::new(format!(
                "{:.2}",
                (*total as f64 / stack_total as f64) * 100.0
            ))
            .set_alignment(CellAlignment::Right),
            Cell::new(truncate_str(func)),
        ]);
    }

    println!();
    println!("stack samples: {stack_total} (unique: {})", funcs.len());
    println!("{table}");
    if funcs.len() > LIMIT {
        println!("... and {} more samples", funcs.len() - LIMIT);
    }

    Ok(())
}

fn target_filename(p: &str) -> String {
    match p.rfind(['\\', '/']) {
        Some(i) => p[i + 1..].to_string(),
        None => p.to_string(),
    }
}

fn sym_for(imgs: &[Image], target_img: &str) -> Option<Symbolizer> {
    imgs.iter()
        .find(|img| img.short_name().eq_ignore_ascii_case(target_img))
        .and_then(|img| Symbolizer::new(img).ok())
}

fn spawn_target(target_exe: &OsString, args: Vec<OsString>) -> Result<Child> {
    let p = Command::new(target_exe)
        .args(args)
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| anyhow!("failed to spawn target process: {:?}", e))?;
    Ok(p)
}

fn shorten_path(path: &str) -> String {
    let parts: Vec<&str> = path.split('\\').filter(|s| !s.is_empty()).collect();
    match parts.len() {
        0 => path.to_string(),
        1 => parts[0].to_string(),
        2 => format!("{}/{}", parts[0], parts[1]),
        n => format!(".../{}/{}/{}", parts[n - 3], parts[n - 2], parts[n - 1]),
    }
}

fn start_spinner(stop_flag: Arc<AtomicBool>) -> JoinHandle<Result<()>> {
    std::thread::spawn(move || -> Result<()> {
        std::io::stdout().flush()?;
        const SPINNER: &[char] = &[
            '⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏', '◐', '◓', '◑', '◒', '◴', '◷', '◶',
            '◵', '◜', '◝', '◞', '◟', '◰', '◳', '◲', '◱', '◢', '◣', '◤', '◥', '▖', '▘', '▝', '▗',
            '▚', '▞', '▛', '▜', '▙', '▟', '▌', '▐', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█',
        ];

        print!("\x1b[?25l"); // hide cursor
        std::io::stdout().flush()?;

        let mut i = 0;
        while !stop_flag.load(Ordering::Relaxed) {
            print!("\r{}", SPINNER[i]);
            i = (i + 1) % SPINNER.len();
            std::io::stdout().flush()?;
            std::thread::sleep(std::time::Duration::from_millis((86 - i) as u64)); // speed up linearly
        }

        print!("\r\x1b[2K\x1b[?25h"); // erase line and show cursor
        std::io::stdout().flush()?;
        Ok(())
    })
}

fn build_format_table(header: Vec<Cell>) -> Table {
    let mut table = Table::default();
    table
        .load_style(NOTHING)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(header);
    table
}

fn header_cell(text: &str, align: CellAlignment) -> Cell {
    Cell::new(text)
        .add_attribute(Attribute::Bold)
        .set_alignment(align)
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
