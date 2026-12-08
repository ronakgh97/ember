**ember** - minimal windows PMC counter reader via ETW logging system ♨️

```shell
sudo ember target\x86_64-pc-windows-msvc\release\examples\foo.exe
instruction/cycle: 0.08
branch/instruction: 0.22
llc-miss rate: 81.15%
branch-miss rate: 11.37%

sudo ember target\x86_64-pc-windows-msvc\release\examples\bar.exe
instruction/cycle: 1.94
branch/instruction: 0.07
llc-miss rate: 68.30%
branch-miss rate: 0.06%
```

Few caveats:

- needs to be run as administrator to access ETW logging system.
- small runs may not be accurate due to ETW logging system overhead.
- PMC counters may not be exposed or differ in name for different CPUs, they are hardcoded anyway.
- events emitted by ETW are parsed as 64-bit offsets, so this code is x64 only.
- target must be not create child processes, otherwise they won't be traced.