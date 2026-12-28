struct Uniforms { camera:mat4x4<f32>, photo:mat4x4<f32>, flags:vec4<f32> }
@group(0) @binding(0) var<uniform> u:Uniforms;
@group(0) @binding(1) var picture:texture_2d<f32>;
@group(1) @binding(0) var diffuse:texture_2d<f32>;
struct Point{
  @builtin(position) clip:vec4<f32>,
  @location(0) pos:vec3<f32>,
  @location(1) normal:vec3<f32>,
  @location(2) bary:vec3<f32>,
  @location(3) colour:vec4<f32>,
  @location(4) uv:vec2<f32>,
  @location(5) print_colour:vec4<f32>,
  @location(6) imported_colour:vec3<f32>
}
@vertex fn vs(@builtin(vertex_index) i:u32,@location(0) a:vec3<f32>,@location(1) b:vec3<f32>,@location(2) c:vec3<f32>,@location(3) rgb:vec4<f32>,@location(4) ta:vec2<f32>,@location(5) tb:vec2<f32>,@location(6) tc:vec2<f32>,@location(7) print_colour:vec4<f32>,@location(8) imported_colour:vec4<f32>)->Point{
  var p:Point;
  p.uv=select(select(ta,tb,i==1u),tc,i==2u);
  p.pos=select(select(a,b,i==1u),c,i==2u);
  p.clip=u.camera*vec4<f32>(p.pos,1.0);
  p.bary=select(vec3<f32>(0.0),vec3<f32>(1.0),vec3<u32>(i)==vec3<u32>(0u,1u,2u));
  p.normal=normalize(cross(b-a,c-a));p.colour=rgb;
  p.print_colour=print_colour;
  p.imported_colour=imported_colour.rgb;
  return p;
}
@fragment fn fs(f:Point,@builtin(front_facing) front:bool)->@location(0) vec4<f32>{
  let n=select(-f.normal,f.normal,front);
  let key=max(dot(n,normalize(vec3<f32>(0.55,0.35,0.95))),0.0);
  let rim=max(dot(n,normalize(vec3<f32>(-0.7,-0.55,0.4))),0.0);
  let factor=0.67+0.35*key+0.17*rim;
  let working=u.flags.y<0.5;
  let imported=u.flags.y>1.5;
  var color=select(f.print_colour.rgb,f.imported_colour,imported);
  if working {color=f.colour.rgb;}
  let mark=u32(round(f.colour.a*255.0));
  if (working&&(mark&8u)!=0u)||(imported&&(mark&32u)!=0u) {
    let size=vec2<i32>(textureDimensions(diffuse));
    let uv=select(fract(f.uv),clamp(f.uv,vec2<f32>(0.0),vec2<f32>(1.0)),(mark&16u)!=0u);
    color=textureLoad(diffuse,min(vec2<i32>(uv*vec2<f32>(size)),size-vec2<i32>(1)),0).rgb;
  }
  if working&&(mark&1u)!=0u {
    let q=u.photo*vec4<f32>(f.pos,1.0);
    let uv=q.xy/q.w;
    if q.w>0.0 && all(uv>=vec2<f32>(0.0)) && all(uv<vec2<f32>(1.0)){
      let size=vec2<i32>(textureDimensions(picture));
      let pix=textureLoad(picture,min(vec2<i32>(round(uv*vec2<f32>(size))),size-vec2<i32>(1)),0);
      if pix.a>=0.5{color=pix.rgb*pix.a;}
    }
  }
  let selection=u32(u.flags.z)&u32(round(f.print_colour.a*255.0));
  if !imported&&selection!=0u {color=mix(color,vec3<f32>(0.12,0.88,1.0),0.5);}
  if !imported&&(mark&4u)!=0u {color=mix(color,vec3<f32>(1.0,0.72,0.1),0.55);}
  let edge=smoothstep(vec3<f32>(0.0),fwidth(f.bary)*1.15,f.bary);
  var light=factor;
  if u.flags.x>0.5 {light*=0.25+0.75*min(edge.x,min(edge.y,edge.z));}
  return vec4<f32>(color*light,1.0);
}
