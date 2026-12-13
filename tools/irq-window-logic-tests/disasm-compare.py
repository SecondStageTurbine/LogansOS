# SPDX-License-Identifier: MPL-2.0
# Relay 973 §6: compare two kernels function by function, normalizing only
# addresses, symbol targets and crate hashes. Usage: python3 disasm-compare.py OFF.elf ON.elf
import re,sys,subprocess
def funcs(path):
    out=subprocess.run(['objdump','-d','--no-show-raw-insn','-M','intel',path],capture_output=True,text=True).stdout
    fs={}; name=None; body=[]
    for line in out.splitlines():
        m=re.match(r'^[0-9a-f]+ <(.*)>:$',line)
        if m:
            if name: fs[name]=body
            name=re.sub(r'Cs[0-9A-Za-z]+_','CsX_',m.group(1)); body=[]
            continue
        m=re.match(r'^\s*[0-9a-f]+:\s+(.*)$',line)
        if m and name:
            ins=m.group(1)
            ins=re.sub(r'<[^>]*>','<sym>',ins)
            ins=re.sub(r'0x[0-9a-f]+','0xN',ins)
            ins=re.sub(r'\b[0-9a-f]{6,}\b','ADDR',ins)
            body.append(ins.strip())
    if name: fs[name]=body
    return fs
a=funcs(sys.argv[1]); b=funcs(sys.argv[2])
print('functions', len(a), len(b))
print('only in off', sorted(set(a)-set(b))[:10])
print('only in on', sorted(set(b)-set(a))[:10])
diff=[k for k in set(a)&set(b) if a[k]!=b[k]]
print('bodies differ', len(diff), diff[:10])
print('sti in on but not off', sum(l.startswith('sti') for v in b.values() for l in v), sum(l.startswith('sti') for v in a.values() for l in v))
