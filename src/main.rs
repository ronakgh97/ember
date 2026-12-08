use anyhow::Result;
use ember::{PMCState, SessionDropGuard, available_pmcs, resolve_pmcs, stop};

fn main() -> Result<()> {
    let mut args = std::env::args_os();
    let _ = args.next(); // skip program name

    let exe = args
        .next()
        .ok_or_else(|| anyhow::anyhow!("missing target exe"))?;
    let args = args.collect::<Vec<_>>();

    let pmcs = resolve_pmcs(&available_pmcs()?)?;
    let state = Box::into_raw(Box::new(PMCState::default()));

    let session = ember::start()?;
    let _guard = SessionDropGuard(session);
    ember::configure(session, &pmcs)?;

    let consumer = ember::consume(state)?;

    let mut target = std::process::Command::new(exe)
        .args(args)
        .stdout(std::process::Stdio::null())
        .spawn()?;
    let target_pid = target.id();
    let _status = target.wait()?;

    stop(session)?;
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

    println!("instruction/cycle: {ipc:.2}");
    println!("branch/instruction: {bpi:.2}");

    println!("llc-miss rate: {llc_miss_rate:.2}%");
    println!("branch-miss rate: {branch_miss_rate:.2}%");

    Ok(())
}
