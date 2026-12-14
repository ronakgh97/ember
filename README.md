**ember** - minimal x64 windows profiler via ETW logging system and Win32 API ♨️

[Download](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.exe) | [Checksum](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.sha256)

Usage:

```terminaloutput
> sudo ember stats target\x86_64-pc-windows-msvc\release\examples\gemm.exe 
instruction/cycle: 1.99
branch/instruction: 0.32
cpus-time: 16.61s (usr: 16.34s, knl: 0.27s)
syscalls: 513
llc-miss rate: 10.04%
branch-miss rate: 0.01%

> sudo ember sample target\x86_64-pc-windows-msvc\release\examples\gemm.exe
total samples: 16356 (unique: 358)
 samples  percent%   module+offset              function                                  file:line                     
    2789     17.05   gemm.exe+0x1df6            gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:128
    1999     12.22   gemm.exe+0x15c46           fmaf                                      <unavailable>                 
    1252      7.65   ucrtbase.dll+0x9b960       <unavailable>                             <unavailable>                 
     632      3.86   ucrtbase.dll+0x9b967       <unavailable>                             <unavailable>                 
     444      2.71   ucrtbase.dll+0x9b969       <unavailable>                             <unavailable>                 
     384      2.35   ucrtbase.dll+0x9b96e       <unavailable>                             <unavailable>                 
     316      1.93   gemm.exe+0x2da0            gemm::micro_kernel_4x4<true,false>        .../ember/examples/gemm.rs:132
     259      1.58   gemm.exe+0x3271            gemm::micro_kernel_4x4<true,false>        .../ember/examples/gemm.rs:132
     256      1.57   gemm.exe+0x3167            gemm::micro_kernel_4x4<true,false>        .../ember/examples/gemm.rs:132
     231      1.41   gemm.exe+0x1df0            gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:128
     214      1.31   gemm.exe+0x2fa0            gemm::micro_kernel_4x4<true,false>        .../ember/examples/gemm.rs:132
     207      1.27   gemm.exe+0x2e17            gemm::micro_kernel_4x4<true,false>        .../ember/examples/gemm.rs:132
... and 346 more samples

stack samples: 16200 (unique: 42)
   self%    total%       function or modules+offset    
    0.00     99.99   __scrt_common_main_seh        
    0.00     99.99   kernel32.dll+0x2dda7          
    0.00     99.99   ntdll.dll+0xc9c6c             
    0.00     99.98   gemm::main                    
    0.00     99.98   main                          
    0.00     99.98   std::sys::backtrace::__rust_begin_short_backtrace<void (*...
    0.00     50.75   gemm::gemm_blocked<true,true> 
   39.14     50.75   gemm::micro_kernel_4x4<true,true>
    0.00     49.23   gemm::gemm_blocked<true,false>
   31.74     49.23   gemm::micro_kernel_4x4<true,false>
   12.35     12.35   fmaf                          
    7.73      7.73   ucrtbase.dll+0x9b960          
... and 30 more samples
```

Few caveats:

- needs to be run as administrator to access ETW logging system.
- small runs may not be accurate due to ETW logging system overhead.
- PMC counters may not be exposed or differ in name for different CPUs, they are hardcoded anyway.
- events emitted by ETW are parsed as 64-bit offsets, so this code is x64 only.
- target must be not create child processes, otherwise they won't be traced.