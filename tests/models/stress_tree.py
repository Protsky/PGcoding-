# Model of tests/run/stress_tree.pg: python3 tests/models/stress_tree.py > tests/run/stress_tree.out
import sys
sys.setrecursionlimit(100000)
def nxt(s): return (s*1103515245+12345) % 2147483648
# the same unbalanced BST, persistent (tuples)
def insert(t,k,v):
    if t is None: return (None,k,v,None)
    l,x,w,r=t
    if k<x: return (insert(l,k,v),x,w,r)
    if k>x: return (l,x,w,insert(r,k,v))
    return (l,x,v,r)
def min_entry(t):
    l,x,w,r=t
    return (x,w) if l is None else min_entry(l)
def delete(t,k):
    if t is None: return None
    l,x,w,r=t
    if k<x: return (delete(l,k),x,w,r)
    if k>x: return (l,x,w,delete(r,k))
    if r is None: return l
    m,mw=min_entry(r); return (l,m,mw,delete(r,m))
def size(t): return 0 if t is None else size(t[0])+1+size(t[3])
def depth(t): return 0 if t is None else 1+max(depth(t[0]),depth(t[3]))
def walk(t,out):
    if t is None: return
    walk(t[0],out); out.append("%d=%s"%(t[1],t[2])); walk(t[3],out)
seed=42; t=None; saved=None; saved_n=0; out=[]
for step in range(20000):
    seed=nxt(seed); op=(seed//65536)%7
    seed=nxt(seed); k=(seed//65536)%500
    if op<=2: t=insert(t,k,"v%d"%step)
    elif op<=4: t=delete(t,k)
    elif op==5:
        if size(saved)!=saved_n: out.append("saved tree changed at step %d"%step)
        saved=t; saved_n=size(t)
    elif k%100==0: t=None
    if step%2000==0: out.append("%d %d %d"%(step,size(t),depth(t)))
o=[]; walk(t,o); out.append(" ".join(o))
o2=[]; walk(saved,o2); out.append(str(len(o2)))
print("\n".join(out))
