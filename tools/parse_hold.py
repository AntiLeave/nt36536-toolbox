import sys, os, statistics, json
W=os.path.join(os.environ['TEMP'],'nt36536')
ev=sys.argv[1] if len(sys.argv)>1 else os.path.join(W,'ev_hold2.txt')
sc=sys.argv[2] if len(sys.argv)>2 else os.path.join(W,'scan_hold2.txt')
# parse scan log
cmds=[]
for l in open(sc, errors='ignore'):
    l=l.strip()
    if l.startswith('t=') and ' cmd=' in l:
        p=l.split()
        t=int(p[0][2:]); c=int(p[1][4:],16)
        cmds.append((t,c,l))
print('scan cmds',len(cmds), ('first %s last %s' % (cmds[0][:2], cmds[-1][:2])) if cmds else '')
# active command window: [t, next t]
# parse evdev frames
frames=[]; cur=[]; curts=None
for l in open(ev, errors='ignore'):
    l=l.strip()
    if not (l.startswith('[') and ']' in l):
        # skip Terminated etc
        continue
    try:
        ts=float(l[1:l.index(']')])
    except: continue
    rest=l[l.index(']')+1:].split()
    if len(rest)!=3: continue
    typ,code,val=rest
    if typ=='0000' and code=='0000':
        frames.append((ts,list(cur))); cur=[]
    else:
        cur.append((typ,code,int(val,16)))
print('frames',len(frames),'span',frames[0][0],frames[-1][0])
# state machine
slots={}; state={}
sessions=[]; active=False; start=None; downs=0; ups=0
for ts,evs in frames:
    slot=0; changed_xy=False
    for typ,code,val in evs:
        if typ=='0003' and code=='002f': slot=val
        elif typ=='0003' and code=='0039':
            s=slots.setdefault(slot,[None,None,None,None])
            if val==0xffffffff:
                if s[0] is not None: ups+=1
                s[0]=None
            else:
                if s[0] is None: downs+=1
                s[0]=val
        elif typ=='0003' and code=='0035':
            s=slots.setdefault(slot,[None,None,None,None]); s[1]=val; changed_xy=True
        elif typ=='0003' and code=='0036':
            s=slots.setdefault(slot,[None,None,None,None]); s[2]=val; changed_xy=True
        elif typ=='0003' and code=='003a':
            s=slots.setdefault(slot,[None,None,None,None]); s[3]=val
    active_slots=[(i,tuple(v)) for i,v in slots.items() if v[0] is not None]
    frames[-1] if False else None
    state[ts]=(len(active_slots), tuple(active_slots), changed_xy)
print('downs',downs,'ups',ups,'sessions frames active',sum(1 for ts in state if state[ts][0]>0))
# print touch summary
prev_active=0
for ts,evs in frames:
    n,act,ch=state[ts]
    if n>0 and prev_active==0:
        print('DOWN',ts,act)
    if n==0 and prev_active>0:
        print('UP  ',ts)
    prev_active=n
# list intervals and map to active command
def cmd_at(tms):
    # latest cmd whose t <= tms, and within its window (next command time)
    res=None
    for i,(t,c,l) in enumerate(cmds):
        if t<=tms:
            res=(i,t,c)
        else: break
    return res
# analyze stationary frames: defined as frame in active session with coordinate unchanged from previous frame for that slot? Use frame-level changed_xy? Pressure-only updates not in ev? In this touchpanel, frames include x/y only when changed; so frames with no 0035/0036 are pressure-only or stationary frames.
rows=[]
prev_ts=None
for ts,evs in frames:
    n,act,ch=state[ts]
    if n>0:
        dt=(ts-prev_ts)*1000 if prev_ts is not None else None
        rows.append((ts,dt,ch,act))
    prev_ts=ts if n>0 else None
# group rows by command window
print('\nPer-command-window stats during touch (stationary frames = no XY change):')
bycmd={}
for ts,dt,ch,act in rows:
    tms=ts*1000
    ci=cmd_at(tms)
    key=ci[0] if ci else None
    bycmd.setdefault(key,[]).append((ts,dt,ch,act))
for i,(t,c,l) in enumerate(cmds):
    rr=bycmd.get(i,[])
    if not rr: continue
    stat=[dt for ts,dt,ch,act in rr if dt is not None and not ch and dt<100]
    mov=[dt for ts,dt,ch,act in rr if dt is not None and ch and dt<100]
    if not stat and not mov: continue
    med=statistics.median(stat) if stat else float('nan')
    medm=statistics.median(mov) if mov else float('nan')
    print(f"i={i:3d} t={t} cmd={c:02x}: n={len(rr):2d} stat={len(stat):2d} medStat={med:6.2f}ms mov={len(mov):2d} medMov={medm:6.2f}ms")
# timeline: 0.3s bins count stat frames median dt, coord changes
print('\n0.3s timeline:')
bins={}
for ts,dt,ch,act in rows:
    b=round(ts*1000/300)*0.3
    bins.setdefault(b,[]).append((ts,dt,ch))
for b in sorted(bins):
    arr=bins[b]; all_dt=[dt for ts,dt,ch in arr if dt is not None and dt<200]
    st=[dt for ts,dt,ch in arr if dt is not None and not ch and dt<200]
    mv=[dt for ts,dt,ch in arr if dt is not None and ch and dt<200]
    ci=cmd_at(b*1000+150); cc=f"{ci[2]:02x}" if ci else "--"
    if all_dt:
        print(f"t={b:5.1f} cmd={cc}: frames={len(arr):2d} stat={len(st):2d} mov={len(mv):2d} medAll={statistics.median(all_dt):5.2f} medStat={(statistics.median(st) if st else float('nan')):5.2f} medMov={(statistics.median(mv) if mv else float('nan')):5.2f}")
