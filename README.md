**ember** - minimal x64 windows profiler via ETW logging system and Win32 API ♨️

[Download](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.exe) | [Checksum](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.sha256)

Usage:

```terminaloutput
> sudo ember stats target\x86_64-pc-windows-msvc\release\examples\gemm.exe
instruction/cycle: 1.97
branch/instruction: 0.32
cpus-time: 17.62s (usr: 16.81s, knl: 0.81s)
syscalls: 522
llc-miss rate: 14.01%
branch-miss rate: 0.04%

> sudo ember sample target\x86_64-pc-windows-msvc\release\examples\gemm.exe
total samples: 17044 (unique: 383)
 samples  percent%   module+offset              function                        file:line                     
    2236     13.12   gemm.exe+0x15c46           fmaf                            <unavailable>                 
    1773     10.40   ucrtbase.dll+0x9b960       <unavailable>                   <unavailable>                 
    1230      7.22   gemm.exe+0x1df6            gemm::micro_kernel_4x4<true,true>  .../ember/examples/gemm.rs:128
     653      3.83   ucrtbase.dll+0x9b967       <unavailable>                   <unavailable>                 
     546      3.20   ucrtbase.dll+0x9b969       <unavailable>                   <unavailable>                 
     424      2.49   ucrtbase.dll+0x9b96e       <unavailable>                   <unavailable>                 
     321      1.88   gemm.exe+0x2da0            gemm::micro_kernel_4x4<true,false>  .../ember/examples/gemm.rs:132
     310      1.82   gemm.exe+0x3271            gemm::micro_kernel_4x4<true,false>  .../ember/examples/gemm.rs:132
     290      1.70   gemm.exe+0x2456            gemm::micro_kernel_4x4<true,true>  .../ember/examples/gemm.rs:132
     290      1.70   gemm.exe+0x3167            gemm::micro_kernel_4x4<true,false>  .../ember/examples/gemm.rs:132
     240      1.41   gemm.exe+0x2356            gemm::micro_kernel_4x4<true,true>  .../ember/examples/gemm.rs:132
     236      1.38   gemm.exe+0x2e17            gemm::micro_kernel_4x4<true,false>  .../ember/examples/gemm.rs:132
... and 371 more samples

stack samples: 16853 (unique: 50)
   self%    total%       function or modules+offset    
    0.00     99.99   ntdll.dll+0xc9c6c             
    0.00     99.99   kernel32.dll+0x2dda7          
    0.00     99.98   __scrt_common_main_seh        
    0.00     99.98   main                          
    0.00     99.98   std::sys::backtrace::__rust_begin_short_backtrace<void (*...
    0.01     99.98   gemm::main                    
    0.00     50.65   gemm::gemm_blocked<true,true> 
   34.61     50.65   gemm::micro_kernel_4x4<true,true>
    0.00     49.31   gemm::gemm_blocked<true,false>
   31.89     49.31   gemm::micro_kernel_4x4<true,false>
   13.28     13.28   fmaf                          
   10.53     10.53   ucrtbase.dll+0x9b960          
... and 38 more samples
```

Few caveats:

- needs to be run as administrator to access ETW logging system.
- small runs may not be accurate due to ETW logging system overhead.
- PMC counters may not be exposed or differ in name for different CPUs, they are hardcoded anyway.
- events emitted by ETW are parsed as 64-bit offsets, so this code is x64 only.
- target must be not create child processes, otherwise they won't be traced.