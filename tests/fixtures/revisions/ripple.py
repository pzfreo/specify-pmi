# A 100 x 60 x 10 block whose top is one B-spline face, flat along its border, with an up-and-down
# ripple of parameter A inside: volume, the face's middle and its mean direction stay the same
# whatever A is (pzfreo/quiddity#1000). `ripple.old` is A = 1, `ripple.new` A = 2: 0.65 mm higher.
# Run: python ripple.py OUTDIR 1.0 2.0 (build123d), rename, then gzip -9 -n.
import sys, math
from OCP.gp import gp_Pnt
from OCP.GeomAbs import GeomAbs_Shape
from OCP.TColgp import TColgp_Array2OfPnt
from OCP.GeomAPI import GeomAPI_PointsToBSplineSurface
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_Sewing, BRepBuilderAPI_MakePolygon, BRepBuilderAPI_MakeSolid
from OCP.TopoDS import TopoDS
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from build123d import Solid, export_step
def block(A):
    n,m=25,17; a=TColgp_Array2OfPnt(1,n,1,m)
    for i in range(n):
        for j in range(m):
            x,y=100*i/(n-1),60*j/(m-1); w=(math.sin(math.pi*x/100)*math.sin(math.pi*y/60))**2
            a.SetValue(i+1,j+1,gp_Pnt(x,y,10+A*w*math.sin(2*math.pi*x/100)))
    top=BRepBuilderAPI_MakeFace(GeomAPI_PointsToBSplineSurface(a,3,8,GeomAbs_Shape.GeomAbs_C2,1e-7).Surface(),1e-7).Face()
    def poly(*p):
        w=BRepBuilderAPI_MakePolygon()
        for q in p: w.Add(gp_Pnt(*q))
        w.Close(); return BRepBuilderAPI_MakeFace(w.Wire()).Face()
    c=[(0,0),(100,0),(100,60),(0,60)]
    s=BRepBuilderAPI_Sewing(1e-4); s.Add(top); s.Add(poly(*[(x,y,0) for x,y in c]))
    for i in range(4):
        (x,y),(u,v)=c[i],c[(i+1)%4]; s.Add(poly((x,y,0),(u,v,0),(u,v,10),(x,y,10)))
    s.Perform(); sh=TopoDS.Shell_s(s.SewedShape()); return Solid(BRepBuilderAPI_MakeSolid(sh).Solid())
for A in [float(x) for x in sys.argv[2:]]:
    b=block(A); print(A,b.volume,b.area,len(b.faces()),b.is_valid); export_step(b,f'{sys.argv[1]}/ripple_{A}.step')
