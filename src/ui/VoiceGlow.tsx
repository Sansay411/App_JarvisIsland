// The light under a conversation by voice: a dawn at the lower edge of the
// black island that breathes with the voice. One small WebGL canvas, drawn at
// a third of its size about thirty times a second; it stands still when nobody
// can see it or motion is reduced.

import type { MotionValue } from "motion/react";
import { useEffect, useRef } from "react";
import { usePrefs } from "../store/prefs";
import { useInterfaceReducedMotion } from "../styles/motion";
import "./sky.css";

type Rgb = [number, number, number];

/** From the darkest to the brightest light. */
const LIGHT: [Rgb, Rgb, Rgb] = [
  [0.02, 0.09, 0.26],
  [0.1, 0.42, 0.9],
  [0.62, 0.9, 1],
];

const FRAME_MS = 33;
const DETAIL = 0.34;

const VERT = "attribute vec2 a;void main(){gl_Position=vec4(a,0.,1.);}";
const FRAG = `precision highp float;
uniform vec2 uRes;uniform float uTime;uniform float uEnergy;
uniform vec3 uC1;uniform vec3 uC2;uniform vec3 uC3;
float hash(vec2 p){p=fract(p*vec2(123.34,456.21));p+=dot(p,p+45.32);return fract(p.x*p.y);}
float noise(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*f*(f*(f*6.-15.)+10.);
return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x),f.y);}
void main(){
 vec2 uv=gl_FragCoord.xy/uRes;float t=uTime*.055;
 // It breathes with the voice and never covers the words.
 float wave=noise(vec2(uv.x*3.2+t*7.,t*4.))*.6+noise(vec2(uv.x*6.5-t*9.,t*6.+4.))*.4;
 float side=1.-pow(abs(uv.x-.5)*2.,2.4);
 float tall=(.13+uEnergy*.5)*(.55+wave*.9)*(.25+.75*side);
 float g=exp(-pow(uv.y/max(tall,.02),1.35));
 float core=exp(-pow(uv.y/max(tall*.34,.01),1.5))*side;
 vec3 n=uC1*g+uC2*g*g*(.7+uEnergy*.45)+uC3*core*(.35+uEnergy*.6);
 n+=(hash(gl_FragCoord.xy)-.5)/200.;
 n=clamp(n,0.,1.);gl_FragColor=vec4(n,max(max(n.r,n.g),n.b));
}`;

function compile(gl: WebGLRenderingContext, type: number, src: string): WebGLShader | null {
  const shader = gl.createShader(type);
  if (!shader) return null;
  gl.shaderSource(shader, src);
  gl.compileShader(shader);
  return gl.getShaderParameter(shader, gl.COMPILE_STATUS) ? shader : null;
}

export interface VoiceGlowProps {
  /** 0..1: brighter and faster while JARVIS thinks. */
  energy?: number;
  /** A voice level 0..1 the light answers to, on top of `energy`. */
  level?: MotionValue<number> | null;
}

export function VoiceGlow({ energy = 0, level = null }: VoiceGlowProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const setting = usePrefs((p) => p.reduceMotion);
  const reduced = useInterfaceReducedMotion(setting);
  const energyRef = useRef(energy);
  energyRef.current = energy;
  const levelRef = useRef(level);
  levelRef.current = level;

  useEffect(() => {
    const el = canvas.current;
    if (!el) return;
    const gl = el.getContext("webgl", { alpha: true, antialias: false, premultipliedAlpha: true, depth: false });
    if (!gl) return;
    const vs = compile(gl, gl.VERTEX_SHADER, VERT);
    const fs = compile(gl, gl.FRAGMENT_SHADER, FRAG);
    const program = gl.createProgram();
    if (!vs || !fs || !program) return;
    gl.attachShader(program, vs);
    gl.attachShader(program, fs);
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return;
    // biome-ignore lint/correctness/useHookAtTopLevel: a WebGL call, not a hook.
    gl.useProgram(program);
    const buffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const attr = gl.getAttribLocation(program, "a");
    gl.enableVertexAttribArray(attr);
    gl.vertexAttribPointer(attr, 2, gl.FLOAT, false, 0, 0);
    const at = (name: string) => gl.getUniformLocation(program, name);
    const uRes = at("uRes");
    const uTime = at("uTime");
    const uEnergy = at("uEnergy");
    LIGHT.forEach((c, i) => gl.uniform3f(at(`uC${i + 1}`), ...c));
    // The light remembers where it was: a view reopened goes on, not back.
    let clock = 40 + (performance.now() / 1000) * 0.6;
    let power = energyRef.current;

    const size = () => {
      const w = Math.max(2, Math.round(el.clientWidth * DETAIL));
      const h = Math.max(2, Math.round(el.clientHeight * DETAIL));
      if (el.width !== w || el.height !== h) {
        el.width = w;
        el.height = h;
      }
      gl.viewport(0, 0, w, h);
      gl.uniform2f(uRes, w, h);
    };
    const draw = () => {
      size();
      gl.uniform1f(uTime, clock);
      gl.uniform1f(uEnergy, power);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    };

    let raf = 0;
    let last = 0;
    const tick = (now: number) => {
      raf = requestAnimationFrame(tick);
      if (now - last < FRAME_MS) return;
      const dt = Math.min(0.1, (now - last) / 1000);
      last = now;
      // Up at once with the voice, down softly after it.
      const want = Math.max(energyRef.current, Math.min(1, levelRef.current?.get() ?? 0));
      power += (want - power) * Math.min(1, dt * (want > power ? 9 : 3));
      clock += dt * (1 + power * 2.4);
      draw();
    };
    const run = () => {
      cancelAnimationFrame(raf);
      if (reduced || document.visibilityState !== "visible") {
        draw();
        return;
      }
      last = performance.now();
      raf = requestAnimationFrame(tick);
    };

    const observer = new ResizeObserver(() => draw());
    observer.observe(el);
    document.addEventListener("visibilitychange", run);
    run();
    return () => {
      cancelAnimationFrame(raf);
      observer.disconnect();
      document.removeEventListener("visibilitychange", run);
      gl.deleteProgram(program);
      gl.deleteShader(vs);
      gl.deleteShader(fs);
      gl.deleteBuffer(buffer);
    };
  }, [reduced]);

  return (
    <div className="voice-glow" aria-hidden="true">
      <canvas ref={canvas} />
    </div>
  );
}
