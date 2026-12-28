"""Compare isolated export time and process peak memory. Run after building the release examples."""
import ctypes
from pathlib import Path
import re
from statistics import median
import subprocess
import sys

def measure(command):
    with subprocess.Popen(command, stdout=subprocess.PIPE, text=True) as proc:
        output,_=proc.communicate()
        if proc.returncode:
            raise subprocess.CalledProcessError(proc.returncode, command)
        if sys.platform=="win32":
            import ctypes.wintypes as wt
            class Counters(ctypes.Structure):
                _fields_=[("size",wt.DWORD),("faults",wt.DWORD),("peak",ctypes.c_size_t),("rest",ctypes.c_size_t*7)]
            data=Counters()
            data.size=ctypes.sizeof(data)
            ok=ctypes.windll.psapi.GetProcessMemoryInfo(wt.HANDLE(int(proc._handle)),ctypes.byref(data),data.size)
            assert ok
            return output, round(data.peak/1024**2,2)
        return output,None

def main():
    exe=Path("target/release/examples/process"+(".exe" if sys.platform=="win32" else ""))
    folder=Path("target/reference")
    times=[]
    for _ in range(5):
        node,npeak=measure(["node","tests/reference.cjs","wkcmy","240"])
        rust,rpeak=measure([exe,folder/"colour.stl","wkcmy",folder/"rust-wkcmy.3mf"])
        print(node.strip(),rust.strip())
        a=float(node.split()[2])
        value,unit=re.search(r"triangles in ([0-9.]+)(ms|µs|s)",rust).groups()
        times.append([a,float(value)*{"s":1000,"ms":1,"µs":0.001}[unit],npeak,rpeak])
    print("Median (JS ms, Rust ms, JS peak MiB, Rust peak MiB)")
    print([median(col) if None not in col else None for col in zip(*times)])

if __name__=="__main__":
    main()
