// The prism of the wallpaper, drawn in code. A glass block is ray traced: every ray bends on its way in and out
// and bounces inside. All the light lies in one sheet through the middle of the block, so the glass bends it too.
// Then bloom, blur along the camera's own path, and film-like tones. Returns draw(state), or null without WebGL 2.
'use strict';
function prismLight(canvas) {
  const gl = canvas.getContext('webgl2', { alpha: false, antialias: false, powerPreference: 'high-performance', failIfMajorPerformanceCaveat: true });
  if (!gl) return null;
  const deep = gl.getExtension('EXT_color_buffer_float') || gl.getExtension('EXT_color_buffer_half_float');
  const HEAD = '#version 300 es\nprecision highp float;out vec4 o;\n';
  // World: one unit is the height of the wallpaper, y down, the front of the block at z = 0. The numbers are measured on the picture.
  const SCENE = HEAD + `
  uniform vec2 res;uniform vec3 cam,eye,piv;uniform mat3 R;uniform float dpr,t;uniform vec2 mouse;uniform vec3 geo;uniform vec4 scr,go;uniform vec2 go2;uniform float k[6],lum;
  const vec3 E0=vec3(1.975,.70,-6.5);vec3 E;const float T=.2,ZB=.1,FY=.777;
  const vec2 A=vec2(.593,.296),B=vec2(.238,FY),C=vec2(.950,FY),HIT=vec2(.3682,.601),S0=vec2(.7467,.503),S1=vec2(.7893,.5605);
  const vec3 NL=vec3(-.8045,-.5938,0.),NR=vec3(.8030,-.5960,0.);const float DL=-.6529,DR=.2998;
  float hash(vec2 p){p=fract(p*vec2(123.34,456.21));p+=dot(p,p+45.32);return fract(p.x*p.y);}
  float noise(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x),f.y);}
  float fbm(vec2 p){float s=0.,a=.5;for(int i=0;i<4;i++){s+=a*noise(p);p=p*2.03+vec2(17.1,9.2);a*=.5;}return s;}
  vec3 pal(float h){h=clamp(h,0.,5.);
    vec3 c=mix(vec3(1.,.035,.05),vec3(1.,.26,.015),smoothstep(0.,1.,h));c=mix(c,vec3(1.,.72,.04),smoothstep(1.,2.,h));c=mix(c,vec3(.06,.80,.20),smoothstep(2.,3.,h));
    c=mix(c,vec3(.02,.36,1.),smoothstep(3.,4.,h));return mix(c,vec3(.33,.06,.95),smoothstep(4.,5.,h));}
  vec2 toScreen(vec2 q){return cam.xy+(E0.xy+(q-E0.xy)*(-E0.z/(ZB-E0.z)))*cam.z;}

  // the six colours outside the glass, in screen pixels: from the face of the block to the screen of the demo
  vec3 fan(vec2 p){
    vec2 a0=toScreen(S0),a1=toScreen(S1);float tall=a1.y-a0.y;vec3 c=vec3(0.);
    if(p.x<a0.x-tall||go2.x<=0.)return c;
    for(int i=0;i<6;i++){float n=float(i),a=k[i];vec2 s=mix(a0,a1,(n+.5)/6.);
      float f=(p.x-s.x)/(geo.x-s.x);if(f<0.||f>1.8)continue;                      // past the edge the light goes on behind the screen and dies softly
      float y1=geo.y+(n-2.5)*geo.z,w=mix(tall/7.,scr.z*(1.05+.15*a),pow(f,.85)),d=(p.y-mix(s.y,y1,f))/w;
      float front=smoothstep(go2.x,go2.x-.55,f),fade=mix(.95,.36,sqrt(f))*(1.-smoothstep(.72,1.,f)*(1.-scr.w))*(1.-smoothstep(1.,1.75,f));
      c+=pal(n+d*.45)*(exp(-d*d*1.9)*(.62+.45*a)*(.72+.5*noise(vec2(d*2.6+n*5.,f*1.5-t*.1)))+exp(-abs(d)*1.15)*(.10+.16*a))*fade*front;
      if(a>.003&&scr.w>.5){                         // the chosen colour opens and covers the edge of the screen
        float h=mix(w,mix(tall/7.,scr.y,f),a),e=(p.y-mix(s.y,mix(y1,scr.x,a),f))/h;
        float in_=smoothstep(1.,.8,abs(e))*(1.-smoothstep(1.,1.75,f)),streak=.5+noise(vec2(e*9.+n*7.,t*.12))*noise(vec2(e*31.,t*.2+3.));
        c+=pal(n+e*.55)*a*in_*(streak*.10+.10*smoothstep(.6,1.,abs(e)))*mix(1.1,.75,f)*front;
      }}
    if(scr.w>.5)c*=1.-smoothstep(.72,1.,p.x/geo.x)*smoothstep(-26.,8.,abs(p.y-scr.x)-scr.y);
    vec2 away=p-mouse,q=p+away*exp(-dot(away,away)/9000.)*.5;
    float haze=fbm(q*vec2(.004,.009)+vec2(-t*.05,t*.018))*.8+fbm(q*vec2(.016,.026)-vec2(t*.07,0.))*.4;
    vec3 l=c;c*=.5+haze*.85;
    for(int j=0;j<2;j++){float s=j==0?34.:19.;vec2 g=(q+vec2(t*(j==0?5.:-3.),sin(t*.3+float(j))*6.))/s,id=floor(g);float r=hash(id+float(j)*31.);
      vec2 u=vec2(hash(id+3.1),hash(id+7.7))*.7+.15;c+=l*step(.7,r)*smoothstep(1.4,.2,length((g-id-u)*s))*(.5+.5*sin(t*(1.+r*2.)+r*40.))*1.6;}
    return c;}

  // light in the sheet: the white beam before the glass, the opening spectrum inside it
  vec3 beam(vec2 q){
    float dy=q.y-HIT.y,front=smoothstep(go.x,go.x-.34,q.x);
    return vec3(1.,.985,.95)*(exp(-dy*dy/.000024)*5.+exp(-abs(dy)/.006)*.3+exp(-abs(dy)/.03)*.02)*front;}
  vec3 inside(vec2 q){
    float s=(q.x-HIT.x)/(S0.x*.5+S1.x*.5-HIT.x);if(s<-.02)return vec3(0.);s=max(s,0.);
    float top=mix(.5965,.4975,s),low=mix(.6055,.5630,s),e=(q.y-top)/(low-top),d=abs(e-.5)*2.;
    float body=smoothstep(1.32,.4,d),glow=exp(-max(d-.8,0.)*2.6)*.09,front=smoothstep(go.z,go.z-.6,s);
    vec3 c=pal(5.3*pow(clamp(e+.04,0.,1.),mix(2.8,1.35,s)));c=mix(vec3(1.,.80,.50),c,smoothstep(0.,.42,s));
    return c*(body+glow)*mix(2.3,.72,smoothstep(0.,.6,s))*front;}
  vec3 spark(vec2 q){float r=length((q-HIT)*vec2(1.,1.));vec2 m=mix(S0,S1,clamp(dot(q-S0,S1-S0)/dot(S1-S0,S1-S0),0.,1.));
    return vec3(1.,.96,.88)*(exp(-r*r/.00007)*(5.*go.y+30.*go2.y)+exp(-dot((q-HIT+vec2(.008,0.))/vec2(.017,.0065),(q-HIT+vec2(.008,0.))/vec2(.017,.0065)))*3.2*go.y+exp(-r/.028)*(.34*go.y+2.4*go2.y)+exp(-abs(q.y-HIT.y)/.0025)*exp(-abs(q.x-HIT.x)/.22)*go2.y*1.3)
      +mix(vec3(1.,.75,.5),vec3(.6,.75,1.),smoothstep(S0.y,S1.y,q.y))*exp(-length(q-m)/.011)*.7*smoothstep(0.,.25,go2.x);}

  // a dark studio with soft boxes: what the glass has to mirror
  vec3 studio(vec3 d){
    float left=smoothstep(.30,.95,-d.x)*smoothstep(.95,.1,abs(d.y+.15)),top=smoothstep(.45,1.,-d.y)*(.5+.5*smoothstep(-.6,.6,d.x));
    float right=smoothstep(.35,.95,d.x)*smoothstep(.9,.0,abs(d.y-.1)),low=smoothstep(.15,.9,d.y);
    float strip=smoothstep(.05,.0,abs(d.x+.62+d.y*.2)-.03)*smoothstep(.8,.2,abs(d.y));
    return vec3(.60,.70,.66)*left*.55+vec3(.52,.62,.64)*top*.42+vec3(.46,.54,.53)*right*.46+vec3(.40,.47,.44)*low*.34+vec3(.9,1.,.96)*strip*.5;}

  bool block(vec3 ro,vec3 rd,out float a,out float b,out vec3 na,out vec3 nb){
    a=-1e5;b=1e5;na=nb=vec3(0.);
    for(int i=0;i<5;i++){vec3 n=i==0?NL:i==1?NR:i==2?vec3(0.,1.,0.):i==3?vec3(0.,0.,-1.):vec3(0.,0.,1.);float w=i==0?DL:i==1?DR:i==2?FY:i==3?0.:T;
      float v=dot(n,rd),h=w-dot(n,ro);if(abs(v)<1e-6){if(h<0.)return false;continue;}
      float x=h/v;if(v<0.){if(x>a){a=x;na=n;}}else if(x<b){b=x;nb=n;}}
    return b>a;}
  float fres(float c,float n1,float n2){float r=(n1-n2)/(n1+n2);r*=r;float x=1.-clamp(c,0.,1.);return r+(1.-r)*x*x*x*x*x;}
  bool sheet(vec3 p,vec3 d,float far,out vec2 q){float x=(ZB-p.z)/d.z;q=p.xy+d.xy*x;return x>0.&&x<far;}

  float ln(vec2 p,vec2 a,vec2 b,float w){vec2 u=b-a,v=p-a;float h=clamp(dot(v,u)/dot(u,u),0.,1.),px=.75/cam.z;return smoothstep(w+px,max(w-px,0.),length(v-u*h));}
  vec2 back(vec2 p){return p+(E.xy-p)*(T/(T-E.z));}

  vec3 scene(vec2 P){
    vec3 col=vec3(0.),rd=normalize(vec3(P,0.)-E),na,nb;float a,b;vec2 q;
    float lampOn=go.y*(.34+.66*exp(-dot(P-HIT,P-HIT)/(.02+.5*go.y*go.y)));      // the glass wakes up around the hit
    vec2 r0=(P-vec2(.56,.50))*vec2(.8,1.);vec3 wall=vec3(.0062,.0084,.0092)*exp(-dot(r0,r0)*3.2)*go.y;
    if(!block(E,rd,a,b,na,nb)){if(sheet(E,rd,1e4,q))col+=q.x<HIT.x+.25?beam(q)*step(DL,dot(NL.xy,q)):vec3(0.);return col+wall;}
    vec3 p=E+rd*a,n=na,th=vec3(1.);
    if(p.z>ZB&&sheet(E,rd,a,q)&&dot(NL.xy,q)>DL)col+=beam(q);
    float F=fres(-dot(rd,n),1.,1.52);col+=studio(reflect(rd,n))*F*lampOn*1.4;th*=1.-F;
    vec3 d=refract(rd,n,1./1.52);
    for(int i=0;i<5;i++){
      vec3 m0,m1;float x0,x1;vec3 ps=p+d*1e-4;if(!block(ps,d,x0,x1,m0,m1))break;
      if(sheet(ps,d,x1,q))col+=th*inside(q)*(i==0?1.:smoothstep(.9,1.25,go.z));
      vec3 e=ps+d*x1;th*=exp(-x1*vec3(.55,.16,.30));
      float Fi=1.;vec3 out_=refract(d,-m1,1.52);
      if(dot(out_,out_)>0.){Fi=fres(dot(out_,m1),1.,1.52);
        vec3 seen=studio(out_)*lampOn*(out_.z>.93?0.:1.)+wall;vec2 q2;if(i==0&&sheet(e+out_*1e-4,out_,1e4,q2)&&dot(NL.xy,q2)>DL&&q2.x<HIT.x+.1)seen+=beam(q2);
        col+=th*(1.-Fi)*seen;}
      th*=Fi;if(max(th.x,th.y)<.01)break;d=reflect(d,-m1);p=e;}
    return col;}

  // the two wide faces: milky grey-green glass, brighter near the light and the floor
  float side(vec2 p,vec2 a,vec2 b){vec2 u=normalize(b-a);return dot(p-a,vec2(-u.y,u.x));}
  float quad(vec2 p,vec2 a,vec2 b,vec2 c,vec2 d,float s){float w=(.8+s)/cam.z;vec4 e=vec4(side(p,a,b),side(p,b,c),side(p,c,d),side(p,d,a));
    e*=sign(side(c,a,b));vec4 m=smoothstep(-w,w,e);return m.x*m.y*m.z*m.w;}
  vec3 faces(vec2 P,float s){
    vec2 a=back(A),b=back(B),c=back(C),K=A+.24*(C-A);float y=P.y,near=length(P-HIT);
    float l=quad(P,A,a,b,B,s)*(.006+.115*smoothstep(.52,.67,y)*(1.-.45*smoothstep(.67,.78,y))+.16*exp(-near/.05))*(.72+.5*smoothstep(-.03,.03,side(P,(A+a)*.5,(B+b)*.5)));
    float r=quad(P,A,a,c,C,s)*(.050+.045*smoothstep(.55,.36,y)+.035*smoothstep(.6,.76,y))*(.75+.5*smoothstep(-.03,.03,side(P,(A+a)*.5,(C+c)*.5)));
    float k2=quad(P,A,a,K,K-.0004,s)*.09;
    return (l*vec3(.80,1.,.82)+(r+k2)*vec3(.86,1.,.97))*go.y*(.3+.7*exp(-near*near/(.02+.6*go.y*go.y)));}

  // polished edges: a bright line and its fainter twin, lit by whatever is near
  vec3 edges(vec2 P){
    vec2 a=back(A),b=back(B),c=back(C);float near=length(P-HIT),up=smoothstep(FY,.3,P.y);
    vec2 il=vec2(.0062,.0046),ir=vec2(-.0062,.0046);
    float l=ln(P,A,B,.0008)*.34+ln(P,A+il,B+il,.0005)*.12+ln(P,a,b,.0010)*mix(.85,.40,up)+ln(P,a+il*.7,b+il*.7,.0006)*.42;
    float r=ln(P,A,C,.0007)*.20+ln(P,a,c,.0007)*.16+ln(P,A,a,.0009)*.42+ln(P,B,b,.0008)*.3+ln(P,C,c,.0008)*.16;
    float f=ln(P,b,c,.0009)*.26+ln(P,B,C,.0007)*.12;
    vec3 k3=vec3(.86,1.,.96)*(l+r+f);
    k3+=l*mix(vec3(1.,.5,.35),vec3(.4,1.,.85),smoothstep(-.02,.02,P.y-HIT.y))*exp(-near/.14)*.9;
    return k3*.55*go.y*(.35+.65*exp(-near*near/(.02+.6*go.y*go.y))+1.6*exp(-near/.05));}

  vec3 sheetSpark(vec2 P){return spark(P+(P-E.xy)*(ZB/-E.z));}

  void main(){
    vec2 p=vec2(gl_FragCoord.x,res.y-gl_FragCoord.y)/dpr;vec3 d=(vec3((p-cam.xy)/cam.z,0.)-eye)*R;
    E=piv+(eye-piv)*R;vec2 P=E.xy+d.xy*(-E.z/d.z),q=E.xy+d.xy*((ZB-E.z)/d.z);vec3 rd=normalize(d),eyeUp=E,na,nb;float a,b;
    vec3 c=scene(P)+faces(P,0.)+edges(P)+sheetSpark(P);
    if(rd.y>0.&&E.y<FY){                                                          // the polished floor: softer the further down
      float far=(FY-E.y)/rd.y,seen=block(E,rd,a,b,na,nb)&&a<far?.5:1.;vec3 F=E+rd*far;
      float side=exp(-pow((F.x-.52)/1.05,2.)),z=F.z+.45,pool=(exp(-z*z/.75)*.11+exp(-z*z/9.)*.016)*side;
      vec2 M=vec2(P.x,2.*FY-P.y);float h=max(FY-M.y,0.);vec3 f=vec3(0.);
      if(M.y<FY){E.y=2.*FY-E.y;f=(faces(M,h*cam.z*.12)*.16+edges(M)*.03)*exp(-h/.07);E=eyeUp;}
      float gloss=.12+.88*exp(-rd.y*14.);                                         // seen from above, a polished floor is dark and mirrors the light
      if(rd.y>.03){vec2 r=vec2(E.x+d.x*((ZB-E.z)/d.z),2.*FY-q.y);if(r.y<FY)f+=(fan(toScreen(r))*.16*exp(-(FY-r.y)/.45)+beam(r)*.05*smoothstep(HIT.x+.02,HIT.x-.06,r.x)+inside(r)*.13*(1.-smoothstep(S0.x-.03,S1.x,r.x)))*smoothstep(.03,.12,rd.y);}
      c+=(f+vec3(.80,.95,.92)*pool*gloss*go.y*(1.-.85*ln(P,B+vec2(.02,.0035),C+vec2(0.,.0035),.0022)))*seen;}
    o=vec4(max(c+fan(toScreen(q)),0.)*lum,1.);}`;
  const DOWN = HEAD + `uniform sampler2D s;uniform vec2 px;uniform float first;void main(){vec2 u=gl_FragCoord.xy*px*2.;vec3 c=vec3(0.);
    for(int i=0;i<4;i++){vec2 d=vec2(i%2,i/2)*2.-1.;vec3 v=texture(s,u+d*px*1.0).rgb;c+=v/(1.+first*max(v.r,max(v.g,v.b))*.25);}
    o=vec4(c*.25,1.);}`;
  const UP = HEAD + `uniform sampler2D s;uniform vec2 px;void main(){vec2 u=gl_FragCoord.xy*px*.5;vec3 c=texture(s,u).rgb*4.;
    for(int i=0;i<4;i++){vec2 d=vec2(i%2,i/2)*2.-1.;c+=texture(s,u+d*px).rgb;vec2 e=i<2?vec2(d.x,0.):vec2(0.,d.x);c+=texture(s,u+e*px).rgb*2.;}o=vec4(c/16.,1.);}`;
  // Blur, tones, and in the first scenes the desktop: a plain one, and GlassShell inside the lens
  const LAST = HEAD + `uniform vec2 res;uniform vec3 cam,eye,piv;uniform mat3 R;uniform float dpr,t;uniform sampler2D s,b,ui,bar;uniform vec3 wcam,weye,wpiv;uniform mat3 wR;uniform vec4 box,part[6];uniform vec2 on;
    float hash(vec2 p){p=fract(p*vec2(123.34,456.21));p+=dot(p,p+45.32);return fract(p.x*p.y);}
    vec3 tone(vec3 c){c*=1.1;float m=max(c.r,max(c.g,c.b))+1e-5,tm=(m*(2.51*m+.03))/(m*(2.43*m+.59)+.14);
      c=mix(c/m*tm,(c*(2.51*c+.03))/(c*(2.43*c+.59)+.14),.3+.7*smoothstep(1.5,6.,m));                    // colours stay pure, only real highlights turn white
      return pow(clamp(c,0.,1.),vec3(1./2.2));}
    float rr(vec2 q,vec2 h,float r){q=abs(q)-h+r;return length(max(q,0.))+min(max(q.x,q.y),0.)-r;}
    vec3 shell(vec2 P,vec2 u){vec3 c=tone(texture(s,u).rgb+texture(b,u).rgb*.026);float m=0.;
      for(int i=0;i<6;i++){vec4 a=part[i]*.5;float d=rr(P-part[i].xy-a.zw,a.zw,part[i].w<.05?0.:.0275);m=max(m,smoothstep(.6,-.6,d*cam.z*dpr));}
      return mix(c,texture(ui,P/vec2(1.6,1.)).rgb,m);}
    void main(){vec2 u=gl_FragCoord.xy/res,p=vec2(gl_FragCoord.x,res.y-gl_FragCoord.y)/dpr;
    vec3 d=(vec3((p-cam.xy)/cam.z,0.)-eye)*R,E=piv+(eye-piv)*R;vec2 P=E.xy+d.xy*(-E.z/d.z);
    vec3 w=wR*(E+d*((.1-E.z)/d.z)-wpiv)+wpiv;                                   // where this point was when the shutter opened
    vec2 v=p-(wcam.xy+(weye.xy+(w.xy-weye.xy)*(-weye.z/(w.z-weye.z)))*wcam.z);float l=length(v);v*=min(1.,90./max(l,.001));
    vec3 c=vec3(0.);float j=hash(gl_FragCoord.xy+fract(t));
    if(l<.6)c=texture(s,u).rgb;else{for(int i=0;i<20;i++){vec2 d=v*((float(i)+j)/20.-.5);c+=texture(s,u+vec2(d.x,-d.y)*dpr/res).rgb;}c/=20.;}
    c=tone(c+texture(b,u).rgb*.026);
    c+=(hash(gl_FragCoord.xy+fract(t*1.7)*91.)-.5)/180.*smoothstep(0.,.02,c.g+c.r+c.b);
    if(on.x>0.){
      if(P.y>.94&&P.y<1.)c=mix(c,texture(bar,vec2(clamp(P.x/1.6,.001,.999),(P.y-.94)/.06)).rgb,on.x);
      vec2 h=box.zw*vec2(1.6,1.),q=P-box.xy*vec2(1.6,1.),e=vec2(.002,0.);float r=min(.09,min(h.x,h.y)),D=rr(q,h,r);
      if(D<.002){vec2 n=normalize(vec2(rr(q+e.xy,h,r)-rr(q-e.xy,h,r),rr(q+e.yx,h,r)-rr(q-e.yx,h,r))+1e-6);
        float edge=smoothstep(-.05,0.,D)*on.y;vec2 off=n*edge*edge*-.085,px=vec2(off.x,-off.y)*cam.z*dpr/res;
        vec3 g=edge<.001?shell(P,u):vec3(shell(P+off*.86,u+px*.86).r,shell(P+off,u+px).g,shell(P+off*1.16,u+px*1.16).b);
        g+=edge*.09+pow(edge,6.)*.5*(.4+.6*max(0.,dot(n,normalize(vec2(-.6,-.8)))))+.025*on.y;
        c=mix(c,g,on.x*(1.-smoothstep(-.001,.001,D)));}}
    o=vec4(c,1.);}`;
  const sh = (type, src) => { const s = gl.createShader(type); gl.shaderSource(s, src); gl.compileShader(s); if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(s)); return s; };
  const vs = sh(gl.VERTEX_SHADER, '#version 300 es\nvoid main(){gl_Position=vec4(vec2(gl_VertexID&1,gl_VertexID>>1)*4.-1.,0.,1.);}');
  const make = src => {
    const p = gl.createProgram(); gl.attachShader(p, vs); gl.attachShader(p, sh(gl.FRAGMENT_SHADER, src)); gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(p));
    const at = {}; return { use() { gl.useProgram(p); }, u(n) { return at[n] ??= gl.getUniformLocation(p, n); } };
  };
  const scene = make(SCENE), down = make(DOWN), up = make(UP), last = make(LAST);
  let W = 0, H = 0, levels = [], lost = false;
  canvas.addEventListener('webglcontextlost', () => { lost = true; });
  function target(w, h) {
    const tex = gl.createTexture(), fb = gl.createFramebuffer(); gl.bindTexture(gl.TEXTURE_2D, tex);
    if (deep) gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, w, h, 0, gl.RGBA, gl.HALF_FLOAT, null); else gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    for (const [n, v] of [[gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE], [gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR]]) gl.texParameteri(gl.TEXTURE_2D, n, v);
    gl.bindFramebuffer(gl.FRAMEBUFFER, fb); gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
    return { tex, fb, w, h };
  }
  function resize() {
    for (const l of levels) { gl.deleteTexture(l.tex); gl.deleteFramebuffer(l.fb); }
    W = canvas.width; H = canvas.height; levels = [target(W, H)];
    for (let i = 1; i <= 7 && Math.min(W, H) >> i > 4; i++) levels.push(target(Math.ceil(W / 2 ** i), Math.ceil(H / 2 ** i)));
  }
  const into = l => { gl.bindFramebuffer(gl.FRAMEBUFFER, l ? l.fb : null); gl.viewport(0, 0, l ? l.w : W, l ? l.h : H); };
  const from = (l, i = 0) => { gl.activeTexture(gl.TEXTURE0 + i); gl.bindTexture(gl.TEXTURE_2D, l.tex); };
  const see = (p, v, w = '') => { gl.uniform3fv(p.u(w + 'cam'), v.cam); gl.uniform3fv(p.u(w + 'eye'), v.eye); gl.uniform3fv(p.u(w + 'piv'), v.piv); gl.uniformMatrix3fv(p.u(w + 'R'), true, v.R); };
  let desk = null;
  const paint = () => gl.drawArrays(gl.TRIANGLES, 0, 3);
  const draw = s => {
    if (lost) return false;
    if (canvas.width !== W || canvas.height !== H) resize();
    if (levels.length < 2) return;                                     // a window with no size yet
    const go = prismTime(s.T);
    gl.disable(gl.BLEND);
    scene.use(); into(levels[0]);
    gl.uniform2f(scene.u('res'), W, H); gl.uniform1f(scene.u('dpr'), s.dpr); see(scene, s.view); gl.uniform1f(scene.u('lum'), s.lum); gl.uniform3fv(scene.u('geo'), s.geo); gl.uniform4fv(scene.u('scr'), s.scr);
    gl.uniform4f(scene.u('go'), go.beam, go.glass, go.inside, 0); gl.uniform2f(scene.u('go2'), go.fan, go.flash);
    gl.uniform2fv(scene.u('mouse'), s.mouse); gl.uniform1f(scene.u('t'), s.t); gl.uniform1fv(scene.u('k'), s.k); paint();
    down.use();
    for (let i = 1; i < levels.length; i++) { into(levels[i]); from(levels[i - 1]); gl.uniform2f(down.u('px'), .5 / levels[i].w, .5 / levels[i].h); gl.uniform1f(down.u('first'), +(i === 1)); paint(); }
    up.use(); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE);
    for (let i = levels.length - 1; i > 1; i--) { into(levels[i - 1]); from(levels[i]); gl.uniform2f(up.u('px'), 1 / levels[i].w, 1 / levels[i].h); paint(); }
    gl.disable(gl.BLEND);
    last.use(); into(null); from(levels[0]); from(levels[1], 1);
    const lens = desk && s.lens;
    if (lens) { from(desk[0], 2); from(desk[1], 3); gl.uniform4fv(last.u('box'), lens.box); gl.uniform4fv(last.u('part'), desk[2]); }
    gl.uniform2f(last.u('on'), lens ? 1 : 0, lens ? lens.edge : 0);
    gl.uniform1i(last.u('b'), 1); gl.uniform1i(last.u('ui'), 2); gl.uniform1i(last.u('bar'), 3); gl.uniform2f(last.u('res'), W, H); gl.uniform1f(last.u('dpr'), s.dpr); gl.uniform1f(last.u('t'), s.t);
    see(last, s.view); see(last, s.was, 'w'); paint();
  };
  // The pictures of the two desktops, and the places of the GlassShell pieces in them
  draw.desktop = (shell, bar, parts) => {
    desk = [...[shell, bar].map(im => {
      const tex = gl.createTexture(); gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, tex);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, im); gl.generateMipmap(gl.TEXTURE_2D);
      for (const [n, v] of [[gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE], [gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR]]) gl.texParameteri(gl.TEXTURE_2D, n, v);
      return { tex };
    }), parts];
  };
  return draw;
}

