import { settings } from './config';
// All lighting is evaluated in linear space with a world-space sun. OutputPass
// handles the display transform after HDR bloom has sampled the bright areas.
export const vertex = `
varying vec2 tex;
varying vec3 pos, norm, tangentU;
void main() {
  tex=uv+vec2(.404,0.);
  pos=(modelMatrix*vec4(position,1.)).xyz;
  norm=normalize(mat3(modelMatrix)*normal);
  float longitude=6.28318530718*uv.x;
  tangentU=mat3(modelMatrix)*vec3(sin(longitude),0.,cos(longitude));
  gl_Position=projectionMatrix*viewMatrix*vec4(pos,1.);
}`;

const lighting = `
varying vec2 tex;
varying vec3 pos, norm, tangentU;
uniform vec3 sun;
uniform mat4 modelMatrix;
float fresnel(vec3 n,vec3 v){ return pow(1.-clamp(dot(n,v),0.,1.),4.); }
`;
export const ground =
  lighting +
  `
uniform sampler2D day,night,relief,sea,cloudMap;
uniform float drift;
void main(){
  vec3 N=normalize(norm), V=normalize(cameraPosition-pos);
  vec3 T=normalize(tangentU), B=normalize(cross(N,T));
  vec3 detail=texture2D(relief,tex).xyz*2.-1.;
  float water=texture2D(sea,tex).r;
  vec3 terrain=normalize(N+(T*detail.x+B*detail.y)*.66*(1.-water));
  float mu=dot(N,sun);
  float daytime=smoothstep(-.115,.16,mu);
  vec2 toSun=vec2(dot(sun,T),2.*dot(sun,B));
  vec2 shadowUV=tex+vec2(drift,0.)+.00125*toSun/max(.21,mu);
  float shadow=.56*texture2D(cloudMap,shadowUV).r+.22*(texture2D(cloudMap,shadowUV+.0006).r+texture2D(cloudMap,shadowUV-.0006).r);
  vec3 base=texture2D(day,tex).rgb;
  // The longitude derivatives diverge at the pole. Blend the last UV
  // ring into the ice cap to avoid radial mip seams when viewed from above.
  float pole=smoothstep(.978,.996,tex.y);
  base=mix(base,vec3(.8,.83,.86),pole);
  water*=1.-pole;
  float luma=dot(base,vec3(.2126,.7152,.0722));
  vec3 land=mix(mix(vec3(luma),base,.78)*vec3(.86,.89,.95),
    base*vec3(.35,.49,.32)+vec3(.003,.012,.021)+luma*.23,water);
  float nv=clamp(dot(N,V),0.,1.);
  float nh=max(dot(N,normalize(V+sun)),0.);
  float F=.021+.979*pow(1.-nv,5.);
  float glint=water*F*(17.*pow(nh,420.)+2.4*pow(nh,47.))*smoothstep(.0,.24,mu);
  vec3 sunlight=mix(vec3(1.36,.76,.38),vec3(1.09,1.,.94),smoothstep(-.03,.48,mu));
  vec3 lit=land*(.034+sunlight*max(dot(terrain,sun),0.)*1.31)+sunlight*glint*${settings.planet.glint};
  vec3 lamps=texture2D(night,tex).rgb;
  vec3 lights=vec3(1.,.55,.22)*max(0.,dot(lamps,vec3(.55,.38,.07))-.003)*6.8;
  vec3 dark=lights*(1.-smoothstep(-.26,.065,mu))+land*.014+vec3(.002,.004,.009);
  float edge=fresnel(N,V);
  vec3 air=vec3(.13,.34,.67)*(.035+edge*.84)*(.085+smoothstep(-.36,.52,mu));
  gl_FragColor=vec4(mix(dark,lit*(1.-.68*shadow),daytime)+air,1.);
}`;

export const cloudLayer =
  lighting +
  `
uniform sampler2D cloudMap;
void main(){
  vec3 n=normalize(norm);
  float light=dot(n,sun);
  float density=texture2D(cloudMap,tex).r;
  density=mix(density,.28,smoothstep(.976,.998,tex.y));
  float coverage=smoothstep(.048,.92,density)*.94;
  vec3 white=mix(vec3(1.25,.61,.26),vec3(.96,.98,1.),smoothstep(-.04,.34,light));
  vec3 color=vec3(.004,.007,.012)+white*(.07+max(light,0.)*${settings.planet.cloudBrightness})*smoothstep(-.12,.09,light);
  gl_FragColor=vec4(color,coverage);
}`;

// Integrate Rayleigh and forward Mie scattering through a thin spherical shell.
// Stop at the ground; samples inside the planet's shadow receive no direct light.
export const atmosphere =
  lighting +
  `
void main(){
  vec3 ray=normalize(pos-cameraPosition);
  vec3 eye=cameraPosition-modelMatrix[3].xyz;
  float b=dot(eye,ray);
  float h2=dot(eye,eye)-b*b;
  float outer=sqrt(max(0.,${settings.planet.atmosphereRadius}*${settings.planet.atmosphereRadius}-h2));
  float start=-b-outer;
  float end=h2<1.?-b-sqrt(1.-h2):-b+outer;
  float stepLen=(end-start)/10.;
  float mu=dot(ray,sun);
  float phase=.75*(1.+mu*mu);
  float mie=.15/pow(max(.04,1.64-1.6*mu),1.5);
  vec3 sum=vec3(0.);
  for(int i=0;i<10;i++){
    vec3 p=eye+ray*(start+(float(i)+.5)*stepLen);
    float height=max(0.,length(p)-1.);
    float cosine=dot(normalize(p),sun);
    float daylight=smoothstep(-sqrt(height*2.)-.075,.09,cosine);
    vec3 scatter=vec3(.13,.395,.87)*phase*exp(-height*85.)+vec3(1.,.67,.39)*mie*exp(-height*136.);
    vec3 transmission=mix(vec3(1.6,.72,.32),vec3(1.),smoothstep(-.15,.16,cosine));
    sum+=scatter*transmission*daylight*stepLen;
  }
  gl_FragColor=vec4(sum*${settings.planet.scattering},1.);
}`;
