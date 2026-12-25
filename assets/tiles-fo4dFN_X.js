import{n as e}from"./rolldown-runtime-CGguqr29.js";import{An as t,Ot as n,Sn as r,W as i,ft as a,jn as o,kt as s,m as c,mt as l,nr as u,rr as d}from"./three-core-BN06YjXE.js";import{n as f}from"./three-renderer-DQyznPWo.js";import{n as p,t as m}from"./vendor~tiles~scene-CpwFVlY7.js";import{n as h,t as g}from"./render-Bc3qOWbJ.js";function _(e,f){let{renderer:p,start:h}=g(e,f,60),_=new t,x=new n(2*a.radToDeg(Math.atan(1/v.zoom)),1,.05,12);x.position.set(0,v.altitude,v.distance),x.lookAt(0,0,0),x.updateMatrixWorld();let S=getComputedStyle(e),C=e=>({value:new c(S.getPropertyValue(e).trim())}),w=new u,T={base:C(`--galaxy`),star:C(`--starlight`),time:{value:0},lift:{value:v.lift},amplitude:{value:v.amplitude},radius:{value:v.radius},cursor:{value:w}},E=new o({uniforms:T,vertexShader:y,fragmentShader:b,blending:0}),{cell:D,radius:O}=v,k=2*(v.lift+v.amplitude),A=new m(D,k,D,1,D*v.rounding*.5).translate(0,-k/2,0),j=Math.ceil(O/D)+1,M=2*j+1,N=new i(A,E,M*M),P=new l;for(let e=0;e<M*M;e++)P.makeTranslation((e%M-j)*D,0,(Math.floor(e/M)-j)*D),N.setMatrixAt(e,P);let F=a.degToRad(v.orbit);N.rotation.y=F,_.add(N);let I=new s(new d(0,1,0),0),L=new r,R=new u,z=new d,B=new u,V=new d,H=new d(0,1,0),U=!1;function W(e){R.set(e.clientX/window.innerWidth*2-1,1-e.clientY/window.innerHeight*2),U=!0}let G=()=>{U=!1};window.addEventListener(`pointerdown`,W,{passive:!0,signal:f}),window.addEventListener(`pointermove`,W,{passive:!0,signal:f}),document.documentElement.addEventListener(`pointerleave`,G,{signal:f}),window.addEventListener(`pointerup`,e=>{e.pointerType!==`mouse`&&G()},{signal:f}),window.addEventListener(`pointercancel`,G,{signal:f}),window.addEventListener(`blur`,G,{signal:f}),h((t,n,r)=>{let i=e.clientWidth/e.clientHeight;if(x.aspect=i,x.zoom=Math.min(1,Math.max(.52,i)),x.updateProjectionMatrix(),T.time.value=t*v.speed,!U||r){let e=t*.37;R.set(i<1?.1:-.42+v.drift*Math.sin(e),(i<1?-.56:-.38)+v.drift*.34*Math.cos(e))}L.setFromCamera(R,x),L.ray.intersectPlane(I,z)&&B.set(z.x,z.z),w.lerp(B,n&&!r?1-(1-v.ease)**(n*60):1),V.set(w.x,0,w.y).applyAxisAngle(H,-F).divideScalar(D).round().multiplyScalar(D),N.position.copy(V.applyAxisAngle(H,F)),p.render(_,x)}),f.addEventListener(`abort`,()=>{N.dispose(),A.dispose(),E.dispose()})}var v,y,b;function x(){return(x=e((()=>{f(),p(),h(),v={cell:.06,rounding:.1,lift:.06,radius:.6,amplitude:.05,speed:.6,zoom:4,orbit:45,altitude:.87,distance:1.59,drift:.28,ease:.1},y=`
  uniform float time, lift, amplitude, radius;
  uniform vec2 cursor;
  varying float influence, shade;
  void main(){
    vec3 center=(modelMatrix*instanceMatrix[3]).xyz;
    vec2 cell=center.xz;
    float r=distance(cell,cursor)/radius;
    influence=max(0.,1.-pow(r,1.65));
    // Each column keeps its own phase when the focus crosses a cell boundary.
    float phase=fract(sin(dot(floor(cell*100.+.5),vec2(2.17,1.81)))*4237.27);
    float ripple=sin(14.*r-time*3.);
    float bob=sin(6.2831853*phase + time*(2.+phase));
    float rise=influence*(lift+amplitude*influence*(.81*bob+.19*ripple));
    vec3 p=(modelMatrix*instanceMatrix*vec4(position,1.)).xyz;
    p.y=max(-.001,p.y+rise);
    vec4 eye=viewMatrix*vec4(p,1.);
    // Soft bevel highlight and different values on the two visible walls.
    float bevel=max(0.,normal.y*(1.-normal.y));
    shade=.72+.26*max(normal.y,0.)+.17*max(normal.z,0.)+.53*bevel;
    shade*=clamp(1.04+(1.8+eye.z)*.13,.8,1.05);
    gl_Position=projectionMatrix*eye;
  }
`,b=`
  uniform vec3 base, star;
  varying float influence, shade;
  void main(){
    if(influence<=0.) discard;
    vec3 color=mix(base,star*vec3(.58,.87,1.28),.94);
    gl_FragColor=vec4(color*shade*shade,pow(influence,1.12));
    #include <colorspace_fragment>
    gl_FragColor.rgb*=gl_FragColor.a;
  }
`})))()}x();export{_ as mount};