// One camera for the light and for the pieces of the desktop in front of it.
// cam: place and size of the picture plane on the page; eye: where we stand; the world turns by R around piv
function turn(yaw, pitch, roll) {
  const [a, b, c] = [yaw, pitch, roll].map(v => v * Math.PI / 180), [sa, ca, sb, cb, sc, cc] = [Math.sin(a), Math.cos(a), Math.sin(b), Math.cos(b), Math.sin(c), Math.cos(c)];
  const mul = (m, n) => m.map((_, i) => [0, 1, 2].reduce((s, k) => s + m[(i / 3 | 0) * 3 + k] * n[k * 3 + i % 3], 0));
  return mul([cc, -sc, 0, sc, cc, 0, 0, 0, 1], mul([1, 0, 0, 0, cb, -sb, 0, sb, cb], [ca, 0, sa, 0, 1, 0, -sa, 0, ca]));
}
// CSS matrix for a flat element whose corner stands at x, y, z in the world; size: world units in one of its pixels
function place({ cam, eye, piv, R }, x, y, z, size) {
  const row = (i, v) => R[i * 3] * v[0] + R[i * 3 + 1] * v[1] + R[i * 3 + 2] * v[2];
  const flat = ([X, Y, Z]) => [0, 1].map(i => cam[i] * Z + cam[2] * (eye[i] * Z - [X, Y][i] * eye[2])).concat(Z);
  const at = [x - piv[0], y - piv[1], z - piv[2]], o = flat([0, 1, 2].map(i => row(i, at) + piv[i] - eye[i]));
  const a = flat([0, 1, 2].map(i => row(i, [size, 0, 0]))), b = flat([0, 1, 2].map(i => row(i, [0, size, 0])));
  return [a[0], a[1], 0, a[2], b[0], b[1], 0, b[2], 0, 0, 1, 0, o[0], o[1], 0, o[2]].map(v => v / o[2]);
}

// The light keeps its own time, in seconds from the dark: nobody can stop a beam halfway by scrolling slowly
function prismTime(T) {
  const c = v => Math.min(1, Math.max(0, v)), out = (v, n = 3) => 1 - (1 - c(v)) ** n, hit = T - .42;
  return {
    beam: -.1 + .85 * c(T / .5),                       // passes the glass at .42 s with a long soft head
    flash: hit < 0 ? 0 : c(hit / .03) * Math.exp(-hit / .13),
    glass: out((hit - .01) / 1.1, 2.4),
    inside: 1.65 * out(hit / .55, 1.6),
    fan: 2.4 * out((hit - .2) / 1.3, 1.8),
    camera: out(c((hit - .02) / 1.8) ** 1.35, 4),
    page: c((hit - .85) / .5)
  };
}
prismTime.end = 2.4;
if (typeof module !== 'undefined') module.exports = { prismTime, turn, place };
