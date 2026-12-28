"""Generate an OBJ, MTL and a four-colour PNG and check the printed colours."""
from pathlib import Path
from struct import pack
from subprocess import run
from zipfile import ZipFile
from xml.etree import ElementTree as ET
import sys
import zlib


def png():
    def chunk(kind, data):
        return pack(">I", len(data)) + kind + data + pack(">I", zlib.crc32(kind + data))
    # Top left cyan, top right magenta, bottom left yellow, bottom right black.
    rows = bytes.fromhex("00 00ffff ff00ff 00 ffff00 000000")
    return (bytes.fromhex("89504e470d0a1a0a")
            + chunk(b"IHDR", pack(">IIBBBBB", 2, 2, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


folder = Path("target/obj")
assets = folder / "materials" / "colour images"
assets.mkdir(parents=True, exist_ok=True)
(assets/"print map.png").write_bytes(png())
(folder/"materials"/"cube paint.mtl").write_text("""newmtl Printing Test
Kd 1 1 1
map_Kd -clamp on "colour images/print map.png"
newmtl underside
Kd 0 1 0
""")
obj = folder / "cube.obj"
obj.write_text("""mtllib materials/cube paint.mtl
v 0 0 0
v 12 0 0
v 12 12 0
v 0 12 0
v 0 0 12
v 12 0 12
v 12 12 12
v 0 12 12
vt 0 0
vt 1 0
vt 1 1
vt 0 1
vn 0 0 1
usemtl underside
f 4//1 3//1 2//1 1//1
usemtl Printing Test
f -4/-4/1 -3/-3/1 -2/-2/1 -1/-1/1
f 1/1 2/2 6/3 5/4
f 2/1 3/2 7/3 6/4
f 3/1 4/2 8/3 7/4
f 4/1 1/2 5/3 8/4
""")
exe = Path("target/release/examples/process" + (".exe" if sys.platform == "win32" else ""))
for mode in ("solid", "wkcmy"):
    dest=folder / f"cube-{mode}.3mf"
    run([exe, obj, mode, dest],check=True)
    with ZipFile(dest) as archive:
        root=ET.fromstring(archive.read("3D/3dmodel.model"))
    palette=[c.get("color")[1:7].upper() for c in root.iterfind(".//{*}color")]
    if mode=="solid":
        assert any(e.get("name")=="slic3rpe:MmPaintingVersion" and e.text=="1"
                   for e in root.findall("{*}metadata"))
        assert len(palette)==5
    paint_codes={0:None,1:"8",2:"0C",3:"1C",4:"2C"}
    mmu="{http://schemas.slic3r.org/3mf/2017/06}mmu_segmentation"
    vertices=[tuple(float(v.get(k)) for k in "xyz") for v in root.iterfind(".//{*}vertex")]
    edges={}
    seen=set()
    for t in root.iterfind(".//{*}triangle"):
        ids=[int(t.get(k)) for k in ("v1","v2","v3")]
        for i,j in zip(ids,ids[1:]+ids[:1]):
            k=tuple(sorted((i,j)))
            edges[k]=edges.get(k,0)+1
        x,y,z=(sum(vertices[i][k] for i in ids)/3 for k in range(3))
        slot=int(t.get("p1"))
        rgb=palette[slot]
        if mode=="solid":
            assert t.get("paint_color")==t.get(mmu)==paint_codes[slot]
        if z==12:
            expected=(("FFFF00","000000"),("00FFFF","FF00FF"))[y>=6][x>=6]
            assert rgb==expected,(mode,x,y,expected,rgb)
            seen.add(rgb)
        if z==0 and mode=="solid":
            assert rgb=="00FF00"
    assert len(seen)==4
    assert all(n==2 for n in edges.values()),"Open or nonmanifold edge"
    print(mode, "verified four UV quadrants, closed mesh and material assignments")
