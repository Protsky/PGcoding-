# Model of tests/run/stress_maps.pg: python3 tests/models/stress_maps.py > tests/run/stress_maps.out
def nxt(s): return (s*1103515245+12345) % 2147483648
class SwapMap:
    """insertion order, and removal moves the last entry into the hole"""
    def __init__(s): s.k=[]; s.v=[]; s.i={}
    def set(s,k,v):
        if k in s.i: s.v[s.i[k]]=v
        else: s.i[k]=len(s.k); s.k.append(k); s.v.append(v)
    def remove(s,k):
        if k not in s.i: return None
        idx=s.i.pop(k); last=len(s.k)-1
        if idx!=last:
            s.k[idx],s.k[last]=s.k[last],s.k[idx]; s.v[idx],s.v[last]=s.v[last],s.v[idx]; s.i[s.k[idx]]=idx
        s.k.pop(); return s.v.pop()
    def get(s,k): return s.v[s.i[k]] if k in s.i else None
    def copy(s):
        c=SwapMap(); c.k=list(s.k); c.v=list(s.v); c.i=dict(s.i); return c
    def show(s): return "{" + ", ".join('"%s": %d'%(k,v) for k,v in zip(s.k,s.v)) + "}"
seed=42; h=SwapMap(); m={}; st=SwapMap(); old=h.copy(); old_show=old.show(); acc=0; out=[]
for step in range(30000):
    seed=nxt(seed); op=(seed//65536)%10
    seed=nxt(seed); r=(seed//65536)%300
    k="k%d"%r
    if op<=2: h.set(k,r); m[r]=k; st.set(r,())
    elif op==3:
        v=h.remove(k); acc+= v if v is not None else 1
    elif op==4:
        v=m.pop(r,None); acc+= len(v) if v is not None else 2
    elif op==5:
        if st.remove(r) is not None: acc+=3
    elif op==6:
        g=h.get(k); acc+=(g if g is not None else 7)+len(m.get(r,""))
        if r in st.i: acc+=5
    elif op==7:
        if old.show()!=old_show: out.append("copy changed at step %d"%step)
        old=h.copy(); old_show=old.show()
    elif op==8:
        g=h.get(k)
        if g is not None: h.set(k,g+1)
    elif op==9 and r%50==0: h=SwapMap()
    if step%2000==0: out.append("%d %d %d %d %d"%(step,len(h.k),len(m),len(st.k),acc))
out.append(h.show()); out.append("["+", ".join(str(x) for x in sorted(m))+"]"); out.append("["+", ".join(str(x) for x in st.k)+"]")
print("\n".join(out))
