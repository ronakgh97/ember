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
  sample <events> - collect stack samples and aggregate them (events = timer/cache-miss/branch-miss)

> sudo ember stats target\x86_64-pc-windows-msvc\release\examples\gemm.exe
instruction/cycle: 4.14
branch/instruction: 0.20
llc-miss rate: 13.78%
branch-miss rate: 0.00%
cpu-time: 9.28s (usr: 9.19s, knl: 0.09s)
syscalls: 1870
context switches: 4524
thread migrations: 1331

> sudo ember thread target\x86_64-pc-windows-msvc\release\examples\gemm.exe
clock time: 1.77s 
cpu time: 9.26s 
parallelism: 5.24 
efficiency: 87.35%
 thread id  migrations  cpu time(s)  cpu util%  avg runtime(s)  wait time(s)  longest wait(s)             start location          
     17620         282       1.7224      97.48          0.0035        0.0034  0.0032 (WrAlertByThreadId)  __dyn_tls_init_callback 
     11956         214       1.7208      97.39          0.0046        0.0114  0.0111 (WrAlertByThreadId)  __dyn_tls_init_callback 
     26592         338       1.7201      97.35          0.0032        0.0042  0.0041 (WrAlertByThreadId)  __dyn_tls_init_callback 
      9472         193       1.5286      86.51          0.0044        0.2020  0.2019 (WrAlertByThreadId)  __dyn_tls_init_callback 
     19948         250       1.3533      76.59          0.0036        0.3758  0.3757 (WrAlertByThreadId)  __dyn_tls_init_callback 
       648         166       1.1894      67.31          0.0036        0.5421  0.5421 (WrAlertByThreadId)  __dyn_tls_init_callback 
     30280           9       0.0260       1.47          0.0016        1.7373  1.7364 (WrAlertByThreadId)  __dyn_tls_init_callback 
     22648           0       0.0001       0.01          0.0000        1.7608  1.7608 (WrQueue)            ntdll.dll+0x24990       
     29604           3       0.0001       0.01          0.0000        1.7607  1.7607 (WrQueue)            ntdll.dll+0x24990    

> sudo ember sample timer target\x86_64-pc-windows-msvc\release\examples\gemm.exe
total samples: 9550 (unique: 343)
 samples  samples%  function or module+offset       file:line                      
    4029     42.19  gemm::gemm_blocked<true,true>   .../ember/examples/gemm.rs:84  
     219      2.29  gemm::gemm_blocked<true,true>   .../ember/examples/gemm.rs:89  
     109      1.14  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:109 
      91      0.95  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:130 
      83      0.87  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:132 
      80      0.84  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:128 
      80      0.84  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:132 
      73      0.76  gemm::gemm_blocked<true,true>   .../ember/examples/gemm.rs:89  
      67      0.70  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:131 
      66      0.69  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:130 
      56      0.59  gemm::gemm_blocked<true,true>   .../ember/examples/gemm.rs:84  
      55      0.58  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:109 
... and 331 more samples

stack samples: 9496 (unique: 24)
 self %  total %  function or module+offset      
   0.04   100.00  ntdll.dll                      
   0.00    99.97  __dyn_tls_init_callback        
   0.00    99.97  kernel32.dll                   
   0.01    99.96  gemm::micro_kernel_4x4<true... 
   0.00    99.72  core::ptr::drop_glue<alloc:... 
   0.00    99.72  std::sys::io::error::window... 
   0.00    65.19  core::str::pattern::StrSear... 
   0.00    60.87  gemm::main                     
  55.45    55.47  gemm::gemm_blocked<true,true>  
  30.30    30.30  gemm::micro_kernel_4x4<true... 
   0.00    24.77  core::fmt::num::imp::impl$1... 
   0.00    22.66  main                           
... and 12 more samples
```

Few caveats?:

- needs to be run as administrator to access ETW logging system.
- small runs may not be accurate due to ETW logging system overhead.
- PMC counters may not be exposed or differ in name for different CPUs, they are hardcoded anyway.
- events emitted by ETW are parsed as 64-bit offsets, so this code is x64 only (not that anybody cares).
- target must be not create child processes, otherwise they won't be traced.