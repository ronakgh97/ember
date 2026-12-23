**ember** - minimal x64 windows profiler via ETW logging system and Win32 API ♨️

[Download](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.exe) | [Checksum](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.sha256)

Usage:

```terminaloutput
> ember help
ember is a minimal straightforward profiler for x64 Windows
Usage: ember <cmd> [flags...] <target-exe> [target-args...]
Modes:
  stats - collect performance counters and system metrics
  thread - collect thread scheduling events and analyze CPU utilization
  sample <events> - collect stack samples and aggregate them (events = timer/cache-miss/branch-miss

> sudo ember stats target\x86_64-pc-windows-msvc\release\examples\gemm.exe
instruction/cycle: 3.63
branch/instruction: 0.20
llc-miss rate: 20.01%
branch-miss rate: 0.00%
cpu-time: 10.62s (usr: 10.48s, knl: 0.14s)
syscalls: 1906
context switches: 6128
thread migrations: 1892

> sudo ember thread target\x86_64-pc-windows-msvc\release\examples\gemm.exe
clock time: 1.93s 
cpu time: 10.05s 
parallelism: 5.22%
 thread id  migrations  cpu time(s)  cpu util%  run time(s)  wait time(s)        longest wait(s)        start address 
     20144         297       1.8554      96.36       0.0040        0.0327  0.0325 (WrAlertByThreadId)  0x7ff6c2a91240 
     21540         337       1.8544      96.31       0.0038        0.0345  0.0344 (WrAlertByThreadId)  0x7ff6c2a91240 
     11056         415       1.8543      96.30       0.0029        0.0316  0.0314 (WrAlertByThreadId)  0x7ff6c2a91240 
     21764         386       1.7216      89.41       0.0029        0.1621  0.1621 (WrAlertByThreadId)  0x7ff6c2a91240 
      2364         227       1.4516      75.39       0.0042        0.4401  0.4399 (WrAlertByThreadId)  0x7ff6c2a91240 
     26420         281       1.2793      66.44       0.0030        0.6096  0.6093 (WrAlertByThreadId)  0x7ff6c2a91240 
     23016           7       0.0283       1.47       0.0024        1.8951  1.8943 (WrAlertByThreadId)  0x7ff6c2a9395c 
     15460           1       0.0003       0.01       0.0001        1.9210  1.9210 (WrQueue)            0x7ffe5fe34990 
     26096           2       0.0001       0.01       0.0000        1.9209  1.9209 (WrQueue)            0x7ffe5fe34990 
     19404           2       0.0001       0.00       0.0000        1.9211  1.9211 (WrQueue)            0x7ffe5fe34990 

> sudo ember sample timer target\x86_64-pc-windows-msvc\release\examples\gemm.exe
total samples: 10094 (unique: 347)
 samples  samples%  function or module+offset       file:line                      
    4592     45.49  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:151 
     175      1.73  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:155 
     122      1.21  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:155 
      97      0.96  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:155 
      89      0.88  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:155 
      81      0.80  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:154 
      72      0.71  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:155 
      71      0.70  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:151 
      65      0.64  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:155 
      56      0.55  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:155 
      54      0.53  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:137 
      53      0.53  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:137 
... and 335 more samples

stack samples: 10043 (unique: 27)
 self %  total %  function or module+offset      
   0.07   100.00  ntdll.dll                      
   0.00    99.96  kernel32.dll                   
   0.00    99.71  core::ops::function::FnOnce... 
   0.00    99.71  rayon_core::registry::Worke... 
   0.00    99.71  std::sys::backtrace::__rust... 
   0.00    99.71  std::sys::thread::windows::... 
   0.01    70.62  rayon::iter::plumbing::brid... 
  70.60    70.60  gemm::micro_kernel_4x4<true... 
   0.00    66.18  rayon_core::job::impl$4::ex... 
   0.00    66.14  rayon_core::join::join_cont... 
   0.01    29.09  rayon::iter::plumbing::brid... 
  29.07    29.07  gemm::micro_kernel_4x4<true... 
... and 15 more samples
```

Few caveats?:

- needs to be run as administrator to access ETW logging system.
- small runs may not be accurate due to ETW logging system overhead.
- PMC counters may not be exposed or differ in name for different CPUs, they are hardcoded anyway.
- events emitted by ETW are parsed as 64-bit offsets, so this code is x64 only (not that anybody cares).
- target must be not create child processes, otherwise they won't be traced.