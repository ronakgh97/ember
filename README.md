**ember** - minimal windows PMC counter reader via ETW logging system ♨️

```shell
sudo ember target\x86_64-pc-windows-msvc\release\examples\foo.exe
instructions/cycles: 0.06
llc-miss rate: 83.74%
branch-miss rate: 17.24%

sudo ember target\x86_64-pc-windows-msvc\release\examples\bar.exe
instructions/cycles: 1.84
llc-miss rate: 70.06%
branch-miss rate: 0.08%
```

Few caveats:

- needs to be run as administrator to access ETW logging system.
- small runs may not be accurate due to ETW logging system overhead.
- PMC counters may not be exposed or differ in name for different CPUs, they are hardcoded anyway.
- events emitted by ETW are parsed as 64-bit offsets, so this code is x64 only.
- target must be not create child processes, otherwise they won't be traced.