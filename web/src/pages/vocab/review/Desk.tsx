import { useCallback, useEffect, useRef, useState } from 'react';
import { react, SHOO_MS, type Pose } from './reactions';
import type { mount } from './scene';

interface Props {
  pose: Pose;
  text: string;
  stroke: { letter: string; serial: number };
}
type Contact = (event: { clientX: number; clientY: number }, moving?: boolean) => void;

export function Desk({ pose, text, stroke }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [fallback, setFallback] = useState(false);
  const scene = useRef<ReturnType<typeof mount> | null>(null);
  // A shoo is temporary. Keep the answer pose (and its animation clock) underneath it.
  const [touch, setTouch] = useState<{ base: Pose; reaction: Pose } | null>(null);
  const reaction =
    touch && touch.base.serial === pose.serial && touch.base.mood === pose.mood
      ? touch.reaction
      : null;
  const shoo = reaction?.serial ?? 0;
  const display = reaction ?? pose;
  const latest = useRef({ pose, text, stroke, shoo });
  const last = useRef({ x: 0, y: 0, at: -Infinity, count: 0 });
  const onTouch = useCallback<Contact>(({ clientX: x, clientY: y }, moving = false) => {
    const prev = last.current;
    const now = performance.now();
    // Coalesce enter/down and ignore jitter while the pointer stays on the cat.
    if (now - prev.at < (moving ? SHOO_MS : 180)) return;
    if (moving && Number.isFinite(prev.at) && Math.hypot(x - prev.x, y - prev.y) < 10) return;
    last.current = { x, y, at: now, count: prev.count + 1 };
    setTouch({ base: latest.current.pose, reaction: react('annoyed', prev.count + 1) });
  }, []);
  useEffect(() => {
    if (!touch) return undefined;
    const timer = window.setTimeout(() => setTouch(null), SHOO_MS);
    return () => window.clearTimeout(timer);
  }, [touch]);
  useEffect(() => {
    const prior = latest.current.pose;
    if (pose.serial !== prior.serial || pose.mood !== prior.mood) last.current.at = -Infinity;
    latest.current = { pose, text, stroke, shoo };
    scene.current?.update(pose, text, stroke, shoo);
  }, [pose, text, stroke, shoo]);
  useEffect(() => {
    let active = true;
    const element = canvas.current;
    const unavailable = () => {
      if (active) setFallback(true);
    };
    element?.addEventListener('webglcontextlost', unavailable);
    if (typeof WebGL2RenderingContext === 'undefined') unavailable();
    else
      void import('./scene')
        .then(({ mount }) => {
          if (!active || !element) return;
          const view = mount(element, onTouch);
          scene.current = view;
          const current = latest.current;
          return view.update(current.pose, current.text, current.stroke, current.shoo);
        })
        .catch(unavailable);
    return () => {
      active = false;
      scene.current?.dispose();
      scene.current = null;
      element?.removeEventListener('webglcontextlost', unavailable);
    };
  }, [onTouch]);
  return (
    <div
      onPointerDown={(e) => e.preventDefault()}
      className="rv-desk"
      data-mood={display.mood}
      data-base-mood={pose.mood}
    >
      <output className="cat-says" key={display.mood + display.serial}>
        {display.line}
      </output>
      {fallback ? (
        <FlatDesk pose={pose} text={text} onTouch={onTouch} stroke={stroke} />
      ) : (
        <canvas ref={canvas} aria-label="戴耳机的灰白猫正在同步敲键盘" />
      )}
    </div>
  );
}

