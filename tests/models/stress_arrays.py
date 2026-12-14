# Model of tests/run/stress_arrays.pg: python3 tests/models/stress_arrays.py > tests/run/stress_arrays.out
def nxt(s): return (s*1103515245+12345) % 2147483648
def show(a): return "[" + ", ".join('"%s"' % x for x in a) + "]"
seed=42; xs=[]; snap=[]; snap_show=show(snap); total=0; out=[]
for step in range(20000):
    seed=nxt(seed); op=(seed//65536)%13
    seed=nxt(seed); r=(seed//65536)%1000
    n=len(xs)
    if op<=2: xs.append("s%d"%r)
    elif op==3:
        if xs: total+=len(xs.pop())
        else: total+=1
    elif op==4: xs.insert(r%(n+1),"i%d"%r)
    elif op==5 and n>0: total+=len(xs.pop(r%n))
    elif op==6: xs.sort()
    elif op==7: xs.reverse()
    elif op==8 and n>0:
        a=r%n; seed=nxt(seed); b=a+(seed//65536)%(n-a+1); xs=xs[a:b]
    elif op==9 and n<200: xs=xs+snap
    elif op==10:
        if show(snap)!=snap_show: out.append("snapshot changed at step %d"%step)
        snap=list(xs); snap_show=show(snap)
    elif op==11 and n>0: xs[r%n]=xs[r%n]+"x"
    elif op==12:
        if r%10==0: xs.clear()
        elif n<30: xs=xs*2
    if len(xs)>400: xs=xs[:100]
    if step%1000==0: out.append("%d %d %d %d"%(step,len(xs),total,len(",".join(xs))))
out.append(show(xs)); out.append(show(snap))
print("\n".join(out))
