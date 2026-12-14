# Model of tests/run/stress_strings.pg: python3 tests/models/stress_strings.py > tests/run/stress_strings.out
def nxt(s): return (s*1103515245+12345) % 2147483648
seed=42; s="ab"; keep=s; parts=[]; acc=0; out=[]
for step in range(20000):
    seed=nxt(seed); op=(seed//65536)%12
    seed=nxt(seed); r=(seed//65536)%1000
    n=len(s)
    if op<=2: s=s+chr(97+r%5)
    elif op==3 and n>0:
        a=r%n; seed=nxt(seed); b=a+(seed//65536)%(n-a+1); s=s[a:b]
    elif op==4: s=s.replace("ab","c")
    elif op==5 and n<100: s=s*(r%3)
    elif op==6: parts=s.split("a"); acc+=len(parts)
    elif op==7:
        i=s.find("cd"); acc+= i if i>=0 else 1
    elif op==8: s=(" "+s+"  ").strip()
    elif op==9: keep=s
    elif op==10: s=s.upper().lower()
    elif op==11: s="e".join(parts)
    if len(s)>300: s=s[:50]
    if len(s)==0: s="d"
    if step%1000==0: out.append("%d %s %s %d"%(step,s,keep,acc))
out.append(s); out.append(keep)
print("\n".join(out))