function FlatDesk({ pose, text, onTouch, stroke }: Props & { onTouch: Contact }) {
  const angry = ['angry', 'fire', 'smash'].includes(pose.mood);
  return (
    <svg viewBox="0 0 960 500" aria-label="灰白猫和电脑" role="img">
      <defs>
        <radialGradient id="review-mask" cy="41%">
          <stop offset="0%" stopColor="#59545b" />
          <stop offset="50%" stopColor="#817e81" />
          <stop offset="100%" stopColor="#e4e0d7" />
        </radialGradient>
      </defs>
      <rect x="40" y="367" width="880" height="75" rx="18" fill="#392e30" />
      <rect x="40" y="357" width="880" height="61" rx="18" fill="#a5704c" />
      <g
        onPointerEnter={onTouch}
        onPointerMove={(event) => onTouch(event, true)}
        onPointerDown={onTouch}
        className="rv-flat-cat"
      >
        <rect x="184" y="247" width="222" height="134" rx="64" fill="#eeeae0" />
        {['fire', 'smash'].includes(pose.mood) && (
          <path
            d="M165 236Q115 125 190 55L221 172L252 38L290 138L351 32L370 156L433 71L419 239"
            fill="#f25525"
          />
        )}
        <path
          fill="url(#review-mask)"
          d="M170 197L189 74L255 124Q301 116 338 124L407 74L420 205Q435 334 293 334Q143 331 170 197"
        />
        <path
          d="M172 220Q190 34 340 110Q417 130 419 218"
          fill="none"
          stroke="#192339"
          strokeWidth="13"
        />
        {[177, 414].map((x) => (
          <rect key={x} x={x - 17} y="184" rx="19" width="37" height="92" fill="#304764" />
        ))}
        <ellipse cx="297" cy="267" rx="63" ry="29" fill="#bcb5b1" />
        <g fill="#21222a">
          {[250, 348].map((x) => (
            <g key={x} transform={`rotate(${x === 250 ? 12 : -12} ${x} 212)`}>
              <ellipse
                cx={x}
                cy="212"
                rx="22"
                ry="16"
                fill="#90abbf"
                stroke="#29272e"
                strokeWidth="3"
              />
              <ellipse cx={x} cy="209" rx="16" ry="14" />
              <circle cx={x - 6} cy="204" r="4" fill="white" />
            </g>
          ))}
          <path
            fill="#59545b"
            d="M179 152L189 74L255 124Q202 133 179 152M338 124L407 74L416 152Q390 132 338 124"
          />
          <path
            stroke="#e7e4db"
            strokeWidth="2"
            d="M240 262l-87 -9m87 20l-90 9m207 -20l86 -9m-86 20l90 9"
          />
          <path d="M282 249H311L296 265Z" />
        </g>
        <path
          d={
            angry
              ? 'M223 170l52 24m45 0l52 -24M270 293q27 -30 54 0'
              : 'M265 268q14 22 31 -4q18 23 34 4'
          }
          stroke="#393439"
          fill="none"
          strokeWidth="7"
          strokeLinecap="round"
        />
      </g>
      <rect x="580" y="283" width="130" height="92" rx="8" fill="#bca886" />
      <rect x="469" y="90" width="357" height="253" rx="24" fill="#c6d0da" />
      <rect x="490" y="110" width="315" height="193" rx="18" fill="#112336" />
      <text
        x="645"
        y="222"
        textAnchor="middle"
        fontSize={Math.min(49, 440 / (text.length + 1))}
        fontFamily="monospace"
        fill="#fff2cf"
      >
        {text || '>'}_
      </text>
      {pose.mood === 'smash' && (
        <path
          d="M515 110L580 202L491 231M623 298L580 202L675 110M805 231L580 202L511 296"
          fill="none"
          stroke="white"
          strokeWidth="5"
        />
      )}
      <rect x="149" y="356" width="298" height="51" rx="8" fill="#fff1d5" />
      {Array.from({ length: 26 }, (_, i) => (
        <rect
          key={i}
          x={161 + 21 * (i % 13)}
          y={363 + Math.floor(i / 13) * 20}
          width="17"
          height="16"
          rx="3"
          fill="#cebfa9"
        />
      ))}
      <g fill="#fff4d7" key={stroke.serial}>
        <circle className="rv-paw" cx="224" cy="350" r="35" />
        <circle className="rv-paw" cx="370" cy="350" r="35" />
        {pose.mood === 'praise' && <path d="M380 304v-70a14 14 0 0 1 28 0v36h31v42h-60" />}
      </g>
    </svg>
  );
}
