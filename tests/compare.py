"""Compare decoded print geometry and filament data, ignoring archive timestamps."""
from pathlib import Path
from subprocess import run
import sys, zipfile, xml.etree.ElementTree as ET
from math import isclose

root = Path("target/reference")
exe = Path("target/release/examples/process" + (".exe" if sys.platform == "win32" else ""))
def decode(path):
    with zipfile.ZipFile(path) as f:
        xml=ET.fromstring(f.read("3D/3dmodel.model"))
        assert f.testzip() is None
        names=sorted(f.namelist())
    verts=[tuple(float(v.get(k)) for k in "xyz") for v in xml.iterfind(".//{*}vertex")]
    tris=[t.attrib for t in xml.iterfind(".//{*}triangle")]
    palette=[c.get("color").upper() for c in xml.iterfind(".//{*}color")]
    return verts,tris,palette,names
for mode in ["cmy","wcmy","kcmy","wkcmy","2c","solid"]:
    run(["node","tests/reference.cjs", mode,*sys.argv[1:]],check=True)
    out=root/f"rust-{mode}.3mf"
    run([exe,root/"colour.stl",mode,out],check=True)
    v,t,p,n=decode(root/f"{mode}.3mf")
    vv,tt,pp,nn=decode(out)
    assert n==nn and p==pp,(p,pp)
    # The only allowed extra geometry closes the web version's missing lower half-layer.
    def records(verts,tris):
        for tri in tris:
            pts=tuple(verts[int(tri[k])] for k in ('v1','v2','v3'))
            yield pts,{k:v for k,v in tri.items() if k not in ('v1','v2','v3')}
    expected=list(records(v,t))
    actual=list(records(vv,tt))
    if mode!='solid':
        from collections import Counter
        edges=Counter(tuple(sorted((a,b))) for pts,_ in actual for a,b in zip(pts,pts[1:]+pts[:1]))
        assert all(n==2 for n in edges.values()),"open or nonmanifold edges"
        actual=[(pts,k) for pts,k in actual if not (min(p[2] for p in pts)<0.04 and 0<max(p[2] for p in pts)<=0.040000001)]
    assert len(expected)==len(actual),(len(expected),len(actual))
    for (va,a),(vb,b) in zip(expected,actual):
        assert all(isclose(x,y,rel_tol=0,abs_tol=1e-8) for u,w in zip(va,vb) for x,y in zip(u,w)),(va,vb)
        assert a==b,(a,b)
    print("Matched",mode,len(v),"vertices,",len(t),"triangles")
